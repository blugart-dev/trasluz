use super::dwt::{inverse_5_3, inverse_9_7};
use super::geometry::{ComponentGeometry, Orientation, tile_components};
use super::markers::Codestream;
use super::packet::{CodeblockRef, parse_tile_packets};
use super::tier1::decode_codeblock;
use super::{Jpeg2000Info, j2k_error, j2k_unsupported};
use crate::error::Error;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

fn band_capacity(component: &ComponentGeometry) -> Result<usize, Error> {
    let mut total = 0usize;
    for resolution in &component.resolutions {
        for band in &resolution.bands {
            let count = band
                .width()
                .checked_mul(band.height())
                .ok_or_else(|| j2k_error("subband sample count overflow"))?;
            total = total
                .checked_add(count)
                .ok_or_else(|| j2k_error("tile subband sample total overflow"))?;
        }
    }
    Ok(total)
}

fn decode_reversible_component(
    component: &ComponentGeometry,
    refs: &[CodeblockRef],
    component_index: usize,
) -> Result<Vec<i32>, Error> {
    let _ = band_capacity(component)?;
    let mut bands_data: Vec<Vec<Vec<i32>>> = component
        .resolutions
        .iter()
        .map(|resolution| {
            resolution
                .bands
                .iter()
                .map(|band| {
                    band.width()
                        .checked_mul(band.height())
                        .map(|count| vec![0i32; count])
                        .ok_or_else(|| j2k_error("subband sample count overflow"))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let decoded_blocks = decode_component_codeblocks(component, refs, component_index)?;
    for decoded_block in decoded_blocks {
        let cb_ref = decoded_block.cb_ref;
        let resolution_geom = component
            .resolutions
            .get(cb_ref.resolution)
            .ok_or_else(|| j2k_error("code-block resolution out of range"))?;
        let band_geom = resolution_geom
            .bands
            .get(cb_ref.band)
            .ok_or_else(|| j2k_error("code-block subband out of range"))?;
        let decoded = decoded_block.values;
        let offset_x = cb_ref
            .codeblock
            .x0
            .checked_sub(band_geom.x0)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| j2k_error("code-block lies outside its subband"))?;
        let offset_y = cb_ref
            .codeblock
            .y0
            .checked_sub(band_geom.y0)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| j2k_error("code-block lies outside its subband"))?;
        let width = cb_ref.codeblock.width();
        let height = cb_ref.codeblock.height();
        if decoded.len() != width.saturating_mul(height) {
            return Err(j2k_error(
                "decoded code-block sample count does not match its dimensions",
            ));
        }
        let band_width = band_geom.width();
        let band_height = band_geom.height();
        let band_data = bands_data
            .get_mut(cb_ref.resolution)
            .and_then(|bands| bands.get_mut(cb_ref.band))
            .ok_or_else(|| j2k_error("subband data table out of range"))?;
        for y in 0..height {
            for x in 0..width {
                let dx = offset_x + x;
                let dy = offset_y + y;
                if dx >= band_width || dy >= band_height {
                    return Err(j2k_error("code-block sample exceeds subband bounds"));
                }
                band_data[dy * band_width + dx] = decoded[y * width + x];
            }
        }
    }
    let plane = inverse_5_3(component, bands_data)?;
    if plane.width != (component.x1 - component.x0) as usize
        || plane.height != (component.y1 - component.y0) as usize
    {
        return Err(j2k_error(
            "inverse DWT dimensions do not match tile component",
        ));
    }
    Ok(plane.data)
}

fn decode_irreversible_component(
    component: &ComponentGeometry,
    refs: &[CodeblockRef],
    component_index: usize,
    precision: u8,
) -> Result<Vec<f32>, Error> {
    let _ = band_capacity(component)?;
    let mut bands_data: Vec<Vec<Vec<f32>>> = component
        .resolutions
        .iter()
        .map(|resolution| {
            resolution
                .bands
                .iter()
                .map(|band| {
                    band.width()
                        .checked_mul(band.height())
                        .map(|count| vec![0.0f32; count])
                        .ok_or_else(|| j2k_error("subband sample count overflow"))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let decoded_blocks = decode_component_codeblocks(component, refs, component_index)?;
    for decoded_block in decoded_blocks {
        let cb_ref = decoded_block.cb_ref;
        let resolution_geom = component
            .resolutions
            .get(cb_ref.resolution)
            .ok_or_else(|| j2k_error("code-block resolution out of range"))?;
        let band_geom = resolution_geom
            .bands
            .get(cb_ref.band)
            .ok_or_else(|| j2k_error("code-block subband out of range"))?;
        let decoded = decoded_block.values;
        let step = dequant_step(band_geom, precision);
        let offset_x = cb_ref
            .codeblock
            .x0
            .checked_sub(band_geom.x0)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| j2k_error("code-block lies outside its subband"))?;
        let offset_y = cb_ref
            .codeblock
            .y0
            .checked_sub(band_geom.y0)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| j2k_error("code-block lies outside its subband"))?;
        let width = cb_ref.codeblock.width();
        let height = cb_ref.codeblock.height();
        if decoded.len() != width.saturating_mul(height) {
            return Err(j2k_error(
                "decoded code-block sample count does not match its dimensions",
            ));
        }
        let band_width = band_geom.width();
        let band_height = band_geom.height();
        let band_data = bands_data
            .get_mut(cb_ref.resolution)
            .and_then(|bands| bands.get_mut(cb_ref.band))
            .ok_or_else(|| j2k_error("subband data table out of range"))?;
        for y in 0..height {
            for x in 0..width {
                let dx = offset_x + x;
                let dy = offset_y + y;
                if dx >= band_width || dy >= band_height {
                    return Err(j2k_error("code-block sample exceeds subband bounds"));
                }
                band_data[dy * band_width + dx] = decoded[y * width + x] as f32 * step;
            }
        }
    }
    let plane = inverse_9_7(component, bands_data)?;
    if plane.width != (component.x1 - component.x0) as usize
        || plane.height != (component.y1 - component.y0) as usize
    {
        return Err(j2k_error(
            "inverse DWT dimensions do not match tile component",
        ));
    }
    Ok(plane.data)
}

struct DecodedCodeblock<'a> {
    cb_ref: &'a CodeblockRef,
    values: Vec<i32>,
}

fn decode_component_codeblocks<'a>(
    component: &ComponentGeometry,
    refs: &'a [CodeblockRef],
    component_index: usize,
) -> Result<Vec<DecodedCodeblock<'a>>, Error> {
    let jobs: Vec<&'a CodeblockRef> = refs
        .iter()
        .filter(|cb_ref| cb_ref.component == component_index)
        .collect();
    if jobs.is_empty() {
        return Ok(Vec::new());
    }
    let decode_job = |cb_ref: &CodeblockRef| -> Result<Vec<i32>, Error> {
        let resolution_geom = component
            .resolutions
            .get(cb_ref.resolution)
            .ok_or_else(|| j2k_error("code-block resolution out of range"))?;
        let band_geom = resolution_geom
            .bands
            .get(cb_ref.band)
            .ok_or_else(|| j2k_error("code-block subband out of range"))?;
        decode_codeblock(band_geom, &cb_ref.codeblock, component.coding.cb_style)
    };
    let workers = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .min(jobs.len());
    if workers <= 1 {
        let mut out = Vec::with_capacity(jobs.len());
        for cb_ref in jobs {
            out.push(DecodedCodeblock {
                cb_ref,
                values: decode_job(cb_ref)?,
            });
        }
        return Ok(out);
    }
    let next_job = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let results: Vec<OnceLock<Result<Vec<i32>, Error>>> =
        (0..jobs.len()).map(|_| OnceLock::new()).collect();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    if failed.load(Ordering::Relaxed) {
                        break;
                    }
                    let index = next_job.fetch_add(1, Ordering::Relaxed);
                    if index >= jobs.len() {
                        break;
                    }
                    let result = decode_job(jobs[index]);
                    if result.is_err() {
                        failed.store(true, Ordering::Relaxed);
                    }
                    let _ = results[index].set(result);
                }
            });
        }
    });
    let mut out = Vec::with_capacity(jobs.len());
    for (index, slot) in results.into_iter().enumerate() {
        let result = slot
            .into_inner()
            .unwrap_or_else(|| Err(j2k_error("code-block decode worker did not run")));
        let values = result?;
        out.push(DecodedCodeblock {
            cb_ref: jobs[index],
            values,
        });
    }
    Ok(out)
}

