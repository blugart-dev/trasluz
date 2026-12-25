use crate::error::Error;
use crate::volume::Volume;

use super::geometry::{
    axis_center_coordinate, canonical_plane_native_index, checked_pixel_count,
    screen_axis_coordinate,
};
use super::sampling::{axis_sample, parallel_rows};
use super::{AxisSample, Geometry, Plane, PlaneConfig, RenderedImage, render_error};

fn channel_at(volume: &Volume, i: usize, j: usize, k: usize, channel: usize) -> f64 {
    let Some(slice) = volume.data.get(k) else {
        return 0.0;
    };
    let Some(index) = j
        .checked_mul(volume.cols)
        .and_then(|base| base.checked_add(i))
        .and_then(|pixel| pixel.checked_mul(3))
        .and_then(|base| base.checked_add(channel))
    else {
        return 0.0;
    };
    slice.raw.get(index).copied().map_or(0.0, f64::from)
}

fn sample_axes_color(
    volume: &Volume,
    i_pos: AxisSample,
    j_pos: AxisSample,
    k_pos: AxisSample,
) -> [f64; 3] {
    let fi = i_pos.fraction;
    let fj = j_pos.fraction;
    let fz = k_pos.fraction;
    let sample_channel = |channel: usize| -> f64 {
        let bilinear = |k: usize| -> f64 {
            let v00 = channel_at(volume, i_pos.index0, j_pos.index0, k, channel);
            if fi == 0.0 && fj == 0.0 {
                return v00;
            }
            if fj == 0.0 {
                let v10 = channel_at(volume, i_pos.index1, j_pos.index0, k, channel);
                return v00 + (v10 - v00) * fi;
            }
            if fi == 0.0 {
                let v01 = channel_at(volume, i_pos.index0, j_pos.index1, k, channel);
                return v00 + (v01 - v00) * fj;
            }
            let v10 = channel_at(volume, i_pos.index1, j_pos.index0, k, channel);
            let v01 = channel_at(volume, i_pos.index0, j_pos.index1, k, channel);
            let v11 = channel_at(volume, i_pos.index1, j_pos.index1, k, channel);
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
    };
    [sample_channel(0), sample_channel(1), sample_channel(2)]
}

pub(super) fn render_color_slice_with_geometry(
    volume: &Volume,
    plane: Plane,
    index: usize,
    geometry: &Geometry,
    config: &PlaneConfig,
) -> Result<(RenderedImage, usize, f64), Error> {
    if !volume.has_geometry && plane != Plane::Axial {
        return Err(render_error(
            "color/colour series has no DICOM geometry; it is viewable slice by slice only (use the axial plane)",
        ));
    }
    if geometry.shear_corrected {
        return Err(render_error(
            "gantry-tilted shear-corrected reslicing is not supported for color/colour images",
        ));
    }
    let native_index = canonical_plane_native_index(geometry, config, plane, index)?;
    let total_pixels = checked_pixel_count(config.width, config.height)?;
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
    let row_bytes = config
        .width
        .checked_mul(3)
        .ok_or_else(|| render_error("color output row size overflow"))?;
    let compute_row = |row: usize, out_row: &mut [u8]| {
        let v_pos = v_positions[row];
        for (col, out_pixel) in out_row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let h_pos = h_positions[col];
            let mut axes = [normal_pos; 3];
            axes[config.h_axis] = h_pos;
            axes[config.v_axis] = v_pos;
            axes[config.normal_axis] = normal_pos;
            let rgb = sample_axes_color(volume, axes[0], axes[1], axes[2]);
            for channel in 0..3 {
                out_pixel[channel] = rgb[channel].round().clamp(0.0, 255.0) as u8;
            }
        }
    };
    let pixels = parallel_rows(row_bytes, config.height, total_pixels * 3, &compute_row);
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
