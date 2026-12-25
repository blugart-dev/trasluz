use crate::error::Error;
use crate::volume::{Volume, assign_axes, unit_patient_axis};

use super::{
    AXIS_I, AXIS_J, AXIS_K, BASIS_EPS, EdgeDirection, Geometry, MAX_IMAGE_DIM, MAX_IMAGE_PIXELS,
    Plane, PlaneConfig, ScreenEdges, direction_sign, dot, render_error,
};

pub(super) fn output_dim(span: f64, s: f64, axis: &str) -> Result<usize, Error> {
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
pub(super) fn prepare_base_geometry_with_min_spacing(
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
    let channel_multiplier = if volume.color { 3usize } else { 1usize };
    let expected_samples = volume
        .rows
        .checked_mul(volume.cols)
        .and_then(|pixels| pixels.checked_mul(channel_multiplier))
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

pub(super) fn plane_normal_axis(geometry: &Geometry, plane: Plane) -> usize {
    let (normal_patient, _, _, _, _) = plane_definition(plane);
    geometry.assignment.axis_of_patient[normal_patient]
}

pub(super) fn prepare_geometry_for_render_with_min_spacing(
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

pub(super) fn prepare_geometry_for_render(
    volume: &Volume,
    plane: Plane,
    is_mip: bool,
) -> Result<Geometry, Error> {
    prepare_geometry_for_render_with_min_spacing(volume, plane, is_mip, None)
}

pub(super) fn patient_direction(patient_axis: usize, positive: bool) -> EdgeDirection {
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

pub(super) fn screen_edges(geometry: &Geometry, config: &PlaneConfig) -> ScreenEdges {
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

pub(super) fn native_point_patient_mm(
    volume: &Volume,
    geometry: &Geometry,
    coords: [f64; 3],
) -> [f64; 3] {
    let mut point = [0.0; 3];
    for (component, coordinate) in point.iter_mut().enumerate() {
        *coordinate = volume.image_position[component]
            + geometry.axes[0][component] * coords[0]
            + geometry.axes[1][component] * coords[1]
            + geometry.axes[2][component] * coords[2];
    }
    point
}

pub(super) fn slice_positions_uniform(volume: &Volume) -> bool {
    if volume.slices <= 2 {
        return true;
    }
    let gap = volume.z_positions_mm[1] - volume.z_positions_mm[0];
    volume
        .z_positions_mm
        .windows(2)
        .all(|pair| ((pair[1] - pair[0]) - gap).abs() <= 1e-9 * gap.abs().max(1.0))
}

/// Returns (patient normal axis, patient horizontal axis and desired screen
/// direction sign, patient vertical axis and desired screen-down sign).
pub(super) fn plane_definition(plane: Plane) -> (usize, usize, f64, usize, f64) {
    match plane {
        // Axial: right on screen left (+X), anterior at top (+Y down).
        Plane::Axial => (2, 0, 1.0, 1, 1.0),
        // Coronal: right on screen left (+X), superior at top (-Z down).
        Plane::Coronal => (1, 0, 1.0, 2, -1.0),
        // Sagittal: anterior on screen left (+Y), superior at top (-Z down).
        Plane::Sagittal => (0, 1, 1.0, 2, -1.0),
    }
}

pub(super) fn plane_config(geometry: &Geometry, plane: Plane) -> Result<PlaneConfig, Error> {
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

pub(super) fn canonical_plane_native_index(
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

pub(super) fn virtual_normal_coordinate(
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

pub(super) fn axis_center_coordinate(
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

pub(super) fn screen_axis_coordinate(
    geometry: &Geometry,
    axis: usize,
    pixel_index: usize,
    sign: f64,
) -> f64 {
    let offset = (pixel_index as f64 + 0.5) * geometry.s;
    if sign >= 0.0 {
        geometry.lower[axis] + offset
    } else {
        geometry.upper[axis] - offset
    }
}

pub(super) fn checked_pixel_count(width: usize, height: usize) -> Result<usize, Error> {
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