fn finalize_reversible_sample(
    value: i32,
    info: &super::markers::SizComponent,
) -> Result<i32, Error> {
    if info.signed {
        let min = -(1i32 << (info.bits - 1));
        let max = (1i32 << (info.bits - 1)) - 1;
        Ok(value.clamp(min, max))
    } else {
        let shift = 1i32 << (info.bits - 1);
        let max = ((1i64 << info.bits) - 1) as i32;
        let shifted = value
            .checked_add(shift)
            .ok_or_else(|| j2k_error("level shift overflow"))?;
        Ok(shifted.clamp(0, max))
    }
}

fn finalize_irreversible_sample(value: f32, info: &super::markers::SizComponent) -> i32 {
    if info.signed {
        let shifted = value.round() as i32;
        let min = -(1i32 << (info.bits - 1));
        let max = (1i32 << (info.bits - 1)) - 1;
        shifted.clamp(min, max)
    } else {
        let shift = 1i32 << (info.bits - 1);
        let max = ((1i64 << info.bits) - 1) as i32;
        let shifted = value + shift as f32;
        (shifted.round() as i32).clamp(0, max)
    }
}

#[allow(clippy::needless_range_loop)]
fn inverse_rct(planes: &mut [Vec<i32>; 3]) -> Result<(), Error> {
    let count = planes[0].len();
    if planes[1].len() != count || planes[2].len() != count {
        return Err(j2k_error(
            "component planes have mismatched dimensions for RCT",
        ));
    }
    for index in 0..count {
        let y0 = planes[0][index];
        let y1 = planes[1][index];
        let y2 = planes[2][index];
        let sum = y1
            .checked_add(y2)
            .ok_or_else(|| j2k_error("inverse RCT overflow"))?;
        let g = y0
            .checked_sub(sum >> 2)
            .ok_or_else(|| j2k_error("inverse RCT overflow"))?;
        let r = y2
            .checked_add(g)
            .ok_or_else(|| j2k_error("inverse RCT overflow"))?;
        let b = y1
            .checked_add(g)
            .ok_or_else(|| j2k_error("inverse RCT overflow"))?;
        planes[0][index] = r;
        planes[1][index] = g;
        planes[2][index] = b;
    }
    Ok(())
}

