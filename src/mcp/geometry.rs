use serde_json::{Value, json};

use crate::render::{RenderMetadata, view_metadata};
use crate::volume::Volume;

use super::MAX_IMAGE_SIZE;
use super::args_probe::RegionShape;
use super::args_render::RenderRefArgs;

pub(super) fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn patient_to_voxel_continuous(volume: &Volume, point: [f64; 3]) -> [f64; 3] {
    let delta = [
        point[0] - volume.image_position[0],
        point[1] - volume.image_position[1],
        point[2] - volume.image_position[2],
    ];
    let dx = volume.spacing_mm[2];
    let dy = volume.spacing_mm[1];
    let z_mm = dot3(delta, volume.normal);
    let z_continuous = if volume.slices <= 1 || z_mm <= volume.z_positions_mm[0] {
        0.0
    } else if z_mm >= volume.z_positions_mm[volume.slices - 1] {
        (volume.slices - 1) as f64
    } else {
        let upper = volume.z_positions_mm.partition_point(|&z| z <= z_mm);
        let index0 = upper.saturating_sub(1).min(volume.slices - 1);
        let index1 = upper.min(volume.slices - 1);
        let span = volume.z_positions_mm[index1] - volume.z_positions_mm[index0];
        if span > 0.0 {
            index0 as f64 + ((z_mm - volume.z_positions_mm[index0]) / span).clamp(0.0, 1.0)
        } else {
            index0 as f64
        }
    };
    if let Some(tilt) = &volume.gantry_tilt {
        let nearest = z_continuous.round().clamp(0.0, (volume.slices - 1) as f64) as usize;
        if let Some(origin) = tilt.slice_origins_mm.get(nearest) {
            let delta_slice = [
                point[0] - origin[0],
                point[1] - origin[1],
                point[2] - origin[2],
            ];
            return [
                dot3(delta_slice, volume.row_dir) / dx,
                dot3(delta_slice, volume.col_dir) / dy,
                nearest as f64,
            ];
        }
    }
    [
        dot3(delta, volume.row_dir) / dx,
        dot3(delta, volume.col_dir) / dy,
        z_continuous,
    ]
}

pub(super) fn voxel_continuous_to_patient_mm(volume: &Volume, voxel: [f64; 3]) -> [f64; 3] {
    let z = voxel[2].clamp(0.0, volume.slices.saturating_sub(1) as f64);
    let lower = z.floor() as usize;
    let upper = (lower + 1).min(volume.slices.saturating_sub(1));
    let fraction = if lower == upper {
        0.0
    } else {
        z - lower as f64
    };
    let z0 = volume.z_positions_mm[lower];
    let z1 = volume.z_positions_mm[upper];
    let z_mm = z0 + (z1 - z0) * fraction;
    let mut point = volume.image_position;
    point = [
        point[0]
            + volume.row_dir[0] * voxel[0] * volume.spacing_mm[2]
            + volume.col_dir[0] * voxel[1] * volume.spacing_mm[1]
            + volume.normal[0] * z_mm,
        point[1]
            + volume.row_dir[1] * voxel[0] * volume.spacing_mm[2]
            + volume.col_dir[1] * voxel[1] * volume.spacing_mm[1]
            + volume.normal[1] * z_mm,
        point[2]
            + volume.row_dir[2] * voxel[0] * volume.spacing_mm[2]
            + volume.col_dir[2] * voxel[1] * volume.spacing_mm[1]
            + volume.normal[2] * z_mm,
    ];
    if let Some(tilt) = &volume.gantry_tilt {
        let drift0 = tilt
            .slice_drift_mm
            .get(lower)
            .copied()
            .unwrap_or([0.0, 0.0]);
        let drift1 = tilt.slice_drift_mm.get(upper).copied().unwrap_or(drift0);
        let drift_x = drift0[0] + (drift1[0] - drift0[0]) * fraction;
        let drift_y = drift0[1] + (drift1[1] - drift0[1]) * fraction;
        point = [
            point[0] + volume.row_dir[0] * drift_x + volume.col_dir[0] * drift_y,
            point[1] + volume.row_dir[1] * drift_x + volume.col_dir[1] * drift_y,
            point[2] + volume.row_dir[2] * drift_x + volume.col_dir[2] * drift_y,
        ];
    }
    point
}

