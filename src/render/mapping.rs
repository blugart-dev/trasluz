use crate::error::Error;
use crate::volume::Volume;

use super::geometry::{
    axis_center_coordinate, canonical_plane_native_index, native_point_patient_mm, plane_config,
    plane_definition, prepare_geometry_for_render_with_min_spacing, screen_axis_coordinate,
    screen_edges, slice_positions_uniform, virtual_normal_coordinate,
};
use super::sampling::axis_sample;
use super::{
    AXIS_I, AXIS_J, AXIS_K, CropRect, Geometry, ImageMapping, Plane, PlaneConfig, RenderMetadata,
    RenderedImage, render_error,
};

pub(super) fn image_mapping(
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

pub(super) fn downscale_spans(
    source_len: usize,
    target_len: usize,
    scale: f64,
) -> Vec<Vec<(usize, f64)>> {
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

pub(super) fn downscale_area(
    source: &RenderedImage,
    target_width: usize,
    target_height: usize,
    scale: f64,
) -> RenderedImage {
    let channels = if source.is_color() { 3usize } else { 1usize };
    let x_spans = downscale_spans(source.width, target_width, scale);
    let y_spans = downscale_spans(source.height, target_height, scale);
    let mut pixels = Vec::with_capacity(target_width * target_height * channels);
    for y_span in &y_spans {
        for x_span in &x_spans {
            for channel in 0..channels {
                let mut sum = 0.0_f64;
                for &(source_y, weight_y) in y_span {
                    let row_offset = source_y * source.width;
                    for &(source_x, weight_x) in x_span {
                        let index = (row_offset + source_x) * channels + channel;
                        sum += source.pixels[index] as f64 * weight_x * weight_y;
                    }
                }
                pixels.push(sum.round().clamp(0.0, 255.0) as u8);
            }
        }
    }
    RenderedImage {
        width: target_width,
        height: target_height,
        pixels,
    }
}

pub(super) fn downscale_max(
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

pub(super) fn capped_geometry(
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

pub(super) fn crop_axis_bounds(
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

pub(super) fn prepare_view_geometry(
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
pub(super) fn render_metadata(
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