#[allow(clippy::needless_range_loop)]
fn inverse_ict(planes: &mut [Vec<f32>; 3]) -> Result<(), Error> {
    let count = planes[0].len();
    if planes[1].len() != count || planes[2].len() != count {
        return Err(j2k_error(
            "component planes have mismatched dimensions for ICT",
        ));
    }
    for index in 0..count {
        let y0 = planes[0][index];
        let y1 = planes[1][index];
        let y2 = planes[2][index];
        let r = y0 + 1.402 * y2;
        let g = y0 - 0.344_13 * y1 - 0.714_14 * y2;
        let b = y0 + 1.772 * y1;
        planes[0][index] = r;
        planes[1][index] = g;
        planes[2][index] = b;
    }
    Ok(())
}

fn component_plane_size(component: &ComponentGeometry) -> Result<usize, Error> {
    let width = (component.x1 - component.x0).max(0) as usize;
    let height = (component.y1 - component.y0).max(0) as usize;
    width
        .checked_mul(height)
        .ok_or_else(|| j2k_error("tile component sample count overflow"))
}

#[allow(clippy::needless_range_loop)]
pub(crate) fn decode_codestream(
    data: &[u8],
    parsed: &Codestream,
    info: &Jpeg2000Info,
) -> Result<Vec<i32>, Error> {
    let component_count = parsed.siz.components.len();
    if component_count != 1 && component_count != 3 {
        return Err(j2k_unsupported(format!(
            "only 1 and 3 component codestreams are supported, found {component_count}"
        )));
    }
    let cols = usize::try_from(parsed.siz.xsiz - parsed.siz.xosiz)
        .map_err(|_| j2k_error("image width overflow"))?;
    let rows = usize::try_from(parsed.siz.ysiz - parsed.siz.yosiz)
        .map_err(|_| j2k_error("image height overflow"))?;
    let output_len = rows
        .checked_mul(cols)
        .and_then(|pixels| pixels.checked_mul(component_count))
        .ok_or_else(|| j2k_error("decoded image sample count overflow"))?;
    let mut output = vec![0i32; output_len];
    let image_origin_x = parsed.siz.xosiz;
    let image_origin_y = parsed.siz.yosiz;
    for tile in &parsed.tiles {
        let geometry = tile_components(tile, &parsed.siz)?;
        let mut tile_data = Vec::new();
        for part in &tile.parts {
            let start = parsed
                .stream_offset
                .checked_add(part.data_start)
                .ok_or_else(|| j2k_error("tile data offset overflow"))?;
            let end = parsed
                .stream_offset
                .checked_add(part.data_end)
                .ok_or_else(|| j2k_error("tile data offset overflow"))?;
            let bytes = data
                .get(start..end)
                .ok_or_else(|| j2k_error("tile-part data lies outside the codestream"))?;
            tile_data.extend_from_slice(bytes);
        }
        let refs = parse_tile_packets(&geometry, tile, &tile_data)?;
        let mct = tile.coding.mct;
        if mct > 1 {
            return Err(j2k_unsupported(format!(
                "multiple component transform selector {mct} is not supported"
            )));
        }
        if mct == 1 {
            if component_count != 3 {
                return Err(j2k_error("MCT requires a three-component codestream"));
            }
            let first_transform = geometry[0].coding.transform;
            let first_info = parsed.siz.components[0];
            for component in 1..3 {
                if geometry[component].coding.transform != first_transform {
                    return Err(j2k_unsupported(
                        "MCT requires all components to use the same wavelet transform",
                    ));
                }
                let info = parsed.siz.components[component];
                if info.bits != first_info.bits || info.signed != first_info.signed {
                    return Err(j2k_unsupported(
                        "MCT requires all components to have the same precision and signedness",
                    ));
                }
            }
            if first_transform == 1 {
                let mut planes: [Vec<i32>; 3] = [
                    decode_reversible_component(&geometry[0], &refs, 0)?,
                    decode_reversible_component(&geometry[1], &refs, 1)?,
                    decode_reversible_component(&geometry[2], &refs, 2)?,
                ];
                inverse_rct(&mut planes)?;
                for component in 0..3 {
                    let info = parsed.siz.components[component];
                    for value in &mut planes[component] {
                        *value = finalize_reversible_sample(*value, &info)?;
                    }
                }
                write_tile_multi(
                    &mut output,
                    cols,
                    rows,
                    image_origin_x,
                    image_origin_y,
                    tile,
                    &geometry[0],
                    &[&planes[0], &planes[1], &planes[2]],
                )?;
            } else if first_transform == 0 {
                let precision = parsed.siz.components[0].bits;
                let mut planes: [Vec<f32>; 3] = [
                    decode_irreversible_component(&geometry[0], &refs, 0, precision)?,
                    decode_irreversible_component(&geometry[1], &refs, 1, precision)?,
                    decode_irreversible_component(&geometry[2], &refs, 2, precision)?,
                ];
                inverse_ict(&mut planes)?;
                let finalized: [Vec<i32>; 3] = std::array::from_fn(|component| {
                    let info = parsed.siz.components[component];
                    planes[component]
                        .iter()
                        .map(|&value| finalize_irreversible_sample(value, &info))
                        .collect()
                });
                write_tile_multi(
                    &mut output,
                    cols,
                    rows,
                    image_origin_x,
                    image_origin_y,
                    tile,
                    &geometry[0],
                    &[&finalized[0], &finalized[1], &finalized[2]],
                )?;
            } else {
                return Err(j2k_error(format!(
                    "invalid wavelet transform selector {first_transform}"
                )));
            }
        } else {
            let mut finalized: Vec<Vec<i32>> = Vec::with_capacity(component_count);
            let _ = info;
            for component_index in 0..component_count {
                let component = &geometry[component_index];
                let component_info = parsed.siz.components[component_index];
                let transform = component.coding.transform;
                let plane = if transform == 1 {
                    let values = decode_reversible_component(component, &refs, component_index)?;
                    values
                        .into_iter()
                        .map(|value| finalize_reversible_sample(value, &component_info))
                        .collect::<Result<Vec<_>, _>>()?
                } else if transform == 0 {
                    let values = decode_irreversible_component(
                        component,
                        &refs,
                        component_index,
                        component_info.bits,
                    )?;
                    values
                        .into_iter()
                        .map(|value| finalize_irreversible_sample(value, &component_info))
                        .collect()
                } else {
                    return Err(j2k_error(format!(
                        "invalid wavelet transform selector {transform}"
                    )));
                };
                let expected = component_plane_size(component)?;
                if plane.len() != expected {
                    return Err(j2k_error("decoded component plane has unexpected size"));
                }
                finalized.push(plane);
            }
            if component_count == 3 && info.ybr_full {
                convert_ybr_full(&mut finalized, &parsed.siz.components)?;
            }
            if component_count == 1 {
                let width = (geometry[0].x1 - geometry[0].x0) as usize;
                let height = (geometry[0].y1 - geometry[0].y0) as usize;
                write_tile_single(
                    &mut output,
                    cols,
                    rows,
                    image_origin_x,
                    image_origin_y,
                    tile,
                    width,
                    height,
                    &finalized[0],
                )?;
            } else {
                write_tile_multi(
                    &mut output,
                    cols,
                    rows,
                    image_origin_x,
                    image_origin_y,
                    tile,
                    &geometry[0],
                    &[&finalized[0], &finalized[1], &finalized[2]],
                )?;
            }
        }
    }
    Ok(output)
}