pub(super) fn validate_voxel_continuous_point(
    volume: &Volume,
    voxel: [f64; 3],
    label: &str,
) -> Result<(), String> {
    let bounds = [
        (voxel[0], volume.cols, "x"),
        (voxel[1], volume.rows, "y"),
        (voxel[2], volume.slices, "z"),
    ];
    for (value, count, name) in bounds {
        if !value.is_finite() || value < -1e-6 || value > count.saturating_sub(1) as f64 + 1e-6 {
            return Err(format!(
                "line profile {label} {name}={value:.3} is outside the volume range 0..{}",
                count.saturating_sub(1)
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_patient_slice_extent(
    volume: &Volume,
    patient: [f64; 3],
) -> Result<(), String> {
    let delta = [
        patient[0] - volume.image_position[0],
        patient[1] - volume.image_position[1],
        patient[2] - volume.image_position[2],
    ];
    let z_mm = dot3(delta, volume.normal);
    let first = volume.z_positions_mm[0];
    let last = volume.z_positions_mm[volume.slices - 1];
    if !z_mm.is_finite() || z_mm < first - 1e-6 || z_mm > last + 1e-6 {
        return Err(format!(
            "line profile point patient_mm {patient:?} is outside the volume along the slice axis (slice centers span {first:.3}..{last:.3} mm)"
        ));
    }
    Ok(())
}

pub(super) fn sample_rescaled_continuous(volume: &Volume, voxel: [f64; 3]) -> Result<f64, String> {
    let x = voxel[0];
    let y = voxel[1];
    let z = voxel[2];
    if !x.is_finite()
        || !y.is_finite()
        || !z.is_finite()
        || x < -1e-6
        || y < -1e-6
        || z < -1e-6
        || x > volume.cols.saturating_sub(1) as f64 + 1e-6
        || y > volume.rows.saturating_sub(1) as f64 + 1e-6
        || z > volume.slices.saturating_sub(1) as f64 + 1e-6
    {
        return Err(format!(
            "line sample voxel ({x:.3},{y:.3},{z:.3}) is outside the volume"
        ));
    }
    let x = x.clamp(0.0, volume.cols.saturating_sub(1) as f64);
    let y = y.clamp(0.0, volume.rows.saturating_sub(1) as f64);
    let z = z.clamp(0.0, volume.slices.saturating_sub(1) as f64);
    let slice_value = |slice_index: usize| -> Result<f64, String> {
        let slice = volume
            .data
            .get(slice_index)
            .ok_or_else(|| "selected slice data is not loaded".to_string())?;
        let sample_at = |xi: usize, yi: usize| -> Result<f64, String> {
            let raw = slice.raw_value(yi * volume.cols + xi).ok_or_else(|| {
                "slice pixel data is shorter than declared dimensions".to_string()
            })?;
            let value = f64::from(raw) * slice.slope + slice.intercept;
            value
                .is_finite()
                .then_some(if value == 0.0 { 0.0 } else { value })
                .ok_or_else(|| "rescaled voxel value is not finite".to_string())
        };
        let x0 = x.floor() as usize;
        let x1 = (x0 + 1).min(volume.cols - 1);
        let y0 = y.floor() as usize;
        let y1 = (y0 + 1).min(volume.rows - 1);
        let fx = x - x0 as f64;
        let fy = y - y0 as f64;
        let v00 = sample_at(x0, y0)?;
        let v10 = sample_at(x1, y0)?;
        let v01 = sample_at(x0, y1)?;
        let v11 = sample_at(x1, y1)?;
        let near = v00 + (v10 - v00) * fx;
        let far = v01 + (v11 - v01) * fx;
        let value = near + (far - near) * fy;
        Ok(if value == 0.0 { 0.0 } else { value })
    };
    let z0 = z.floor() as usize;
    let z1 = (z0 + 1).min(volume.slices - 1);
    let fz = if z0 == z1 { 0.0 } else { z - z0 as f64 };
    let a = slice_value(z0)?;
    if z0 == z1 || fz == 0.0 {
        return Ok(a);
    }
    let b = slice_value(z1)?;
    let value = a + (b - a) * fz;
    Ok(if value == 0.0 { 0.0 } else { value })
}

pub(super) fn image_pixel_to_voxel_continuous(
    volume: &Volume,
    metadata: &RenderMetadata,
    column: f64,
    row: f64,
) -> [f64; 3] {
    let mapping = &metadata.image_mapping;
    if mapping.voxel_affine_exact {
        let mut voxel = [0.0; 3];
        for (axis, coordinate) in voxel.iter_mut().enumerate() {
            *coordinate = mapping.origin_voxel[axis]
                + column * mapping.column_step_voxel[axis]
                + row * mapping.row_step_voxel[axis];
        }
        return voxel;
    }
    let mut patient = [0.0; 3];
    for (axis, coordinate) in patient.iter_mut().enumerate() {
        *coordinate = mapping.origin_patient_mm[axis]
            + column * mapping.column_step_patient_mm[axis]
            + row * mapping.row_step_patient_mm[axis];
    }
    patient_to_voxel_continuous(volume, patient)
}

pub(super) fn resolve_render_metadata(
    volume: &Volume,
    render: &RenderRefArgs,
    default_max_size: usize,
) -> Result<RenderMetadata, String> {
    let mut candidates = Vec::new();
    if let Some(max_size) = render.max_size {
        candidates.push(max_size);
    }
    candidates.push(default_max_size);
    candidates.push(render.width.max(render.height));
    candidates.push(MAX_IMAGE_SIZE);
    let mut last_error: Option<String> = None;
    for max_size in candidates {
        match view_metadata(
            volume,
            render.plane,
            Some(render.index),
            false,
            max_size,
            render.crop,
            render.zoom,
        ) {
            Ok(metadata) => {
                if metadata.image_mapping.width == render.width
                    && metadata.image_mapping.height == render.height
                {
                    return Ok(metadata);
                }
            }
            Err(err) => last_error = Some(err.to_string()),
        }
    }
    if let Some(error) = last_error {
        return Err(error);
    }
    Err(format!(
        "render reference {}x{} for {} slice {} does not match any rendered view at the requested max_size",
        render.width,
        render.height,
        render.plane.as_str(),
        render.index
    ))
}

pub(super) fn nearest_voxel_index(value: f64, count: usize, name: &str) -> Result<usize, String> {
    if !value.is_finite() {
        return Err(format!("image coordinate maps to a non-finite {name}"));
    }
    let rounded = value.round();
    if rounded < 0.0 || rounded >= count as f64 {
        return Err(format!(
            "image coordinate maps outside the volume on axis {name} ({value:.3} outside 0..{})",
            count.saturating_sub(1)
        ));
    }
    Ok(rounded as usize)
}

pub(super) fn map_region_from_image(
    volume: &Volume,
    render: &RenderRefArgs,
    metadata: &RenderMetadata,
    shape: &RegionShape,
) -> Result<(usize, RegionShape, Value), String> {
    let mapping = &metadata.image_mapping;
    let width = mapping.width;
    let height = mapping.height;
    if mapping.normal_axis != 2 || mapping.shear_corrected {
        return Err(
            "image-coordinate region_statistics requires a render whose plane normal is the native slice axis (for example an axial render of an axial stack)"
                .to_string(),
        );
    }
    let slice = mapping.fixed_normal_voxel_index.ok_or_else(|| {
        "image-coordinate region_statistics requires a render slice (not a MIP)".to_string()
    })?;
    if slice >= volume.slices {
        return Err(format!(
            "render slice {slice} is outside the volume slice range 0..{}",
            volume.slices.saturating_sub(1)
        ));
    }
    match shape {
        RegionShape::Rectangle {
            x,
            y,
            width: rect_width,
            height: rect_height,
        } => {
            let x_end = x
                .checked_add(*rect_width)
                .ok_or_else(|| "rectangle x extent overflow".to_string())?;
            let y_end = y
                .checked_add(*rect_height)
                .ok_or_else(|| "rectangle y extent overflow".to_string())?;
            if x_end > width || y_end > height {
                return Err(format!(
                    "region rectangle ({x},{y}) {rect_width}x{rect_height} exceeds rendered image bounds {width}x{height}"
                ));
            }
            let image_x0 = *x as f64 - 0.5;
            let image_x1 = x_end as f64 - 0.5;
            let image_y0 = *y as f64 - 0.5;
            let image_y1 = y_end as f64 - 0.5;
            let mut min_x = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for (column, row) in [
                (image_x0, image_y0),
                (image_x1, image_y0),
                (image_x0, image_y1),
                (image_x1, image_y1),
            ] {
                let voxel = image_pixel_to_voxel_continuous(volume, metadata, column, row);
                min_x = min_x.min(voxel[0]);
                max_x = max_x.max(voxel[0]);
                min_y = min_y.min(voxel[1]);
                max_y = max_y.max(voxel[1]);
            }
            let x0 = (min_x - 1e-9).ceil();
            let x1 = (max_x + 1e-9).floor() + 1.0;
            let y0 = (min_y - 1e-9).ceil();
            let y1 = (max_y + 1e-9).floor() + 1.0;
            if x1 <= 0.0 || y1 <= 0.0 || x0 >= volume.cols as f64 || y0 >= volume.rows as f64 {
                return Err("region rectangle maps outside the native slice bounds".to_string());
            }
            let nx0 = x0.clamp(0.0, volume.cols as f64) as usize;
            let nx1 = x1.clamp(0.0, volume.cols as f64) as usize;
            let ny0 = y0.clamp(0.0, volume.rows as f64) as usize;
            let ny1 = y1.clamp(0.0, volume.rows as f64) as usize;
            if nx1 <= nx0 || ny1 <= ny0 {
                return Err("region rectangle selects no native pixels".to_string());
            }
            let native = RegionShape::Rectangle {
                x: nx0,
                y: ny0,
                width: nx1 - nx0,
                height: ny1 - ny0,
            };
            let voxel = json!({
                "shape": "rectangle",
                "slice": slice,
                "z": slice,
                "x": nx0,
                "y": ny0,
                "width": nx1 - nx0,
                "height": ny1 - ny0
            });
            Ok((slice, native, voxel))
        }
        RegionShape::CirclePixels {
            center_x,
            center_y,
            radius,
        } => {
            let (native, voxel) = map_image_circle(
                volume,
                metadata,
                render,
                *center_x,
                *center_y,
                *radius * metadata.mm_per_pixel,
                *radius,
                width,
                height,
                slice,
            )?;
            Ok((slice, native, voxel))
        }
        RegionShape::CircleMm {
            center_x,
            center_y,
            radius_mm,
        } => {
            let radius_px = radius_mm / metadata.mm_per_pixel;
            let (native, voxel) = map_image_circle(
                volume, metadata, render, *center_x, *center_y, *radius_mm, radius_px, width,
                height, slice,
            )?;
            Ok((slice, native, voxel))
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn map_image_circle(
    volume: &Volume,
    metadata: &RenderMetadata,
    _render: &RenderRefArgs,
    center_x: f64,
    center_y: f64,
    radius_mm: f64,
    radius_px: f64,
    width: usize,
    height: usize,
    slice: usize,
) -> Result<(RegionShape, Value), String> {
    let min_x = center_x - radius_px;
    let max_x = center_x + radius_px;
    let min_y = center_y - radius_px;
    let max_y = center_y + radius_px;
    if min_x < -0.5 - 1e-9
        || max_x > width as f64 - 0.5 + 1e-9
        || min_y < -0.5 - 1e-9
        || max_y > height as f64 - 0.5 + 1e-9
    {
        return Err(format!(
            "region circle on rendered image extends outside image bounds {width}x{height}; refusing to clip silently"
        ));
    }
    let center = image_pixel_to_voxel_continuous(volume, metadata, center_x, center_y);
    let native = RegionShape::CircleMm {
        center_x: center[0],
        center_y: center[1],
        radius_mm,
    };
    let voxel = json!({
        "shape": "circle",
        "slice": slice,
        "z": slice,
        "center_x": center[0],
        "center_y": center[1],
        "radius_mm": radius_mm
    });
    Ok((native, voxel))
}

pub(super) fn region_shape_voxel_json(slice: usize, shape: &RegionShape) -> Value {
    match shape {
        RegionShape::Rectangle {
            x,
            y,
            width,
            height,
        } => json!({
            "shape": "rectangle",
            "slice": slice,
            "z": slice,
            "x": x,
            "y": y,
            "width": width,
            "height": height
        }),
        RegionShape::CirclePixels {
            center_x,
            center_y,
            radius,
        } => json!({
            "shape": "circle",
            "slice": slice,
            "z": slice,
            "center_x": center_x,
            "center_y": center_y,
            "radius": radius
        }),
        RegionShape::CircleMm {
            center_x,
            center_y,
            radius_mm,
        } => json!({
            "shape": "circle",
            "slice": slice,
            "z": slice,
            "center_x": center_x,
            "center_y": center_y,
            "radius_mm": radius_mm
        }),
    }
}

pub(super) fn region_statistics_value(
    volume: &Volume,
    slice: usize,
    shape: &RegionShape,
) -> Result<Value, String> {
    let slice_data = volume.data.get(slice).ok_or_else(|| {
        format!(
            "slice {slice} is out of range 0..{} (native slice order)",
            volume.slices.saturating_sub(1)
        )
    })?;
    let expected_samples = volume
        .rows
        .checked_mul(volume.cols)
        .ok_or_else(|| "volume dimensions overflow".to_string())?;
    if slice_data.raw.len() != expected_samples {
        return Err("selected slice pixel data is not loaded".to_string());
    }
    let dx = volume.spacing_mm[2];
    let dy = volume.spacing_mm[1];
    match shape {
        RegionShape::CirclePixels {
            center_x,
            center_y,
            radius,
        } => {
            let min_x = center_x - radius;
            let max_x = center_x + radius;
            let min_y = center_y - radius;
            let max_y = center_y + radius;
            if min_x < -0.5 - 1e-9
                || max_x > volume.cols as f64 - 0.5 + 1e-9
                || min_y < -0.5 - 1e-9
                || max_y > volume.rows as f64 - 0.5 + 1e-9
            {
                return Err(format!(
                    "region circle at ({center_x},{center_y}) radius {radius} extends outside native slice bounds {}x{}; refusing to clip silently",
                    volume.cols, volume.rows
                ));
            }
        }
        RegionShape::CircleMm {
            center_x,
            center_y,
            radius_mm,
        } => {
            let rx = radius_mm / dx;
            let ry = radius_mm / dy;
            let min_x = center_x - rx;
            let max_x = center_x + rx;
            let min_y = center_y - ry;
            let max_y = center_y + ry;
            if min_x < -0.5 - 1e-9
                || max_x > volume.cols as f64 - 0.5 + 1e-9
                || min_y < -0.5 - 1e-9
                || max_y > volume.rows as f64 - 0.5 + 1e-9
            {
                return Err(format!(
                    "region circle at ({center_x},{center_y}) radius {radius_mm} mm extends outside native slice bounds {}x{}; refusing to clip silently",
                    volume.cols, volume.rows
                ));
            }
        }
        RegionShape::Rectangle { .. } => {}
    }
    if let RegionShape::Rectangle {
        x,
        y,
        width,
        height,
    } = shape
    {
        let x_end = x
            .checked_add(*width)
            .ok_or_else(|| "rectangle x extent overflow".to_string())?;
        let y_end = y
            .checked_add(*height)
            .ok_or_else(|| "rectangle y extent overflow".to_string())?;
        if x_end > volume.cols || y_end > volume.rows {
            return Err(format!(
                "region rectangle ({x},{y}) {width}x{height} exceeds native slice bounds {}x{} (cols x rows)",
                volume.cols, volume.rows
            ));
        }
    }
    let mut count = 0usize;
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut mean = 0.0_f64;
    let mut m2 = 0.0_f64;
    for y in 0..volume.rows {
        for x in 0..volume.cols {
            let inside = match shape {
                RegionShape::Rectangle {
                    x: rx,
                    y: ry,
                    width,
                    height,
                } => x >= *rx && x < *rx + *width && y >= *ry && y < *ry + *height,
                RegionShape::CirclePixels {
                    center_x,
                    center_y,
                    radius,
                } => {
                    let px = x as f64 - *center_x;
                    let py = y as f64 - *center_y;
                    px * px + py * py <= radius * radius
                }
                RegionShape::CircleMm {
                    center_x,
                    center_y,
                    radius_mm,
                } => {
                    let px = (x as f64 - *center_x) * dx;
                    let py = (y as f64 - *center_y) * dy;
                    px * px + py * py <= radius_mm * radius_mm
                }
            };
            if !inside {
                continue;
            }
            let raw = f64::from(slice_data.raw_value_at(y * volume.cols + x));
            let value = raw * slice_data.slope + slice_data.intercept;
            if !value.is_finite() {
                return Err(
                    "rescaled voxel value is not finite; check RescaleSlope/RescaleIntercept"
                        .to_string(),
                );
            }
            let value = if value == 0.0 { 0.0 } else { value };
            count += 1;
            if value < min {
                min = value;
            }
            if value > max {
                max = value;
            }
            let delta = value - mean;
            mean += delta / count as f64;
            let delta2 = value - mean;
            m2 += delta * delta2;
        }
    }
    if count == 0 {
        return Err("region contains no pixels on the native slice".to_string());
    }
    let variance = (m2 / count as f64).max(0.0);
    let standard_deviation = variance.sqrt();
    // Area is the physical area of the pixels actually measured, so a circle
    // clipped by the slice edge (or sampled on a discrete grid) reports the
    // area of its sampled pixels rather than the unclipped analytic circle.
    let area_mm2 = count as f64 * dx * dy;
    let shape_name = match shape {
        RegionShape::Rectangle { .. } => "rectangle",
        RegionShape::CirclePixels { .. } | RegionShape::CircleMm { .. } => "circle",
    };
    let payload = json!({
        "slice": slice,
        "shape": shape_name,
        "count": count,
        "min": min,
        "max": max,
        "mean": mean,
        "standard_deviation": standard_deviation,
        "std_dev": standard_deviation,
        "area_mm2": area_mm2,
        "pixel_spacing_mm": {"x": dx, "y": dy}
    });
    Ok(payload)
}
