//! CPU reslicing, MIP, window/level, and deterministic 8-bit grayscale PNG
//! encoding.

use std::fmt;
use std::fs;
use std::path::Path;

use crate::error::Error;
use crate::volume::Volume;

const ORIENTATION_EPS: f64 = 1e-4;
const MAX_IMAGE_DIM: usize = 16_384;
const MAX_IMAGE_PIXELS: usize = 33_554_432;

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
    origin: [f64; 3],
    row_dir: [f64; 3],
    col_dir: [f64; 3],
    dx: f64,
    dy: f64,
    s: f64,
    min_x: f64,
    min_y: f64,
    max_z: f64,
    dim_x: usize,
    dim_y: usize,
    dim_z: usize,
    /// True when native columns (row_dir) align with patient X, so native
    /// rows (col_dir) align with patient Y. False for the swapped case.
    x_axis_is_row: bool,
}

struct PlaneGrid {
    width: usize,
    height: usize,
}

fn render_error(message: impl Into<String>) -> Error {
    Error::Render(message.into())
}

fn clean_zero(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn is_axis_aligned_horizontal(v: [f64; 3]) -> bool {
    if !v.iter().all(|c| c.is_finite()) || v[2].abs() > ORIENTATION_EPS {
        return false;
    }
    (v[0].abs() >= 1.0 - ORIENTATION_EPS && v[1].abs() <= ORIENTATION_EPS)
        || (v[1].abs() >= 1.0 - ORIENTATION_EPS && v[0].abs() <= ORIENTATION_EPS)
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

fn prepare_geometry(volume: &Volume) -> Result<Geometry, Error> {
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
        if slice.raw.len() != expected_samples {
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

    let normal = volume.normal;
    let row_dir = volume.row_dir;
    let col_dir = volume.col_dir;
    let normal_ok = normal.iter().all(|v| v.is_finite())
        && normal[0].abs() <= ORIENTATION_EPS
        && normal[1].abs() <= ORIENTATION_EPS
        && normal[2] >= 1.0 - ORIENTATION_EPS;
    if !normal_ok
        || !is_axis_aligned_horizontal(row_dir)
        || !is_axis_aligned_horizontal(col_dir)
        || dot(row_dir, col_dir).abs() > ORIENTATION_EPS
    {
        return Err(render_error(
            "oblique or non-axial orientation is not supported for rendering; \
             v1 renders only axis-aligned axial slice stacks (slice normal +Z, \
             row/column directions aligned with patient X/Y)",
        ));
    }
    let x_axis_is_row = row_dir[0].abs() >= 1.0 - ORIENTATION_EPS;
    if x_axis_is_row {
        if col_dir[1].abs() < 1.0 - ORIENTATION_EPS {
            return Err(render_error(
                "row and column directions must align one-to-one with patient X and Y",
            ));
        }
    } else if row_dir[1].abs() < 1.0 - ORIENTATION_EPS || col_dir[0].abs() < 1.0 - ORIENTATION_EPS {
        return Err(render_error(
            "row and column directions must align one-to-one with patient X and Y",
        ));
    }

    let dx = volume.spacing_mm[2];
    let dy = volume.spacing_mm[1];
    let dz = volume.spacing_mm[0];
    let s = dz.min(dy).min(dx);
    if !s.is_finite() || s <= 0.0 {
        return Err(render_error(
            "smallest volume spacing must be positive and finite",
        ));
    }

    let origin = volume.image_position;
    let i_edges = [-dx * 0.5, volume.cols as f64 * dx - dx * 0.5];
    let j_edges = [-dy * 0.5, volume.rows as f64 * dy - dy * 0.5];
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &i_edge in &i_edges {
        for &j_edge in &j_edges {
            let px = origin[0] + row_dir[0] * i_edge + col_dir[0] * j_edge;
            let py = origin[1] + row_dir[1] * i_edge + col_dir[1] * j_edge;
            min_x = min_x.min(px);
            max_x = max_x.max(px);
            min_y = min_y.min(py);
            max_y = max_y.max(py);
        }
    }
    let z_first = origin[2] + volume.z_positions_mm[0];
    let z_last = origin[2] + volume.z_positions_mm[volume.slices - 1];
    let min_z = z_first - dz * 0.5;
    let max_z = z_last + dz * 0.5;

    let dim_x = output_dim(max_x - min_x, s, "x")?;
    let dim_y = output_dim(max_y - min_y, s, "y")?;
    let _ = min_z;
    let dim_z = output_dim(max_z - min_z, s, "z")?;

    Ok(Geometry {
        origin: [
            clean_zero(origin[0]),
            clean_zero(origin[1]),
            clean_zero(origin[2]),
        ],
        row_dir: [
            clean_zero(row_dir[0]),
            clean_zero(row_dir[1]),
            clean_zero(row_dir[2]),
        ],
        col_dir: [
            clean_zero(col_dir[0]),
            clean_zero(col_dir[1]),
            clean_zero(col_dir[2]),
        ],
        dx,
        dy,
        s,
        min_x,
        min_y,
        max_z,
        dim_x,
        dim_y,
        dim_z,
        x_axis_is_row,
    })
}

fn grid_for(plane: Plane, geometry: &Geometry) -> PlaneGrid {
    match plane {
        Plane::Axial => PlaneGrid {
            width: geometry.dim_x,
            height: geometry.dim_y,
        },
        Plane::Coronal => PlaneGrid {
            width: geometry.dim_x,
            height: geometry.dim_z,
        },
        Plane::Sagittal => PlaneGrid {
            width: geometry.dim_y,
            height: geometry.dim_z,
        },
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

fn sample_patient(volume: &Volume, geometry: &Geometry, point: [f64; 3]) -> f64 {
    let rel_x = point[0] - geometry.origin[0];
    let rel_y = point[1] - geometry.origin[1];
    let rel_z = point[2] - geometry.origin[2];

    let ui_raw =
        (rel_x * geometry.row_dir[0] + rel_y * geometry.row_dir[1] + rel_z * geometry.row_dir[2])
            / geometry.dx;
    let uj_raw =
        (rel_x * geometry.col_dir[0] + rel_y * geometry.col_dir[1] + rel_z * geometry.col_dir[2])
            / geometry.dy;
    let max_i = (volume.cols - 1) as f64;
    let max_j = (volume.rows - 1) as f64;
    let ui = if ui_raw.is_nan() {
        0.0
    } else {
        ui_raw.clamp(0.0, max_i)
    };
    let uj = if uj_raw.is_nan() {
        0.0
    } else {
        uj_raw.clamp(0.0, max_j)
    };
    let i0 = (ui.floor() as usize).min(volume.cols - 1);
    let i1 = (i0 + 1).min(volume.cols - 1);
    let fi = if i0 == i1 { 0.0 } else { ui - i0 as f64 };
    let j0 = (uj.floor() as usize).min(volume.rows - 1);
    let j1 = (j0 + 1).min(volume.rows - 1);
    let fj = if j0 == j1 { 0.0 } else { uj - j0 as f64 };

    let first_z = volume.z_positions_mm[0];
    let last_z = volume.z_positions_mm[volume.slices - 1];
    let z_clamped = if rel_z.is_nan() {
        first_z
    } else {
        rel_z.clamp(first_z, last_z)
    };
    let (k0, k1, fz) = if volume.slices == 1 || z_clamped <= first_z {
        (0, 0, 0.0)
    } else if z_clamped >= last_z {
        let last = volume.slices - 1;
        (last, last, 0.0)
    } else {
        let upper = volume.z_positions_mm.partition_point(|&z| z <= z_clamped);
        let k0 = upper.saturating_sub(1).min(volume.slices - 1);
        let k1 = upper.min(volume.slices - 1);
        if k0 == k1 {
            (k0, k1, 0.0)
        } else {
            let span = volume.z_positions_mm[k1] - volume.z_positions_mm[k0];
            let fraction = if span > 0.0 {
                ((z_clamped - volume.z_positions_mm[k0]) / span).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (k0, k1, fraction)
        }
    };

    let bilinear = |k: usize| -> f64 {
        let v00 = volume.rescaled_at(i0, j0, k);
        let v10 = volume.rescaled_at(i1, j0, k);
        let v01 = volume.rescaled_at(i0, j1, k);
        let v11 = volume.rescaled_at(i1, j1, k);
        let near_row = v00 + (v10 - v00) * fi;
        let far_row = v01 + (v11 - v01) * fi;
        near_row + (far_row - near_row) * fj
    };
    if k0 == k1 {
        bilinear(k0)
    } else {
        let a = bilinear(k0);
        let b = bilinear(k1);
        a + (b - a) * fz
    }
}

fn axial_point(geometry: &Geometry, col: usize, row: usize, z: f64) -> [f64; 3] {
    [
        geometry.min_x + (col as f64 + 0.5) * geometry.s,
        geometry.min_y + (row as f64 + 0.5) * geometry.s,
        z,
    ]
}

fn coronal_point(geometry: &Geometry, col: usize, row: usize, y: f64) -> [f64; 3] {
    [
        geometry.min_x + (col as f64 + 0.5) * geometry.s,
        y,
        geometry.max_z - (row as f64 + 0.5) * geometry.s,
    ]
}

fn sagittal_point(geometry: &Geometry, col: usize, row: usize, x: f64) -> [f64; 3] {
    [
        x,
        geometry.min_y + (col as f64 + 0.5) * geometry.s,
        geometry.max_z - (row as f64 + 0.5) * geometry.s,
    ]
}

fn plane_index_count(volume: &Volume, geometry: &Geometry, plane: Plane) -> usize {
    match plane {
        Plane::Axial => volume.slices,
        Plane::Coronal => {
            if geometry.x_axis_is_row {
                volume.rows
            } else {
                volume.cols
            }
        }
        Plane::Sagittal => {
            if geometry.x_axis_is_row {
                volume.cols
            } else {
                volume.rows
            }
        }
    }
}

fn plane_coordinate(volume: &Volume, geometry: &Geometry, plane: Plane, index: usize) -> f64 {
    match plane {
        Plane::Axial => geometry.origin[2] + volume.z_positions_mm[index],
        Plane::Coronal => {
            if geometry.x_axis_is_row {
                geometry.origin[1] + index as f64 * geometry.dy * geometry.col_dir[1]
            } else {
                geometry.origin[1] + index as f64 * geometry.dx * geometry.row_dir[1]
            }
        }
        Plane::Sagittal => {
            if geometry.x_axis_is_row {
                geometry.origin[0] + index as f64 * geometry.dx * geometry.row_dir[0]
            } else {
                geometry.origin[0] + index as f64 * geometry.dy * geometry.col_dir[0]
            }
        }
    }
}

fn depth_coordinates(volume: &Volume, geometry: &Geometry, plane: Plane) -> Vec<f64> {
    match plane {
        Plane::Axial => volume
            .z_positions_mm
            .iter()
            .map(|&z| geometry.origin[2] + z)
            .collect(),
        Plane::Coronal => {
            if geometry.x_axis_is_row {
                (0..volume.rows)
                    .map(|j| geometry.origin[1] + j as f64 * geometry.dy * geometry.col_dir[1])
                    .collect()
            } else {
                (0..volume.cols)
                    .map(|i| geometry.origin[1] + i as f64 * geometry.dx * geometry.row_dir[1])
                    .collect()
            }
        }
        Plane::Sagittal => {
            if geometry.x_axis_is_row {
                (0..volume.cols)
                    .map(|i| geometry.origin[0] + i as f64 * geometry.dx * geometry.row_dir[0])
                    .collect()
            } else {
                (0..volume.rows)
                    .map(|j| geometry.origin[0] + j as f64 * geometry.dy * geometry.col_dir[0])
                    .collect()
            }
        }
    }
}

/// Render one canonical slice with square output pixels.
pub fn render_slice(
    volume: &Volume,
    plane: Plane,
    index: usize,
    window: Window,
) -> Result<RenderedImage, Error> {
    validate_window(window)?;
    let geometry = prepare_geometry(volume)?;
    let count = plane_index_count(volume, &geometry, plane);
    if index >= count {
        return Err(render_error(format!(
            "{} index {index} is out of range 0..{count}",
            plane.as_str()
        )));
    }
    let grid = grid_for(plane, &geometry);
    let total = checked_pixel_count(grid.width, grid.height)?;
    let fixed = plane_coordinate(volume, &geometry, plane, index);
    let mut pixels = Vec::with_capacity(total);
    for row in 0..grid.height {
        for col in 0..grid.width {
            let point = match plane {
                Plane::Axial => axial_point(&geometry, col, row, fixed),
                Plane::Coronal => coronal_point(&geometry, col, row, fixed),
                Plane::Sagittal => sagittal_point(&geometry, col, row, fixed),
            };
            pixels.push(window.level(sample_patient(volume, &geometry, point)));
        }
    }
    Ok(RenderedImage {
        width: grid.width,
        height: grid.height,
        pixels,
    })
}

/// Render a maximum-intensity projection along the plane normal.
pub fn render_mip(volume: &Volume, plane: Plane, window: Window) -> Result<RenderedImage, Error> {
    validate_window(window)?;
    let geometry = prepare_geometry(volume)?;
    let grid = grid_for(plane, &geometry);
    let total = checked_pixel_count(grid.width, grid.height)?;
    let depth = depth_coordinates(volume, &geometry, plane);
    if depth.is_empty() {
        return Err(render_error("MIP has no depth samples"));
    }
    let mut pixels = Vec::with_capacity(total);
    for row in 0..grid.height {
        for col in 0..grid.width {
            let mut maximum = f64::NEG_INFINITY;
            for &coordinate in &depth {
                let point = match plane {
                    Plane::Axial => axial_point(&geometry, col, row, coordinate),
                    Plane::Coronal => coronal_point(&geometry, col, row, coordinate),
                    Plane::Sagittal => sagittal_point(&geometry, col, row, coordinate),
                };
                let value = sample_patient(volume, &geometry, point);
                if value > maximum {
                    maximum = value;
                }
            }
            pixels.push(window.level(maximum));
        }
    }
    Ok(RenderedImage {
        width: grid.width,
        height: grid.height,
        pixels,
    })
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