#[allow(clippy::needless_range_loop)]
fn convert_ybr_full(
    planes: &mut [Vec<i32>],
    components: &[super::markers::SizComponent],
) -> Result<(), Error> {
    if planes.len() != 3 || components.len() != 3 {
        return Err(j2k_error("YBR_FULL conversion requires three components"));
    }
    let first = components[0];
    if components[1].bits != first.bits
        || components[2].bits != first.bits
        || components[1].signed != first.signed
        || components[2].signed != first.signed
    {
        return Err(j2k_unsupported(
            "YBR_FULL components must have matching precision and signedness",
        ));
    }
    let count = planes[0].len();
    if planes[1].len() != count || planes[2].len() != count {
        return Err(j2k_error("YBR_FULL component planes have mismatched sizes"));
    }
    let bits = first.bits;
    let min = if first.signed {
        -(1i64 << (bits - 1))
    } else {
        0
    };
    let max = if first.signed {
        (1i64 << (bits - 1)) - 1
    } else {
        (1i64 << bits) - 1
    };
    let center = if first.signed {
        0.0f64
    } else {
        (1i64 << (bits - 1)) as f64
    };
    let clamp = |value: f64| -> i32 { value.round().clamp(min as f64, max as f64) as i32 };
    for index in 0..count {
        let y = f64::from(planes[0][index]);
        let cb = f64::from(planes[1][index]) - center;
        let cr = f64::from(planes[2][index]) - center;
        planes[0][index] = clamp(y + 1.402 * cr);
        planes[1][index] = clamp(y - 0.344_136 * cb - 0.714_136 * cr);
        planes[2][index] = clamp(y + 1.772 * cb);
    }
    Ok(())
}

