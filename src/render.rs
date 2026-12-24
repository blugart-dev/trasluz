//! CPU reslicing, MIP, window/level, and deterministic 8-bit grayscale PNG
//! encoding.
//!
//! Reslicing works along the volume's own orthogonal axes rather than rotating
//! the volume into patient space. Each volume axis is assigned one-to-one to
//! the closest patient axis; `axial`, `coronal`, and `sagittal` select the
//! volume plane closest to that patient plane. Output grids therefore align
//! with native volume axes (possibly flipped/transposed to satisfy the
//! radiological screen convention), so a tilted acquisition does not receive
//! an extra rotation interpolation.

use std::fmt;
use std::fs;
use std::path::Path;
use std::thread;

use crate::error::Error;
use crate::volume::{AxisAssignment, Volume, assign_axes, unit_patient_axis};

const BASIS_EPS: f64 = 1e-4;
const MAX_IMAGE_DIM: usize = 16_384;
const MAX_IMAGE_PIXELS: usize = 33_554_432;
const PARALLEL_WORK_THRESHOLD: usize = 10_000;

const AXIS_I: usize = 0; // native columns, row_dir
const AXIS_J: usize = 1; // native rows, col_dir
const AXIS_K: usize = 2; // native slices, normal

/// Canonical orthogonal planes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plane {
    Axial,
    Coronal,
    Sagittal,
}

impl Plane {
    pub fn parse(text: &str) -> Result<Self, Error> {
        match text {
            "axial" => Ok(Plane::Axial),
            "coronal" => Ok(Plane::Coronal),
            "sagittal" => Ok(Plane::Sagittal),
            other => Err(Error::Usage(format!(
                "invalid plane '{other}'; expected axial, coronal, or sagittal"
            ))),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Plane::Axial => "axial",
            Plane::Coronal => "coronal",
            Plane::Sagittal => "sagittal",
        }
    }
}

