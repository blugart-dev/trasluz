use crate::error::Error;
use crate::volume::Volume;

use super::geometry::{
    axis_center_coordinate, canonical_plane_native_index, plane_config,
    prepare_geometry_for_render, screen_axis_coordinate, virtual_normal_coordinate,
};
use super::mapping::{
    capped_geometry, downscale_area, downscale_max, prepare_view_geometry, render_metadata,
};
use super::sampling::{
    axis_sample, depth_coordinates, render_mip_with_geometry, render_slice_with_geometry,
    sample_axes, sample_virtual, sheared_depth_coordinates,
};
use super::{
    AxisSample, CropRect, Plane, RenderMetadata, RenderedImage, Window, render_error,
    validate_window,
};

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
    if volume.color {
        return Err(crate::error::Error::Render(
            "MIP is not supported for color/colour images; MIP is a grayscale-only operation"
                .to_string(),
        ));
    }
    validate_window(window)?;
    let geometry = prepare_geometry_for_render(volume, plane, true)?;
    let config = plane_config(&geometry, plane)?;
    render_mip_with_geometry(volume, window, &geometry, &config)
}

fn render_slice_capped(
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

fn render_mip_capped(
    volume: &Volume,
    plane: Plane,
    window: Window,
    max_size: usize,
) -> Result<(RenderedImage, RenderMetadata), Error> {
    if volume.color {
        return Err(crate::error::Error::Render(
            "MIP is not supported for color/colour images; MIP is a grayscale-only operation"
                .to_string(),
        ));
    }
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
    if volume.color {
        return Err(crate::error::Error::Render(
            "MIP is not supported for color/colour images; MIP is a grayscale-only operation"
                .to_string(),
        ));
    }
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
    if volume.color {
        return Err(render_error(
            "automatic window/level is not applicable to color/colour images",
        ));
    }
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