fn tile_dimensions(component: &ComponentGeometry) -> Result<(usize, usize), Error> {
    let width = usize::try_from(component.x1 - component.x0)
        .map_err(|_| j2k_error("tile width overflow"))?;
    let height = usize::try_from(component.y1 - component.y0)
        .map_err(|_| j2k_error("tile height overflow"))?;
    Ok((width, height))
}

#[allow(clippy::too_many_arguments)]
fn write_tile_single(
    output: &mut [i32],
    cols: usize,
    rows: usize,
    image_origin_x: u32,
    image_origin_y: u32,
    tile: &super::markers::Tile,
    width: usize,
    height: usize,
    plane: &[i32],
) -> Result<(), Error> {
    if plane.len() != width.saturating_mul(height) {
        return Err(j2k_error(
            "component plane size does not match tile dimensions",
        ));
    }
    let tile_x0 = usize::try_from(tile.x0 - image_origin_x)
        .map_err(|_| j2k_error("tile origin underflow"))?;
    let tile_y0 = usize::try_from(tile.y0 - image_origin_y)
        .map_err(|_| j2k_error("tile origin underflow"))?;
    for y in 0..height {
        let out_y = tile_y0
            .checked_add(y)
            .ok_or_else(|| j2k_error("tile row overflow"))?;
        if out_y >= rows {
            return Err(j2k_error("tile row lies outside the image"));
        }
        for x in 0..width {
            let out_x = tile_x0
                .checked_add(x)
                .ok_or_else(|| j2k_error("tile column overflow"))?;
            if out_x >= cols {
                return Err(j2k_error("tile column lies outside the image"));
            }
            output[out_y * cols + out_x] = plane[y * width + x];
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_tile_multi(
    output: &mut [i32],
    cols: usize,
    rows: usize,
    image_origin_x: u32,
    image_origin_y: u32,
    tile: &super::markers::Tile,
    component: &ComponentGeometry,
    planes: &[&[i32]; 3],
) -> Result<(), Error> {
    let (width, height) = tile_dimensions(component)?;
    let expected = width
        .checked_mul(height)
        .ok_or_else(|| j2k_error("tile sample count overflow"))?;
    for plane in planes {
        if plane.len() != expected {
            return Err(j2k_error(
                "component plane size does not match tile dimensions",
            ));
        }
    }
    let tile_x0 = usize::try_from(tile.x0 - image_origin_x)
        .map_err(|_| j2k_error("tile origin underflow"))?;
    let tile_y0 = usize::try_from(tile.y0 - image_origin_y)
        .map_err(|_| j2k_error("tile origin underflow"))?;
    for y in 0..height {
        let out_y = tile_y0
            .checked_add(y)
            .ok_or_else(|| j2k_error("tile row overflow"))?;
        if out_y >= rows {
            return Err(j2k_error("tile row lies outside the image"));
        }
        for x in 0..width {
            let out_x = tile_x0
                .checked_add(x)
                .ok_or_else(|| j2k_error("tile column overflow"))?;
            if out_x >= cols {
                return Err(j2k_error("tile column lies outside the image"));
            }
            let dst = (out_y * cols + out_x) * 3;
            let src = y * width + x;
            output[dst] = planes[0][src];
            output[dst + 1] = planes[1][src];
            output[dst + 2] = planes[2][src];
        }
    }
    Ok(())
}

fn dequant_step(band: &super::geometry::BandGeometry, precision: u8) -> f32 {
    if band.quant_exp == 0 && band.quant_mant == 0 {
        return 1.0;
    }
    let gain = match band.orientation {
        Orientation::Ll => 0i32,
        Orientation::Hl | Orientation::Lh => 1,
        Orientation::Hh => 2,
    };
    let exponent = i32::from(precision) + gain - i32::from(band.quant_exp);
    let scale = 2.0f32.powi(exponent);
    scale * (1.0 + f32::from(band.quant_mant) / 2048.0)
}