impl fmt::Display for Plane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Window center/width (`C,W`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Window {
    pub center: f64,
    pub width: f64,
}

impl Window {
    pub fn parse(text: &str) -> Result<Self, Error> {
        let mut parts = text.split(',');
        let center_text = parts.next().unwrap_or("");
        let width_text = parts.next().unwrap_or("");
        if parts.next().is_some() || center_text.trim().is_empty() || width_text.trim().is_empty() {
            return Err(Error::Usage(format!(
                "invalid window '{text}'; expected C,W with finite C and W > 0"
            )));
        }
        let center = center_text.trim().parse::<f64>().map_err(|_| {
            Error::Usage(format!(
                "invalid window center '{}'; expected a finite number",
                center_text.trim()
            ))
        })?;
        let width = width_text.trim().parse::<f64>().map_err(|_| {
            Error::Usage(format!(
                "invalid window width '{}'; expected a finite number",
                width_text.trim()
            ))
        })?;
        if !center.is_finite() || !width.is_finite() || width <= 0.0 {
            return Err(Error::Usage(format!(
                "invalid window '{text}'; center must be finite and width must be finite and > 0"
            )));
        }
        Ok(Self { center, width })
    }

    /// Map a rescaled value to an 8-bit display value. Values at or below
    /// `C-W/2` map to 0, values at or above `C+W/2` map to 255; interior values
    /// are linearly scaled and rounded half away from zero.
    pub fn level(&self, value: f64) -> u8 {
        if !self.center.is_finite()
            || !self.width.is_finite()
            || self.width <= 0.0
            || !value.is_finite()
        {
            return 0;
        }
        let low = self.center - self.width * 0.5;
        let high = self.center + self.width * 0.5;
        if value <= low {
            0
        } else if value >= high {
            255
        } else {
            (((value - low) / self.width) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8
        }
    }
}

/// 8-bit grayscale image in row-major order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

struct Geometry {
    axes: [[f64; 3]; 3],
    counts: [usize; 3],
    spacing: [f64; 3],
    /// Footprint bounds in millimetres along each native volume axis,
    /// relative to the first voxel center.
    lower: [f64; 3],
    upper: [f64; 3],
    /// Union footprint bounds after accounting for in-plane shear drift.
    virtual_lower: [f64; 3],
    virtual_upper: [f64; 3],
    /// True when bounds and rendering use the shear-corrected virtual grid.
    shear_corrected: bool,
    s: f64,
    assignment: AxisAssignment,
}

#[derive(Debug, Clone, Copy)]
struct PlaneConfig {
    normal_axis: usize,
    h_axis: usize,
    v_axis: usize,
    h_sign: f64,
    v_sign: f64,
    width: usize,
    height: usize,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct EdgeDirection {
    pub direction: &'static str,
    pub code: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ScreenEdges {
    pub left: EdgeDirection,
    pub right: EdgeDirection,
    pub top: EdgeDirection,
    pub bottom: EdgeDirection,
}

#[derive(Debug, Clone)]
pub(crate) struct ImageMapping {
    pub width: usize,
    pub height: usize,
    pub column_axis: usize,
    pub row_axis: usize,
    pub normal_axis: usize,
    pub column_direction: i32,
    pub row_direction: i32,
    pub normal_projection: &'static str,
    pub fixed_normal_voxel_index: Option<usize>,
    pub voxel_affine_exact: bool,
    pub origin_voxel: [f64; 3],
    pub column_step_voxel: [f64; 3],
    pub row_step_voxel: [f64; 3],
    pub origin_axis_mm: [f64; 3],
    pub column_step_mm: [f64; 3],
    pub row_step_mm: [f64; 3],
    pub origin_patient_mm: [f64; 3],
    pub column_step_patient_mm: [f64; 3],
    pub row_step_patient_mm: [f64; 3],
    pub pixel_axis_spacing_mm: [f64; 2],
    pub slice_positions_mm: Vec<f64>,
    pub gantry_tilt_deg: Option<f64>,
    pub shear_slope_mm_per_mm: Option<[f64; 2]>,
    pub shear_corrected: bool,
    pub slice_drift_mm: Option<Vec<[f64; 2]>>,
    pub slice_origins_mm: Option<Vec<[f64; 3]>>,
}

#[derive(Debug, Clone)]
pub(crate) struct RenderMetadata {
    pub mm_per_pixel: f64,
    pub screen_edges: ScreenEdges,
    pub image_mapping: ImageMapping,
}

fn render_error(message: impl Into<String>) -> Error {
    Error::Render(message.into())
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn direction_sign(value: f64) -> f64 {
    if value >= 0.0 { 1.0 } else { -1.0 }
}

fn output_dim(span: f64, s: f64, axis: &str) -> Result<usize, Error> {
    if !span.is_finite() || span <= 0.0 {
        return Err(render_error(format!(
            "physical {axis} extent is not positive and finite ({span})"
        )));
    }
    let value = (span / s - 1e-9).ceil();
    if !value.is_finite() || value < 1.0 {
        return Err(render_error(format!(
            "cannot compute output dimension for {axis} extent {span} mm at {s} mm"
        )));
    }
    if value > MAX_IMAGE_DIM as f64 {
        return Err(render_error(format!(
            "requested output dimension {value} along {axis} exceeds the maximum of {MAX_IMAGE_DIM} pixels"
        )));
    }
    Ok(value as usize)
}

fn validate_window(window: Window) -> Result<(), Error> {
    if !window.center.is_finite() || !window.width.is_finite() || window.width <= 0.0 {
        return Err(render_error(format!(
            "window center must be finite and width must be finite and > 0 (center={}, width={})",
            window.center, window.width
        )));
    }
    Ok(())
}

fn prepare_base_geometry_with_min_spacing(
    volume: &Volume,
    min_pixel_size: Option<f64>,
) -> Result<Geometry, Error> {
    if volume.rows == 0 || volume.cols == 0 || volume.slices == 0 {
        return Err(render_error("volume has empty dimensions"));
    }
    if volume.data.len() != volume.slices {
        return Err(render_error(format!(
            "volume has {} slice records but declares {} slices",
            volume.data.len(),
            volume.slices
        )));
    }
    if volume.z_positions_mm.len() != volume.slices {
        return Err(render_error(format!(
            "volume has {} slice positions but declares {} slices",
            volume.z_positions_mm.len(),
            volume.slices
        )));
    }
    if !volume.image_position.iter().all(|v| v.is_finite()) {
        return Err(render_error("volume origin contains non-finite values"));
    }
    for (axis, spacing) in ["z", "y", "x"].iter().zip(volume.spacing_mm) {
        if !spacing.is_finite() || spacing <= 0.0 {
            return Err(render_error(format!(
                "volume spacing along {axis} must be positive and finite, found {spacing}"
            )));
        }
    }
    let expected_samples = volume
        .rows
        .checked_mul(volume.cols)
        .ok_or_else(|| render_error("volume row*column count overflow"))?;
    for (index, slice) in volume.data.iter().enumerate() {
        if !slice.raw.is_empty() && slice.raw.len() != expected_samples {
            return Err(render_error(format!(
                "slice {index} has {} samples, expected {expected_samples}",
                slice.raw.len()
            )));
        }
        if !slice.slope.is_finite() || !slice.intercept.is_finite() {
            return Err(render_error(format!(
                "slice {index} has non-finite rescale slope/intercept"
            )));
        }
    }
    if volume.z_positions_mm.iter().any(|z| !z.is_finite()) {
        return Err(render_error(
            "volume slice positions contain non-finite values",
        ));
    }
    if volume.z_positions_mm[0].abs() > 1e-9 {
        return Err(render_error(
            "volume slice positions must be relative to the first slice (first position 0)",
        ));
    }
    for pair in volume.z_positions_mm.windows(2) {
        if pair[1] <= pair[0] {
            return Err(render_error(
                "volume slice positions must be strictly increasing",
            ));
        }
    }

    let axes = [volume.row_dir, volume.col_dir, volume.normal];
    for (index, axis) in axes.iter().enumerate() {
        if !axis.iter().all(|value| value.is_finite()) {
            return Err(render_error(format!(
                "volume orientation axis {index} contains non-finite values"
            )));
        }
        let length = dot(*axis, *axis).sqrt();
        if !length.is_finite() || (length - 1.0).abs() > BASIS_EPS {
            return Err(render_error(format!(
                "volume orientation basis is not orthonormal: axis {index} has length {length}"
            )));
        }
    }
    for (a, b) in [(0, 1), (0, 2), (1, 2)] {
        if dot(axes[a], axes[b]).abs() > BASIS_EPS {
            return Err(render_error(format!(
                "volume orientation basis is not orthonormal: axes {a} and {b} are not orthogonal"
            )));
        }
    }

    let dx = volume.spacing_mm[2];
    let dy = volume.spacing_mm[1];
    let dz = volume.spacing_mm[0];
    let base_s = dz.min(dy).min(dx);
    let s = match min_pixel_size {
        Some(minimum) => {
            if !minimum.is_finite() || minimum <= 0.0 {
                return Err(render_error(
                    "requested output pixel size must be positive and finite",
                ));
            }
            base_s.max(minimum)
        }
        None => base_s,
    };
    if !s.is_finite() || s <= 0.0 {
        return Err(render_error(
            "smallest volume spacing must be positive and finite",
        ));
    }

    let first_z = volume.z_positions_mm[0];
    let last_z = volume.z_positions_mm[volume.slices - 1];
    let lower = [-dx * 0.5, -dy * 0.5, first_z - dz * 0.5];
    let upper = [
        volume.cols as f64 * dx - dx * 0.5,
        volume.rows as f64 * dy - dy * 0.5,
        last_z + dz * 0.5,
    ];
    if lower
        .iter()
        .chain(upper.iter())
        .any(|value| !value.is_finite())
    {
        return Err(render_error("volume physical extents are not finite"));
    }

    let assignment = assign_axes(axes);
    let (virtual_lower, virtual_upper) = if let Some(tilt) = &volume.gantry_tilt {
        let mut min_drift = [f64::INFINITY; 2];
        let mut max_drift = [f64::NEG_INFINITY; 2];
        for drift in &tilt.slice_drift_mm {
            for axis in 0..2 {
                min_drift[axis] = min_drift[axis].min(drift[axis]);
                max_drift[axis] = max_drift[axis].max(drift[axis]);
            }
        }
        (
            [min_drift[0] - dx * 0.5, min_drift[1] - dy * 0.5, lower[2]],
            [
                max_drift[0] + volume.cols as f64 * dx - dx * 0.5,
                max_drift[1] + volume.rows as f64 * dy - dy * 0.5,
                upper[2],
            ],
        )
    } else {
        (lower, upper)
    };
    Ok(Geometry {
        axes,
        counts: [volume.cols, volume.rows, volume.slices],
        spacing: [dx, dy, dz],
        lower,
        upper,
        virtual_lower,
        virtual_upper,
        shear_corrected: false,
        s,
        assignment,
    })
}

fn plane_normal_axis(geometry: &Geometry, plane: Plane) -> usize {
    let (normal_patient, _, _, _, _) = plane_definition(plane);
    geometry.assignment.axis_of_patient[normal_patient]
}

fn prepare_geometry_for_render_with_min_spacing(
    volume: &Volume,
    plane: Plane,
    is_mip: bool,
    min_pixel_size: Option<f64>,
) -> Result<Geometry, Error> {
    let mut geometry = prepare_base_geometry_with_min_spacing(volume, min_pixel_size)?;
    let normal_axis = plane_normal_axis(&geometry, plane);
    if volume.gantry_tilt.is_some() && (is_mip || normal_axis != AXIS_K) {
        geometry.lower = geometry.virtual_lower;
        geometry.upper = geometry.virtual_upper;
        geometry.shear_corrected = true;
    }
    Ok(geometry)
}

fn prepare_geometry_for_render(
    volume: &Volume,
    plane: Plane,
    is_mip: bool,
) -> Result<Geometry, Error> {
    prepare_geometry_for_render_with_min_spacing(volume, plane, is_mip, None)
}

fn patient_direction(patient_axis: usize, positive: bool) -> EdgeDirection {
    match (patient_axis, positive) {
        (0, true) => EdgeDirection {
            direction: "patient-left",
            code: "L",
        },
        (0, false) => EdgeDirection {
            direction: "patient-right",
            code: "R",
        },
        (1, true) => EdgeDirection {
            direction: "posterior",
            code: "P",
        },
        (1, false) => EdgeDirection {
            direction: "anterior",
            code: "A",
        },
        (_, true) => EdgeDirection {
            direction: "superior",
            code: "S",
        },
        (_, false) => EdgeDirection {
            direction: "inferior",
            code: "I",
        },
    }
}

fn screen_edges(geometry: &Geometry, config: &PlaneConfig) -> ScreenEdges {
    let h_patient = geometry.assignment.patient_of_axis[config.h_axis];
    let h_axis_sign = if dot(geometry.axes[config.h_axis], unit_patient_axis(h_patient)) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let left_sign = if config.h_sign >= 0.0 {
        -h_axis_sign
    } else {
        h_axis_sign
    };
    let left = patient_direction(h_patient, left_sign >= 0.0);
    let right = patient_direction(h_patient, left_sign < 0.0);

    let v_patient = geometry.assignment.patient_of_axis[config.v_axis];
    let v_axis_sign = if dot(geometry.axes[config.v_axis], unit_patient_axis(v_patient)) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let top_sign = if config.v_sign >= 0.0 {
        -v_axis_sign
    } else {
        v_axis_sign
    };
    let top = patient_direction(v_patient, top_sign >= 0.0);
    let bottom = patient_direction(v_patient, top_sign < 0.0);
    ScreenEdges {
        left,
        right,
        top,
        bottom,
    }
}

#[inline]
fn display_byte(level: u8, monochrome1: bool) -> u8 {
    if monochrome1 { 255 - level } else { level }
}

fn native_point_patient_mm(volume: &Volume, geometry: &Geometry, coords: [f64; 3]) -> [f64; 3] {
    let mut point = [0.0; 3];
    for (component, coordinate) in point.iter_mut().enumerate() {
        *coordinate = volume.image_position[component]
            + geometry.axes[0][component] * coords[0]
            + geometry.axes[1][component] * coords[1]
            + geometry.axes[2][component] * coords[2];
    }
    point
}

fn slice_positions_uniform(volume: &Volume) -> bool {
    if volume.slices <= 2 {
        return true;
    }
    let gap = volume.z_positions_mm[1] - volume.z_positions_mm[0];
    volume
        .z_positions_mm
        .windows(2)
        .all(|pair| ((pair[1] - pair[0]) - gap).abs() <= 1e-9 * gap.abs().max(1.0))
}

fn image_mapping(
    volume: &Volume,
    geometry: &Geometry,
    config: &PlaneConfig,
    native_index: Option<usize>,
    fixed_normal_mm: Option<f64>,
) -> ImageMapping {
    let tilt = volume.gantry_tilt.as_ref();
    let s = geometry.s;
    let h_origin = screen_axis_coordinate(geometry, config.h_axis, 0, config.h_sign);
    let v_origin = screen_axis_coordinate(geometry, config.v_axis, 0, config.v_sign);
    let h_step = if config.h_sign >= 0.0 { s } else { -s };
    let v_step = if config.v_sign >= 0.0 { s } else { -s };
    let (normal_origin, normal_projection, fixed_normal_voxel_index) = match native_index {
        Some(index) => (
            fixed_normal_mm.unwrap_or_else(|| {
                axis_center_coordinate(volume, geometry, config.normal_axis, index)
            }),
            "slice",
            Some(index),
        ),
        None => (0.0, "mip", None),
    };
    let mut origin_axis_mm = [0.0; 3];
    origin_axis_mm[config.h_axis] = h_origin;
    origin_axis_mm[config.v_axis] = v_origin;
    origin_axis_mm[config.normal_axis] = normal_origin;
    let voxel_origin_axis = origin_axis_mm;
    if let Some(tilt) = tilt
        && !geometry.shear_corrected
        && config.normal_axis == AXIS_K
        && let Some(k) = fixed_normal_voxel_index
        && let Some(drift) = tilt.slice_drift_mm.get(k)
    {
        origin_axis_mm[AXIS_I] += drift[0];
        origin_axis_mm[AXIS_J] += drift[1];
    }
    let mut column_step_mm = [0.0; 3];
    column_step_mm[config.h_axis] = h_step;
    let mut row_step_mm = [0.0; 3];
    row_step_mm[config.v_axis] = v_step;

    let origin_patient_mm = native_point_patient_mm(volume, geometry, origin_axis_mm);
    let mut column_step_patient_mm = [0.0; 3];
    let mut row_step_patient_mm = [0.0; 3];
    for component in 0..3 {
        column_step_patient_mm[component] = geometry.axes[config.h_axis][component] * h_step;
        row_step_patient_mm[component] = geometry.axes[config.v_axis][component] * v_step;
    }

    let dx = geometry.spacing[AXIS_I];
    let dy = geometry.spacing[AXIS_J];
    let uniform_z = slice_positions_uniform(volume);
    let z_gap = if volume.slices > 1 {
        volume.z_positions_mm[1] - volume.z_positions_mm[0]
    } else {
        geometry.spacing[AXIS_K].max(f64::MIN_POSITIVE)
    };
    let k_index_for_mm = |z_mm: f64| -> f64 {
        let sample = axis_sample(volume, geometry, AXIS_K, z_mm);
        sample.index0 as f64 + sample.fraction * sample.index1.saturating_sub(sample.index0) as f64
    };

    let mut origin_voxel = [0.0; 3];
    let mut column_step_voxel = [0.0; 3];
    let mut row_step_voxel = [0.0; 3];
    let mut voxel_affine_exact = true;
    for axis in 0..3 {
        if axis == config.normal_axis {
            origin_voxel[axis] = match fixed_normal_voxel_index {
                Some(index) => index as f64,
                None => 0.0,
            };
            continue;
        }
        let column_mm = if axis == config.h_axis { h_step } else { 0.0 };
        let row_mm = if axis == config.v_axis { v_step } else { 0.0 };
        let (origin, column_step, row_step) = match axis {
            AXIS_I => (voxel_origin_axis[axis] / dx, column_mm / dx, row_mm / dx),
            AXIS_J => (voxel_origin_axis[axis] / dy, column_mm / dy, row_mm / dy),
            _ => {
                if uniform_z && z_gap != 0.0 {
                    (
                        voxel_origin_axis[axis] / z_gap,
                        column_mm / z_gap,
                        row_mm / z_gap,
                    )
                } else {
                    voxel_affine_exact = false;
                    let step_source = if z_gap != 0.0 {
                        z_gap
                    } else {
                        geometry.spacing[AXIS_K].max(f64::MIN_POSITIVE)
                    };
                    (
                        k_index_for_mm(voxel_origin_axis[axis]),
                        column_mm / step_source,
                        row_mm / step_source,
                    )
                }
            }
        };
        origin_voxel[axis] = origin;
        column_step_voxel[axis] = column_step;
        row_step_voxel[axis] = row_step;
    }
    if geometry.shear_corrected {
        voxel_affine_exact = false;
    }

    ImageMapping {
        width: config.width,
        height: config.height,
        column_axis: config.h_axis,
        row_axis: config.v_axis,
        normal_axis: config.normal_axis,
        column_direction: if h_step >= 0.0 { 1 } else { -1 },
        row_direction: if v_step >= 0.0 { 1 } else { -1 },
        normal_projection,
        fixed_normal_voxel_index,
        voxel_affine_exact,
        origin_voxel,
        column_step_voxel,
        row_step_voxel,
        origin_axis_mm,
        column_step_mm,
        row_step_mm,
        origin_patient_mm,
        column_step_patient_mm,
        row_step_patient_mm,
        pixel_axis_spacing_mm: [dx, dy],
        slice_positions_mm: volume.z_positions_mm.clone(),
        gantry_tilt_deg: tilt.map(|tilt| tilt.signed_angle_deg),
        shear_slope_mm_per_mm: tilt.map(|tilt| tilt.slope_mm_per_mm),
        shear_corrected: geometry.shear_corrected,
        slice_drift_mm: tilt.map(|tilt| tilt.slice_drift_mm.clone()),
        slice_origins_mm: tilt.map(|tilt| tilt.slice_origins_mm.clone()),
    }
}

fn downscale_spans(source_len: usize, target_len: usize, scale: f64) -> Vec<Vec<(usize, f64)>> {
    let mut spans = Vec::with_capacity(target_len);
    for destination in 0..target_len {
        let start = destination as f64 * scale;
        let end = (destination + 1) as f64 * scale;
        let first = (start.floor() as usize).min(source_len.saturating_sub(1));
        let last = (end.ceil() as usize).clamp(first + 1, source_len);
        let mut weights = Vec::new();
        let mut total = 0.0_f64;
        for source in first..last {
            let overlap_start = start.max(source as f64);
            let overlap_end = end.min((source + 1) as f64);
            let weight = (overlap_end - overlap_start).max(0.0);
            if weight > 0.0 {
                weights.push((source, weight));
                total += weight;
            }
        }
        if weights.is_empty() {
            let center = ((start + end) * 0.5).floor() as usize;
            weights.push((center.min(source_len - 1), 1.0));
        } else if total > 0.0 {
            for (_, weight) in &mut weights {
                *weight /= total;
            }
        }
        spans.push(weights);
    }
    spans
}

fn downscale_area(
    source: &RenderedImage,
    target_width: usize,
    target_height: usize,
    scale: f64,
) -> RenderedImage {
    let x_spans = downscale_spans(source.width, target_width, scale);
    let y_spans = downscale_spans(source.height, target_height, scale);
    let mut pixels = Vec::with_capacity(target_width * target_height);
    for y_span in &y_spans {
        for x_span in &x_spans {
            let mut sum = 0.0_f64;
            for &(source_y, weight_y) in y_span {
                let row_offset = source_y * source.width;
                for &(source_x, weight_x) in x_span {
                    sum += source.pixels[row_offset + source_x] as f64 * weight_x * weight_y;
                }
            }
            pixels.push(sum.round().clamp(0.0, 255.0) as u8);
        }
    }
    RenderedImage {
        width: target_width,
        height: target_height,
        pixels,
    }
}

fn downscale_max(
    source: &RenderedImage,
    target_width: usize,
    target_height: usize,
    scale: f64,
) -> RenderedImage {
    let x_spans = downscale_spans(source.width, target_width, scale);
    let y_spans = downscale_spans(source.height, target_height, scale);
    let mut pixels = Vec::with_capacity(target_width * target_height);
    for y_span in &y_spans {
        for x_span in &x_spans {
            let mut maximum = 0u8;
            for &(source_y, _) in y_span {
                let row_offset = source_y * source.width;
                for &(source_x, _) in x_span {
                    maximum = maximum.max(source.pixels[row_offset + source_x]);
                }
            }
            pixels.push(maximum);
        }
    }
    RenderedImage {
        width: target_width,
        height: target_height,
        pixels,
    }
}

fn capped_geometry(
    volume: &Volume,
    plane: Plane,
    is_mip: bool,
    max_size: usize,
) -> Result<(Geometry, PlaneConfig), Error> {
    if max_size == 0 {
        return Err(render_error("image max_size must be at least 1 pixel"));
    }
    let base_geometry = prepare_geometry_for_render_with_min_spacing(volume, plane, is_mip, None)?;
    let (_, h_patient, _, v_patient, _) = plane_definition(plane);
    let h_axis = base_geometry.assignment.axis_of_patient[h_patient];
    let v_axis = base_geometry.assignment.axis_of_patient[v_patient];
    let span_h = base_geometry.upper[h_axis] - base_geometry.lower[h_axis];
    let span_v = base_geometry.upper[v_axis] - base_geometry.lower[v_axis];
    let base_width = (span_h / base_geometry.s - 1e-9).ceil();
    let base_height = (span_v / base_geometry.s - 1e-9).ceil();
    if base_width.is_finite()
        && base_height.is_finite()
        && base_width >= 1.0
        && base_height >= 1.0
        && base_width <= max_size as f64
        && base_height <= max_size as f64
    {
        let base_config = plane_config(&base_geometry, plane)?;
        if base_config.width <= max_size && base_config.height <= max_size {
            return Ok((base_geometry, base_config));
        }
    }
    let mut target = base_geometry
        .s
        .max(span_h / max_size as f64)
        .max(span_v / max_size as f64);
    if !target.is_finite() || target <= 0.0 {
        return Err(render_error(
            "could not compute a valid pixel size for the requested max_size",
        ));
    }
    for _ in 0..32 {
        let geometry =
            prepare_geometry_for_render_with_min_spacing(volume, plane, is_mip, Some(target))?;
        let config = plane_config(&geometry, plane)?;
        if config.width <= max_size && config.height <= max_size {
            return Ok((geometry, config));
        }
        let largest = config.width.max(config.height);
        target *= (largest as f64 / max_size as f64).max(1.0) * (1.0 + 1e-12);
        if !target.is_finite() {
            return Err(render_error(
                "could not compute a valid pixel size for the requested max_size",
            ));
        }
    }
    Err(render_error(
        "could not cap image dimensions to max_size after repeated attempts",
    ))
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct CropRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

fn crop_axis_bounds(
    geometry: &mut Geometry,
    axis: usize,
    sign: f64,
    start: f64,
    length: f64,
    pixel_size: f64,
) {
    let old_lower = geometry.lower[axis];
    let old_upper = geometry.upper[axis];
    let start_mm = start * pixel_size;
    let end_mm = (start + length) * pixel_size;
    if sign >= 0.0 {
        geometry.lower[axis] = old_lower + start_mm;
        geometry.upper[axis] = old_lower + end_mm;
    } else {
        geometry.upper[axis] = old_upper - start_mm;
        geometry.lower[axis] = old_upper - end_mm;
    }
}

fn prepare_view_geometry(
    volume: &Volume,
    plane: Plane,
    is_mip: bool,
    max_size: usize,
    crop: Option<CropRect>,
    zoom: f64,
) -> Result<(Geometry, PlaneConfig), Error> {
    if max_size == 0 {
        return Err(render_error("image max_size must be at least 1 pixel"));
    }
    if !zoom.is_finite() || zoom <= 0.0 {
        return Err(render_error("zoom must be a positive finite number"));
    }
    let (mut geometry, reference_config) = capped_geometry(volume, plane, is_mip, max_size)?;
    let reference_s = geometry.s;
    let rect = match crop {
        Some(rect) => {
            if !rect.x.is_finite()
                || !rect.y.is_finite()
                || !rect.width.is_finite()
                || !rect.height.is_finite()
                || rect.x < 0.0
                || rect.y < 0.0
                || rect.width <= 0.0
                || rect.height <= 0.0
            {
                return Err(render_error(
                    "crop requires finite x >= 0, y >= 0, width > 0, and height > 0",
                ));
            }
            let ref_width = reference_config.width as f64;
            let ref_height = reference_config.height as f64;
            if rect.x + rect.width > ref_width + 1e-9 || rect.y + rect.height > ref_height + 1e-9 {
                return Err(render_error(format!(
                    "crop ({}, {}) {}x{} exceeds the rendered image bounds {}x{}",
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                    reference_config.width,
                    reference_config.height
                )));
            }
            crop_axis_bounds(
                &mut geometry,
                reference_config.h_axis,
                reference_config.h_sign,
                rect.x,
                rect.width,
                reference_s,
            );
            crop_axis_bounds(
                &mut geometry,
                reference_config.v_axis,
                reference_config.v_sign,
                rect.y,
                rect.height,
                reference_s,
            );
            rect
        }
        None => CropRect {
            x: 0.0,
            y: 0.0,
            width: reference_config.width as f64,
            height: reference_config.height as f64,
        },
    };
    let span_h = geometry.upper[reference_config.h_axis] - geometry.lower[reference_config.h_axis];
    let span_v = geometry.upper[reference_config.v_axis] - geometry.lower[reference_config.v_axis];
    let mut target_s = reference_s / zoom;
    let max_span = span_h.max(span_v);
    if max_span > 0.0 && max_span / max_size as f64 > target_s {
        target_s = max_span / max_size as f64;
    }
    for _ in 0..32 {
        geometry.s = target_s;
        let config = plane_config(&geometry, plane)?;
        if config.width <= max_size && config.height <= max_size {
            let _ = rect;
            return Ok((geometry, config));
        }
        let largest = config.width.max(config.height);
        target_s *= (largest as f64 / max_size as f64).max(1.0) * (1.0 + 1e-12);
        if !target_s.is_finite() {
            return Err(render_error(
                "could not compute a valid pixel size for the requested crop/zoom",
            ));
        }
    }
    Err(render_error(
        "could not cap cropped/zoomed image dimensions to max_size after repeated attempts",
    ))
}

pub(crate) fn view_metadata(
    volume: &Volume,
    plane: Plane,
    index: Option<usize>,
    is_mip: bool,
    max_size: usize,
    crop: Option<CropRect>,
    zoom: f64,
) -> Result<RenderMetadata, Error> {
    if is_mip && index.is_some() {
        return Err(render_error("MIP metadata cannot have a slice index"));
    }
    let (geometry, config) = prepare_view_geometry(volume, plane, is_mip, max_size, crop, zoom)?;
    match index {
        Some(index) => {
            let native_index = canonical_plane_native_index(&geometry, &config, plane, index)?;
            let fixed = if geometry.shear_corrected {
                virtual_normal_coordinate(&geometry, &config, plane, index)
            } else {
                axis_center_coordinate(volume, &geometry, config.normal_axis, native_index)
            };
            Ok(render_metadata(
                volume,
                &geometry,
                &config,
                Some(native_index),
                Some(fixed),
            ))
        }
        None => Ok(render_metadata(volume, &geometry, &config, None, None)),
    }
}

/// Returns (patient normal axis, patient horizontal axis and desired screen
/// direction sign, patient vertical axis and desired screen-down sign).
fn plane_definition(plane: Plane) -> (usize, usize, f64, usize, f64) {
    match plane {
        // Axial: right on screen left (+X), anterior at top (+Y down).
        Plane::Axial => (2, 0, 1.0, 1, 1.0),
        // Coronal: right on screen left (+X), superior at top (-Z down).
        Plane::Coronal => (1, 0, 1.0, 2, -1.0),
        // Sagittal: anterior on screen left (+Y), superior at top (-Z down).
        Plane::Sagittal => (0, 1, 1.0, 2, -1.0),
    }
}

fn plane_config(geometry: &Geometry, plane: Plane) -> Result<PlaneConfig, Error> {
    let (normal_patient, h_patient, h_desired, v_patient, v_desired) = plane_definition(plane);
    let normal_axis = geometry.assignment.axis_of_patient[normal_patient];
    let h_axis = geometry.assignment.axis_of_patient[h_patient];
    let v_axis = geometry.assignment.axis_of_patient[v_patient];
    let h_sign =
        direction_sign(dot(geometry.axes[h_axis], unit_patient_axis(h_patient)) * h_desired);
    let v_sign =
        direction_sign(dot(geometry.axes[v_axis], unit_patient_axis(v_patient)) * v_desired);
    let width = output_dim(
        geometry.upper[h_axis] - geometry.lower[h_axis],
        geometry.s,
        "screen horizontal",
    )?;
    let height = output_dim(
        geometry.upper[v_axis] - geometry.lower[v_axis],
        geometry.s,
        "screen vertical",
    )?;
    Ok(PlaneConfig {
        normal_axis,
        h_axis,
        v_axis,
        h_sign,
        v_sign,
        width,
        height,
    })
}

fn canonical_plane_native_index(
    geometry: &Geometry,
    config: &PlaneConfig,
    plane: Plane,
    index: usize,
) -> Result<usize, Error> {
    let count = if geometry.shear_corrected && config.normal_axis != AXIS_K {
        output_dim(
            geometry.upper[config.normal_axis] - geometry.lower[config.normal_axis],
            geometry.s,
            "plane normal",
        )?
    } else {
        geometry.counts[config.normal_axis]
    };
    if index >= count {
        let max = count.saturating_sub(1);
        return Err(render_error(format!(
            "{} index {index} is out of range 0..{max}",
            plane.as_str()
        )));
    }
    let (normal_patient, _, _, _, _) = plane_definition(plane);
    let component = geometry.axes[config.normal_axis][normal_patient];
    // Canonical plane ordering: index 0 is the minimum patient coordinate
    // along the plane's normal axis (most inferior / anterior / patient-right
    // for axial / coronal / sagittal), increasing along the positive patient
    // axis. If the native volume axis runs opposite that patient axis, reverse
    // the native plane index.
    if component >= 0.0 {
        Ok(index)
    } else {
        Ok(count - 1 - index)
    }
}

fn virtual_normal_coordinate(
    geometry: &Geometry,
    config: &PlaneConfig,
    plane: Plane,
    index: usize,
) -> f64 {
    let (normal_patient, _, _, _, _) = plane_definition(plane);
    let component = geometry.axes[config.normal_axis][normal_patient];
    if component >= 0.0 {
        geometry.lower[config.normal_axis] + (index as f64 + 0.5) * geometry.s
    } else {
        geometry.upper[config.normal_axis] - (index as f64 + 0.5) * geometry.s
    }
}

/// Native slice indices that must be pixel-loaded before `render_slice`.
/// When the plane normal is the volume slices axis, only the selected native
/// slice is needed; otherwise the plane spans the slices axis and needs all.
pub(crate) fn slice_required_native_slices(
    volume: &Volume,
    plane: Plane,
    index: usize,
) -> Result<Vec<usize>, Error> {
    let geometry = prepare_geometry_for_render(volume, plane, false)?;
    let config = plane_config(&geometry, plane)?;
    let native_index = canonical_plane_native_index(&geometry, &config, plane, index)?;
    if config.normal_axis == AXIS_K {
        Ok(vec![native_index])
    } else {
        Ok((0..volume.slices).collect())
    }
}

fn axis_center_coordinate(
    volume: &Volume,
    geometry: &Geometry,
    axis: usize,
    native_index: usize,
) -> f64 {
    match axis {
        AXIS_I => native_index as f64 * geometry.spacing[AXIS_I],
        AXIS_J => native_index as f64 * geometry.spacing[AXIS_J],
        AXIS_K => volume.z_positions_mm[native_index],
        _ => 0.0,
    }
}

fn screen_axis_coordinate(geometry: &Geometry, axis: usize, pixel_index: usize, sign: f64) -> f64 {
    let offset = (pixel_index as f64 + 0.5) * geometry.s;
    if sign >= 0.0 {
        geometry.lower[axis] + offset
    } else {
        geometry.upper[axis] - offset
    }
}

fn checked_pixel_count(width: usize, height: usize) -> Result<usize, Error> {
    if width == 0 || height == 0 {
        return Err(render_error("output image has an empty dimension"));
    }
    if width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return Err(render_error(format!(
            "requested output image {width}x{height} exceeds the maximum dimension of {MAX_IMAGE_DIM} pixels"
        )));
    }
    let pixels = width
        .checked_mul(height)
        .ok_or_else(|| render_error("output pixel count overflow"))?;
    if pixels > MAX_IMAGE_PIXELS {
        return Err(render_error(format!(
            "requested output image {width}x{height} ({pixels} pixels) exceeds the limit of {MAX_IMAGE_PIXELS} pixels"
        )));
    }
    Ok(pixels)
}

/// Precomputed interpolation position for one native volume axis, computed
/// with the exact same arithmetic and clamping rules as `sample_native`.
#[derive(Debug, Clone, Copy)]
struct AxisSample {
    index0: usize,
    index1: usize,
    fraction: f64,
}

fn axis_sample(volume: &Volume, geometry: &Geometry, axis: usize, coordinate: f64) -> AxisSample {
    match axis {
        AXIS_I | AXIS_J => {
            let (spacing, count) = if axis == AXIS_I {
                (geometry.spacing[AXIS_I], volume.cols)
            } else {
                (geometry.spacing[AXIS_J], volume.rows)
            };
            let raw = coordinate / spacing;
            let max = (count - 1) as f64;
            let clamped = if raw.is_nan() {
                0.0
            } else {
                raw.clamp(0.0, max)
            };
            let index0 = (clamped.floor() as usize).min(count - 1);
            let index1 = (index0 + 1).min(count - 1);
            let fraction = if index0 == index1 {
                0.0
            } else {
                clamped - index0 as f64
            };
            AxisSample {
                index0,
                index1,
                fraction,
            }
        }
        AXIS_K => {
            let first_z = volume.z_positions_mm[0];
            let last_z = volume.z_positions_mm[volume.slices - 1];
            let z_clamped = if coordinate.is_nan() {
                first_z
            } else {
                coordinate.clamp(first_z, last_z)
            };
            let (index0, index1, fraction) = if volume.slices == 1 || z_clamped <= first_z {
                (0, 0, 0.0)
            } else if z_clamped >= last_z {
                let last = volume.slices - 1;
                (last, last, 0.0)
            } else {
                let upper = volume.z_positions_mm.partition_point(|&z| z <= z_clamped);
                let index0 = upper.saturating_sub(1).min(volume.slices - 1);
                let index1 = upper.min(volume.slices - 1);
                if index0 == index1 {
                    (index0, index1, 0.0)
                } else {
                    let span = volume.z_positions_mm[index1] - volume.z_positions_mm[index0];
                    let fraction = if span > 0.0 {
                        ((z_clamped - volume.z_positions_mm[index0]) / span).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    (index0, index1, fraction)
                }
            };
            AxisSample {
                index0,
                index1,
                fraction,
            }
        }
        _ => AxisSample {
            index0: 0,
            index1: 0,
            fraction: 0.0,
        },
    }
}

#[inline(always)]
fn rescaled_at_direct(volume: &Volume, i: usize, j: usize, k: usize, all_loaded: bool) -> f64 {
    if !all_loaded {
        return volume.rescaled_at(i, j, k);
    }
    let slice = &volume.data[k];
    let value = f64::from(slice.raw_value_at(j * volume.cols + i)) * slice.slope + slice.intercept;
    if value == 0.0 { 0.0 } else { value }
}

#[inline(always)]
fn sample_axes(
    volume: &Volume,
    i_pos: AxisSample,
    j_pos: AxisSample,
    k_pos: AxisSample,
    all_loaded: bool,
) -> f64 {
    let fi = i_pos.fraction;
    let fj = j_pos.fraction;
    let fz = k_pos.fraction;
    let bilinear = |k: usize| -> f64 {
        let v00 = rescaled_at_direct(volume, i_pos.index0, j_pos.index0, k, all_loaded);
        if fi == 0.0 && fj == 0.0 {
            return v00;
        }
        if fj == 0.0 {
            let v10 = rescaled_at_direct(volume, i_pos.index1, j_pos.index0, k, all_loaded);
            return v00 + (v10 - v00) * fi;
        }
        if fi == 0.0 {
            let v01 = rescaled_at_direct(volume, i_pos.index0, j_pos.index1, k, all_loaded);
            return v00 + (v01 - v00) * fj;
        }
        let v10 = rescaled_at_direct(volume, i_pos.index1, j_pos.index0, k, all_loaded);
        let v01 = rescaled_at_direct(volume, i_pos.index0, j_pos.index1, k, all_loaded);
        let v11 = rescaled_at_direct(volume, i_pos.index1, j_pos.index1, k, all_loaded);
        let near_row = v00 + (v10 - v00) * fi;
        let far_row = v01 + (v11 - v01) * fi;
        near_row + (far_row - near_row) * fj
    };
    if k_pos.index0 == k_pos.index1 || fz <= 0.0 {
        bilinear(k_pos.index0)
    } else if fz >= 1.0 {
        bilinear(k_pos.index1)
    } else {
        let a = bilinear(k_pos.index0);
        let b = bilinear(k_pos.index1);
        a + (b - a) * fz
    }
}

fn available_threads(work_items: usize, total_samples: usize) -> usize {
    if total_samples < PARALLEL_WORK_THRESHOLD || work_items <= 1 {
        return 1;
    }
    let available = thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(1);
    available.min(work_items).max(1)
}

fn parallel_rows<F>(width: usize, height: usize, total_samples: usize, compute_row: &F) -> Vec<u8>
where
    F: Fn(usize, &mut [u8]) + Sync,
{
    let mut pixels = vec![0u8; width * height];
    let threads = available_threads(height, total_samples);
    if threads <= 1 {
        for (row, out_row) in pixels.chunks_mut(width).enumerate() {
            compute_row(row, out_row);
        }
        return pixels;
    }
    let rows_per_chunk = height.div_ceil(threads);
    thread::scope(|scope| {
        for (chunk_index, chunk) in pixels.chunks_mut(rows_per_chunk * width).enumerate() {
            let start_row = chunk_index * rows_per_chunk;
            let rows = chunk.len() / width;
            scope.spawn(move || {
                for local_row in 0..rows {
                    let row = start_row + local_row;
                    let out_row = &mut chunk[local_row * width..(local_row + 1) * width];
                    compute_row(row, out_row);
                }
            });
        }
    });
    pixels
}

fn depth_coordinates(volume: &Volume, geometry: &Geometry, axis: usize) -> Vec<f64> {
    match axis {
        AXIS_I => (0..volume.cols)
            .map(|i| i as f64 * geometry.spacing[AXIS_I])
            .collect(),
        AXIS_J => (0..volume.rows)
            .map(|j| j as f64 * geometry.spacing[AXIS_J])
            .collect(),
        AXIS_K => volume.z_positions_mm.clone(),
        _ => Vec::new(),
    }
}

fn raw_index_in_footprint(raw: f64, count: usize) -> bool {
    raw.is_finite() && raw >= -0.5 - 1e-9 && raw <= count as f64 - 0.5 + 1e-9
}

fn bilinear_raw(volume: &Volume, i_raw: f64, j_raw: f64, k: usize, all_loaded: bool) -> f64 {
    let make_axis_sample = |raw: f64, count: usize| -> AxisSample {
        let max = (count - 1) as f64;
        let clamped = if raw.is_nan() {
            0.0
        } else {
            raw.clamp(0.0, max)
        };
        let index0 = (clamped.floor() as usize).min(count - 1);
        let index1 = (index0 + 1).min(count - 1);
        let fraction = if index0 == index1 {
            0.0
        } else {
            clamped - index0 as f64
        };
        AxisSample {
            index0,
            index1,
            fraction,
        }
    };
    let i_pos = make_axis_sample(i_raw, volume.cols);
    let j_pos = make_axis_sample(j_raw, volume.rows);
    let k_pos = AxisSample {
        index0: k,
        index1: k,
        fraction: 0.0,
    };
    sample_axes(volume, i_pos, j_pos, k_pos, all_loaded)
}

/// Sample the shear-corrected virtual volume at native-axis coordinates
/// `[I, J, K]` in millimetres relative to the first slice origin. Native
/// acquired pixels exist only on slice planes K; points outside a slice's
/// acquired in-plane footprint return `None` so callers can mask them.
fn sample_virtual(
    volume: &Volume,
    geometry: &Geometry,
    coords: [f64; 3],
    all_loaded: bool,
) -> Option<f64> {
    let tilt = volume.gantry_tilt.as_ref()?;
    let k_pos = axis_sample(volume, geometry, AXIS_K, coords[AXIS_K]);
    let sample_slice = |k: usize| -> Option<f64> {
        let drift = tilt.slice_drift_mm.get(k)?;
        let raw_i = (coords[AXIS_I] - drift[0]) / geometry.spacing[AXIS_I];
        let raw_j = (coords[AXIS_J] - drift[1]) / geometry.spacing[AXIS_J];
        if !raw_index_in_footprint(raw_i, volume.cols)
            || !raw_index_in_footprint(raw_j, volume.rows)
        {
            return None;
        }
        Some(bilinear_raw(volume, raw_i, raw_j, k, all_loaded))
    };
    if k_pos.index0 == k_pos.index1 || k_pos.fraction <= 0.0 {
        sample_slice(k_pos.index0)
    } else if k_pos.fraction >= 1.0 {
        sample_slice(k_pos.index1)
    } else {
        match (sample_slice(k_pos.index0), sample_slice(k_pos.index1)) {
            (Some(a), Some(b)) => Some(a + (b - a) * k_pos.fraction),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }
}

fn sheared_depth_coordinates(
    volume: &Volume,
    geometry: &Geometry,
    axis: usize,
) -> Result<Vec<f64>, Error> {
    if axis == AXIS_K {
        return Ok(volume.z_positions_mm.clone());
    }
    let tilt = volume
        .gantry_tilt
        .as_ref()
        .ok_or_else(|| render_error("missing shear metadata for corrected MIP"))?;
    let drift_index = if axis == AXIS_I { 0 } else { 1 };
    let count = if axis == AXIS_I {
        volume.cols
    } else {
        volume.rows
    };
    let spacing = geometry.spacing[axis];
    let mut min_drift = f64::INFINITY;
    let mut max_drift = f64::NEG_INFINITY;
    for drift in &tilt.slice_drift_mm {
        min_drift = min_drift.min(drift[drift_index]);
        max_drift = max_drift.max(drift[drift_index]);
    }
    let start = min_drift;
    let end = max_drift + (count.saturating_sub(1)) as f64 * spacing;
    let mut coordinates = Vec::new();
    let mut value = start;
    while value <= end + 1e-9 {
        coordinates.push(value);
        if coordinates.len() > MAX_IMAGE_DIM {
            return Err(render_error(
                "sheared MIP depth extent exceeds the supported sample limit",
            ));
        }
        value += spacing;
    }
    if coordinates.last().is_none_or(|&last| last < end - 1e-9) {
        coordinates.push(end);
    }
    Ok(coordinates)
}

fn render_slice_sheared(
    volume: &Volume,
    geometry: &Geometry,
    config: &PlaneConfig,
    fixed_normal: f64,
    window: Window,
) -> Result<RenderedImage, Error> {
    let total = checked_pixel_count(config.width, config.height)?;
    let expected_samples = volume.rows * volume.cols;
    let monochrome1 = volume.monochrome1;
    let all_loaded = volume
        .data
        .iter()
        .all(|slice| slice.raw.len() == expected_samples);
    let h_coordinates: Vec<f64> = (0..config.width)
        .map(|col| screen_axis_coordinate(geometry, config.h_axis, col, config.h_sign))
        .collect();
    let v_coordinates: Vec<f64> = (0..config.height)
        .map(|row| screen_axis_coordinate(geometry, config.v_axis, row, config.v_sign))
        .collect();
    let compute_row = |row: usize, out_row: &mut [u8]| {
        let v_coordinate = v_coordinates[row];
        for (col, out_pixel) in out_row.iter_mut().enumerate() {
            let mut coords = [0.0; 3];
            coords[config.h_axis] = h_coordinates[col];
            coords[config.v_axis] = v_coordinate;
            coords[config.normal_axis] = fixed_normal;
            *out_pixel = match sample_virtual(volume, geometry, coords, all_loaded) {
                Some(value) => display_byte(window.level(value), monochrome1),
                None => 0,
            };
        }
    };
    let pixels = parallel_rows(config.width, config.height, total, &compute_row);
    Ok(RenderedImage {
        width: config.width,
        height: config.height,
        pixels,
    })
}

fn render_mip_sheared(
    volume: &Volume,
    window: Window,
    geometry: &Geometry,
    config: &PlaneConfig,
) -> Result<RenderedImage, Error> {
    let total = checked_pixel_count(config.width, config.height)?;
    let expected_samples = volume.rows * volume.cols;
    let monochrome1 = volume.monochrome1;
    let all_loaded = volume
        .data
        .iter()
        .all(|slice| slice.raw.len() == expected_samples);
    let depth = sheared_depth_coordinates(volume, geometry, config.normal_axis)?;
    if depth.is_empty() {
        return Err(render_error("MIP has no depth samples"));
    }
    let h_coordinates: Vec<f64> = (0..config.width)
        .map(|col| screen_axis_coordinate(geometry, config.h_axis, col, config.h_sign))
        .collect();
    let v_coordinates: Vec<f64> = (0..config.height)
        .map(|row| screen_axis_coordinate(geometry, config.v_axis, row, config.v_sign))
        .collect();
    let total_samples = total.saturating_mul(depth.len());
    let compute_row = |row: usize, out_row: &mut [u8]| {
        let v_coordinate = v_coordinates[row];
        for (col, out_pixel) in out_row.iter_mut().enumerate() {
            let mut coords = [0.0; 3];
            coords[config.h_axis] = h_coordinates[col];
            coords[config.v_axis] = v_coordinate;
            let mut maximum: Option<f64> = None;
            for &depth_coordinate in &depth {
                coords[config.normal_axis] = depth_coordinate;
                if let Some(value) = sample_virtual(volume, geometry, coords, all_loaded) {
                    maximum = Some(match maximum {
                        Some(current) => current.max(value),
                        None => value,
                    });
                }
            }
            *out_pixel = match maximum {
                Some(value) => display_byte(window.level(value), monochrome1),
                None => 0,
            };
        }
    };
    let pixels = parallel_rows(config.width, config.height, total_samples, &compute_row);
    Ok(RenderedImage {
        width: config.width,
        height: config.height,
        pixels,
    })
}

fn render_slice_with_geometry(
    volume: &Volume,
    plane: Plane,
    index: usize,
    window: Window,
    geometry: &Geometry,
    config: &PlaneConfig,
) -> Result<(RenderedImage, usize, f64), Error> {
    let native_index = canonical_plane_native_index(geometry, config, plane, index)?;
    if geometry.shear_corrected {
        let fixed_normal = virtual_normal_coordinate(geometry, config, plane, index);
        let image = render_slice_sheared(volume, geometry, config, fixed_normal, window)?;
        return Ok((image, native_index, fixed_normal));
    }
    let total = checked_pixel_count(config.width, config.height)?;
    let expected_samples = volume.rows * volume.cols;
    let monochrome1 = volume.monochrome1;
    let all_loaded = volume
        .data
        .iter()
        .all(|slice| slice.raw.len() == expected_samples);
    let fixed = axis_center_coordinate(volume, geometry, config.normal_axis, native_index);
    let normal_pos = axis_sample(volume, geometry, config.normal_axis, fixed);
    let h_positions: Vec<AxisSample> = (0..config.width)
        .map(|col| {
            let coordinate = screen_axis_coordinate(geometry, config.h_axis, col, config.h_sign);
            axis_sample(volume, geometry, config.h_axis, coordinate)
        })
        .collect();
    let v_positions: Vec<AxisSample> = (0..config.height)
        .map(|row| {
            let coordinate = screen_axis_coordinate(geometry, config.v_axis, row, config.v_sign);
            axis_sample(volume, geometry, config.v_axis, coordinate)
        })
        .collect();
    let compute_row = |row: usize, out_row: &mut [u8]| {
        let v_pos = v_positions[row];
        for (col, out_pixel) in out_row.iter_mut().enumerate() {
            let h_pos = h_positions[col];
            let mut axes = [normal_pos; 3];
            axes[config.h_axis] = h_pos;
            axes[config.v_axis] = v_pos;
            axes[config.normal_axis] = normal_pos;
            let value = sample_axes(volume, axes[0], axes[1], axes[2], all_loaded);
            *out_pixel = display_byte(window.level(value), monochrome1);
        }
    };
    let pixels = parallel_rows(config.width, config.height, total, &compute_row);
    Ok((
        RenderedImage {
            width: config.width,
            height: config.height,
            pixels,
        },
        native_index,
        fixed,
    ))
}

fn render_mip_with_geometry(
    volume: &Volume,
    window: Window,
    geometry: &Geometry,
    config: &PlaneConfig,
) -> Result<RenderedImage, Error> {
    if geometry.shear_corrected {
        return render_mip_sheared(volume, window, geometry, config);
    }
    let total = checked_pixel_count(config.width, config.height)?;
    let depth = depth_coordinates(volume, geometry, config.normal_axis);
    if depth.is_empty() {
        return Err(render_error("MIP has no depth samples"));
    }
    let expected_samples = volume.rows * volume.cols;
    let monochrome1 = volume.monochrome1;
    let all_loaded = volume
        .data
        .iter()
        .all(|slice| slice.raw.len() == expected_samples);
    let h_positions: Vec<AxisSample> = (0..config.width)
        .map(|col| {
            let coordinate = screen_axis_coordinate(geometry, config.h_axis, col, config.h_sign);
            axis_sample(volume, geometry, config.h_axis, coordinate)
        })
        .collect();
    let v_positions: Vec<AxisSample> = (0..config.height)
        .map(|row| {
            let coordinate = screen_axis_coordinate(geometry, config.v_axis, row, config.v_sign);
            axis_sample(volume, geometry, config.v_axis, coordinate)
        })
        .collect();
    let depth_positions: Vec<AxisSample> = depth
        .iter()
        .map(|&coordinate| axis_sample(volume, geometry, config.normal_axis, coordinate))
        .collect();
    let total_samples = total.saturating_mul(depth_positions.len());
    let compute_row = |row: usize, out_row: &mut [u8]| {
        let v_pos = v_positions[row];
        match config.normal_axis {
            AXIS_I => {
                let h_is_j = config.h_axis == AXIS_J;
                for (col, out_pixel) in out_row.iter_mut().enumerate() {
                    let h_pos = h_positions[col];
                    let (j_pos, k_pos) = if h_is_j {
                        (h_pos, v_pos)
                    } else {
                        (v_pos, h_pos)
                    };
                    let mut maximum = f64::NEG_INFINITY;
                    for &i_pos in &depth_positions {
                        let value = sample_axes(volume, i_pos, j_pos, k_pos, all_loaded);
                        if value > maximum {
                            maximum = value;
                        }
                    }
                    *out_pixel = display_byte(window.level(maximum), monochrome1);
                }
            }
            AXIS_J => {
                let h_is_i = config.h_axis == AXIS_I;
                for (col, out_pixel) in out_row.iter_mut().enumerate() {
                    let h_pos = h_positions[col];
                    let (i_pos, k_pos) = if h_is_i {
                        (h_pos, v_pos)
                    } else {
                        (v_pos, h_pos)
                    };
                    let mut maximum = f64::NEG_INFINITY;
                    for &j_pos in &depth_positions {
                        let value = sample_axes(volume, i_pos, j_pos, k_pos, all_loaded);
                        if value > maximum {
                            maximum = value;
                        }
                    }
                    *out_pixel = display_byte(window.level(maximum), monochrome1);
                }
            }
            _ => {
                let h_is_i = config.h_axis == AXIS_I;
                for (col, out_pixel) in out_row.iter_mut().enumerate() {
                    let h_pos = h_positions[col];
                    let (i_pos, j_pos) = if h_is_i {
                        (h_pos, v_pos)
                    } else {
                        (v_pos, h_pos)
                    };
                    let mut maximum = f64::NEG_INFINITY;
                    for &k_pos in &depth_positions {
                        let value = sample_axes(volume, i_pos, j_pos, k_pos, all_loaded);
                        if value > maximum {
                            maximum = value;
                        }
                    }
                    *out_pixel = display_byte(window.level(maximum), monochrome1);
                }
            }
        }
    };
    let pixels = parallel_rows(config.width, config.height, total_samples, &compute_row);
    Ok(RenderedImage {
        width: config.width,
        height: config.height,
        pixels,
    })
}

/// Render one canonical slice with square output pixels.
pub fn render_slice(
    volume: &Volume,
    plane: Plane,
    index: usize,
    window: Window,
) -> Result<RenderedImage, Error> {
    validate_window(window)?;
    let geometry = prepare_geometry_for_render(volume, plane, false)?;
    let config = plane_config(&geometry, plane)?;
    let (image, _, _) =
        render_slice_with_geometry(volume, plane, index, window, &geometry, &config)?;
    Ok(image)
}

/// Render a maximum-intensity projection along the selected volume plane's
/// normal axis.
pub fn render_mip(volume: &Volume, plane: Plane, window: Window) -> Result<RenderedImage, Error> {
    validate_window(window)?;
    let geometry = prepare_geometry_for_render(volume, plane, true)?;
    let config = plane_config(&geometry, plane)?;
    render_mip_with_geometry(volume, window, &geometry, &config)
}

pub(crate) fn render_slice_capped(
    volume: &Volume,
    plane: Plane,
    index: usize,
    window: Window,
    max_size: usize,
) -> Result<(RenderedImage, RenderMetadata), Error> {
    validate_window(window)?;
    let base_geometry = prepare_geometry_for_render(volume, plane, false)?;
    let base_config = plane_config(&base_geometry, plane)?;
    let (native_image, native_index, fixed_normal) =
        render_slice_with_geometry(volume, plane, index, window, &base_geometry, &base_config)?;
    if base_config.width <= max_size && base_config.height <= max_size {
        return Ok((
            native_image,
            render_metadata(
                volume,
                &base_geometry,
                &base_config,
                Some(native_index),
                Some(fixed_normal),
            ),
        ));
    }
    let (target_geometry, target_config) = capped_geometry(volume, plane, false, max_size)?;
    let scale = target_geometry.s / base_geometry.s;
    let image = downscale_area(
        &native_image,
        target_config.width,
        target_config.height,
        scale,
    );
    Ok((
        image,
        render_metadata(
            volume,
            &target_geometry,
            &target_config,
            Some(native_index),
            Some(fixed_normal),
        ),
    ))
}

fn render_metadata(
    volume: &Volume,
    geometry: &Geometry,
    config: &PlaneConfig,
    native_index: Option<usize>,
    fixed_normal_mm: Option<f64>,
) -> RenderMetadata {
    RenderMetadata {
        mm_per_pixel: geometry.s,
        screen_edges: screen_edges(geometry, config),
        image_mapping: image_mapping(volume, geometry, config, native_index, fixed_normal_mm),
    }
}

pub(crate) fn render_mip_capped(
    volume: &Volume,
    plane: Plane,
    window: Window,
    max_size: usize,
) -> Result<(RenderedImage, RenderMetadata), Error> {
    validate_window(window)?;
    let base_geometry = prepare_geometry_for_render(volume, plane, true)?;
    let base_config = plane_config(&base_geometry, plane)?;
    let native_image = render_mip_with_geometry(volume, window, &base_geometry, &base_config)?;
    if base_config.width <= max_size && base_config.height <= max_size {
        return Ok((
            native_image,
            render_metadata(volume, &base_geometry, &base_config, None, None),
        ));
    }
    let (target_geometry, target_config) = capped_geometry(volume, plane, true, max_size)?;
    let scale = target_geometry.s / base_geometry.s;
    let image = downscale_max(
        &native_image,
        target_config.width,
        target_config.height,
        scale,
    );
    Ok((
        image,
        render_metadata(volume, &target_geometry, &target_config, None, None),
    ))
}

pub(crate) fn render_slice_capped_view(
    volume: &Volume,
    plane: Plane,
    index: usize,
    window: Window,
    max_size: usize,
    crop: Option<CropRect>,
    zoom: f64,
) -> Result<(RenderedImage, RenderMetadata), Error> {
    if crop.is_none() && zoom == 1.0 {
        return render_slice_capped(volume, plane, index, window, max_size);
    }
    validate_window(window)?;
    let (geometry, config) = prepare_view_geometry(volume, plane, false, max_size, crop, zoom)?;
    let (image, native_index, fixed_normal) =
        render_slice_with_geometry(volume, plane, index, window, &geometry, &config)?;
    let metadata = render_metadata(
        volume,
        &geometry,
        &config,
        Some(native_index),
        Some(fixed_normal),
    );
    Ok((image, metadata))
}

pub(crate) fn render_mip_capped_view(
    volume: &Volume,
    plane: Plane,
    window: Window,
    max_size: usize,
    crop: Option<CropRect>,
    zoom: f64,
) -> Result<(RenderedImage, RenderMetadata), Error> {
    if crop.is_none() && zoom == 1.0 {
        return render_mip_capped(volume, plane, window, max_size);
    }
    validate_window(window)?;
    let (geometry, config) = prepare_view_geometry(volume, plane, true, max_size, crop, zoom)?;
    let image = render_mip_with_geometry(volume, window, &geometry, &config)?;
    let metadata = render_metadata(volume, &geometry, &config, None, None);
    Ok((image, metadata))
}

const MAX_AUTO_VIEW_SAMPLES: usize = 1_000_000;

/// Rescaled values of the actual pixels displayed by the requested view
/// (a slice plane or MIP projection), sampled deterministically at up to
/// `MAX_AUTO_VIEW_SAMPLES` output pixels.
pub(crate) fn view_display_values(
    volume: &Volume,
    plane: Plane,
    index: Option<usize>,
    is_mip: bool,
    max_size: usize,
    crop: Option<CropRect>,
    zoom: f64,
) -> Result<Vec<f64>, Error> {
    let (geometry, config) = prepare_view_geometry(volume, plane, is_mip, max_size, crop, zoom)?;
    let total_pixels = config
        .width
        .checked_mul(config.height)
        .ok_or_else(|| render_error("view pixel count overflow"))?;
    let stride = total_pixels.div_ceil(MAX_AUTO_VIEW_SAMPLES).max(1);
    let mut values = Vec::with_capacity(total_pixels.div_ceil(stride));
    let expected_samples = volume
        .rows
        .checked_mul(volume.cols)
        .ok_or_else(|| render_error("volume row*column count overflow"))?;
    let all_loaded = volume
        .data
        .iter()
        .all(|slice| slice.raw.len() == expected_samples);
    if is_mip {
        if geometry.shear_corrected {
            let depth = sheared_depth_coordinates(volume, &geometry, config.normal_axis)?;
            if depth.is_empty() {
                return Err(render_error("MIP has no depth samples"));
            }
            let h_coordinates: Vec<f64> = (0..config.width)
                .map(|col| screen_axis_coordinate(&geometry, config.h_axis, col, config.h_sign))
                .collect();
            let v_coordinates: Vec<f64> = (0..config.height)
                .map(|row| screen_axis_coordinate(&geometry, config.v_axis, row, config.v_sign))
                .collect();
            let mut pixel_index = 0usize;
            for &v_coordinate in &v_coordinates {
                for &h_coordinate in &h_coordinates {
                    if pixel_index.is_multiple_of(stride) {
                        let mut coords = [0.0; 3];
                        coords[config.h_axis] = h_coordinate;
                        coords[config.v_axis] = v_coordinate;
                        let mut maximum: Option<f64> = None;
                        for &depth_coordinate in &depth {
                            coords[config.normal_axis] = depth_coordinate;
                            if let Some(value) =
                                sample_virtual(volume, &geometry, coords, all_loaded)
                                && value.is_finite()
                            {
                                maximum = Some(match maximum {
                                    Some(current) => current.max(value),
                                    None => value,
                                });
                            }
                        }
                        if let Some(value) = maximum {
                            values.push(value);
                        }
                    }
                    pixel_index += 1;
                }
            }
        } else {
            let depth = depth_coordinates(volume, &geometry, config.normal_axis);
            if depth.is_empty() {
                return Err(render_error("MIP has no depth samples"));
            }
            let h_positions: Vec<AxisSample> = (0..config.width)
                .map(|col| {
                    let coordinate =
                        screen_axis_coordinate(&geometry, config.h_axis, col, config.h_sign);
                    axis_sample(volume, &geometry, config.h_axis, coordinate)
                })
                .collect();
            let v_positions: Vec<AxisSample> = (0..config.height)
                .map(|row| {
                    let coordinate =
                        screen_axis_coordinate(&geometry, config.v_axis, row, config.v_sign);
                    axis_sample(volume, &geometry, config.v_axis, coordinate)
                })
                .collect();
            let depth_positions: Vec<AxisSample> = depth
                .iter()
                .map(|&coordinate| axis_sample(volume, &geometry, config.normal_axis, coordinate))
                .collect();
            let empty = AxisSample {
                index0: 0,
                index1: 0,
                fraction: 0.0,
            };
            let mut pixel_index = 0usize;
            for &v_pos in &v_positions {
                for &h_pos in &h_positions {
                    if pixel_index.is_multiple_of(stride) {
                        let mut maximum = f64::NEG_INFINITY;
                        for &d_pos in &depth_positions {
                            let mut axes = [empty; 3];
                            axes[config.h_axis] = h_pos;
                            axes[config.v_axis] = v_pos;
                            axes[config.normal_axis] = d_pos;
                            let value = sample_axes(volume, axes[0], axes[1], axes[2], all_loaded);
                            if value > maximum {
                                maximum = value;
                            }
                        }
                        if maximum.is_finite() {
                            values.push(maximum);
                        }
                    }
                    pixel_index += 1;
                }
            }
        }
    } else {
        let index = index.ok_or_else(|| render_error("slice view requires an index"))?;
        let native_index = canonical_plane_native_index(&geometry, &config, plane, index)?;
        if geometry.shear_corrected {
            let fixed = virtual_normal_coordinate(&geometry, &config, plane, index);
            let h_coordinates: Vec<f64> = (0..config.width)
                .map(|col| screen_axis_coordinate(&geometry, config.h_axis, col, config.h_sign))
                .collect();
            let v_coordinates: Vec<f64> = (0..config.height)
                .map(|row| screen_axis_coordinate(&geometry, config.v_axis, row, config.v_sign))
                .collect();
            let mut pixel_index = 0usize;
            for &v_coordinate in &v_coordinates {
                for &h_coordinate in &h_coordinates {
                    if pixel_index.is_multiple_of(stride) {
                        let mut coords = [0.0; 3];
                        coords[config.h_axis] = h_coordinate;
                        coords[config.v_axis] = v_coordinate;
                        coords[config.normal_axis] = fixed;
                        if let Some(value) = sample_virtual(volume, &geometry, coords, all_loaded)
                            && value.is_finite()
                        {
                            values.push(value);
                        }
                    }
                    pixel_index += 1;
                }
            }
        } else {
            let fixed = axis_center_coordinate(volume, &geometry, config.normal_axis, native_index);
            let normal_pos = axis_sample(volume, &geometry, config.normal_axis, fixed);
            let h_positions: Vec<AxisSample> = (0..config.width)
                .map(|col| {
                    let coordinate =
                        screen_axis_coordinate(&geometry, config.h_axis, col, config.h_sign);
                    axis_sample(volume, &geometry, config.h_axis, coordinate)
                })
                .collect();
            let v_positions: Vec<AxisSample> = (0..config.height)
                .map(|row| {
                    let coordinate =
                        screen_axis_coordinate(&geometry, config.v_axis, row, config.v_sign);
                    axis_sample(volume, &geometry, config.v_axis, coordinate)
                })
                .collect();
            let mut pixel_index = 0usize;
            for &v_pos in &v_positions {
                for &h_pos in &h_positions {
                    if pixel_index.is_multiple_of(stride) {
                        let mut axes = [normal_pos; 3];
                        axes[config.h_axis] = h_pos;
                        axes[config.v_axis] = v_pos;
                        axes[config.normal_axis] = normal_pos;
                        let value = sample_axes(volume, axes[0], axes[1], axes[2], all_loaded);
                        if value.is_finite() {
                            values.push(value);
                        }
                    }
                    pixel_index += 1;
                }
            }
        }
    }
    Ok(values)
}

/// Encode an image as an 8-bit grayscale PNG without ancillary metadata.
pub fn encode_png(image: &RenderedImage) -> Result<Vec<u8>, Error> {
    let expected = image
        .width
        .checked_mul(image.height)
        .ok_or_else(|| render_error("PNG image dimensions overflow"))?;
    if image.width == 0 || image.height == 0 {
        return Err(render_error("cannot encode a PNG with an empty dimension"));
    }
    if image.pixels.len() != expected {
        return Err(render_error(format!(
            "PNG pixel buffer has {} bytes, expected {} for {}x{}",
            image.pixels.len(),
            expected,
            image.width,
            image.height
        )));
    }
    let width =
        u32::try_from(image.width).map_err(|_| render_error("PNG width does not fit in u32"))?;
    let height =
        u32::try_from(image.height).map_err(|_| render_error("PNG height does not fit in u32"))?;
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|err| render_error(format!("PNG header encoding failed: {err}")))?;
        writer
            .write_image_data(&image.pixels)
            .map_err(|err| render_error(format!("PNG image data encoding failed: {err}")))?;
        writer
            .finish()
            .map_err(|err| render_error(format!("PNG finishing failed: {err}")))?;
    }
    Ok(out)
}

/// Write a deterministic 8-bit grayscale PNG to `path`.
pub fn write_png(image: &RenderedImage, path: &Path) -> Result<(), Error> {
    let bytes = encode_png(image)?;
    fs::write(path, bytes).map_err(|err| Error::Io(err).with_path(path))
}
