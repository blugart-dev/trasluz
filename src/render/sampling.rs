use std::thread;

use crate::error::Error;
use crate::volume::Volume;

use super::geometry::{
    axis_center_coordinate, canonical_plane_native_index, checked_pixel_count,
    screen_axis_coordinate, virtual_normal_coordinate,
};
use super::{
    AXIS_I, AXIS_J, AXIS_K, AxisSample, Geometry, MAX_IMAGE_DIM, PARALLEL_WORK_THRESHOLD, Plane,
    PlaneConfig, RenderedImage, Window, render_error,
};

#[inline]
pub(super) fn display_byte(level: u8, monochrome1: bool) -> u8 {
    if monochrome1 { 255 - level } else { level }
}
pub(super) fn axis_sample(
    volume: &Volume,
    geometry: &Geometry,
    axis: usize,
    coordinate: f64,
) -> AxisSample {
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
pub(super) fn rescaled_at_direct(
    volume: &Volume,
    i: usize,
    j: usize,
    k: usize,
    all_loaded: bool,
) -> f64 {
    if !all_loaded {
        return volume.rescaled_at(i, j, k);
    }
    let slice = &volume.data[k];
    let value = f64::from(slice.raw_value_at(j * volume.cols + i)) * slice.slope + slice.intercept;
    if value == 0.0 { 0.0 } else { value }
}

#[inline(always)]
pub(super) fn sample_axes(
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

pub(super) fn available_threads(work_items: usize, total_samples: usize) -> usize {
    if total_samples < PARALLEL_WORK_THRESHOLD || work_items <= 1 {
        return 1;
    }
    let available = thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(1);
    available.min(work_items).max(1)
}

pub(super) fn parallel_rows<F>(
    width: usize,
    height: usize,
    total_samples: usize,
    compute_row: &F,
) -> Vec<u8>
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

pub(super) fn depth_coordinates(volume: &Volume, geometry: &Geometry, axis: usize) -> Vec<f64> {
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

pub(super) fn raw_index_in_footprint(raw: f64, count: usize) -> bool {
    raw.is_finite() && raw >= -0.5 - 1e-9 && raw <= count as f64 - 0.5 + 1e-9
}

pub(super) fn bilinear_raw(
    volume: &Volume,
    i_raw: f64,
    j_raw: f64,
    k: usize,
    all_loaded: bool,
) -> f64 {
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
pub(super) fn sample_virtual(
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

pub(super) fn sheared_depth_coordinates(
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

pub(super) fn render_slice_sheared(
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

pub(super) fn render_mip_sheared(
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

pub(super) fn render_slice_with_geometry(
    volume: &Volume,
    plane: Plane,
    index: usize,
    window: Window,
    geometry: &Geometry,
    config: &PlaneConfig,
) -> Result<(RenderedImage, usize, f64), Error> {
    if volume.color {
        return super::color::render_color_slice_with_geometry(
            volume, plane, index, geometry, config,
        );
    }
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

pub(super) fn render_mip_with_geometry(
    volume: &Volume,
    window: Window,
    geometry: &Geometry,
    config: &PlaneConfig,
) -> Result<RenderedImage, Error> {
    if volume.color {
        return Err(render_error(
            "MIP is not supported for color/colour images; MIP is a grayscale-only operation",
        ));
    }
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
