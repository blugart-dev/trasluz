use super::geometry::{ComponentGeometry, Orientation};
use super::j2k_error;
use crate::error::Error;

pub(crate) struct PlaneI32 {
    pub x0: i32,
    pub y0: i32,
    pub width: usize,
    pub height: usize,
    pub data: Vec<i32>,
}

pub(crate) struct PlaneF32 {
    pub x0: i32,
    pub y0: i32,
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

fn clamp_index(value: i32, origin: i32, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let last = origin + len as i32 - 1;
    let clamped = value.clamp(origin, last);
    Some((clamped - origin) as usize)
}

fn lookup_i32(data: &[i32], origin: i32, value: i32) -> i32 {
    clamp_index(value, origin, data.len())
        .and_then(|index| data.get(index).copied())
        .unwrap_or(0)
}

fn lookup_f32(data: &[f32], origin: i32, value: i32) -> f32 {
    clamp_index(value, origin, data.len())
        .and_then(|index| data.get(index).copied())
        .unwrap_or(0.0)
}

fn synth_5_3_1d(
    low: &[i32],
    low_origin: i32,
    high: &[i32],
    high_origin: i32,
    full_origin: i32,
    full_len: usize,
) -> Vec<i32> {
    let full_last = full_origin + full_len as i32 - 1;
    let reflect = |mut value: i32| -> i32 {
        if full_len <= 1 {
            return full_origin;
        }
        while value < full_origin || value > full_last {
            if value < full_origin {
                value = 2 * full_origin - value;
            }
            if value > full_last {
                value = 2 * full_last - value;
            }
        }
        value
    };
    let even_value = |n: i32| -> i32 {
        let full_x = 2 * n;
        let reflected_x = reflect(full_x);
        let n = reflected_x.div_euclid(2);
        let l = lookup_i32(low, low_origin, n);
        if high.is_empty() {
            l
        } else {
            let left_full = reflect(2 * (n - 1) + 1);
            let right_full = reflect(2 * n + 1);
            let h_left = lookup_i32(high, high_origin, left_full.div_euclid(2));
            let h_right = lookup_i32(high, high_origin, right_full.div_euclid(2));
            l.wrapping_sub(h_left.wrapping_add(h_right).wrapping_add(2) >> 2)
        }
    };
    let mut out = Vec::with_capacity(full_len);
    for offset in 0..full_len {
        let x = full_origin + offset as i32;
        let n = x.div_euclid(2);
        if x.rem_euclid(2) == 0 {
            out.push(even_value(n));
        } else {
            let h = lookup_i32(high, high_origin, n);
            if low.is_empty() {
                out.push(if full_len == 1 { h >> 1 } else { h });
            } else {
                let left = even_value(n);
                let right = even_value(n + 1);
                out.push(h.wrapping_add(left.wrapping_add(right) >> 1));
            }
        }
    }
    out
}

const K: f32 = 1.230_174_1;
const INV_K: f32 = 0.812_893_1;
const ALPHA: f32 = -1.586_134_3;
const BETA: f32 = -0.052_980_117;
const GAMMA: f32 = 0.882_911_1;
const DELTA: f32 = 0.443_506_85;

fn synth_9_7_1d(
    low: &[f32],
    low_origin: i32,
    high: &[f32],
    high_origin: i32,
    full_origin: i32,
    full_len: usize,
) -> Vec<f32> {
    let mut low_scaled: Vec<f32> = low.iter().map(|&value| value * K).collect();
    let mut high_scaled: Vec<f32> = high.iter().map(|&value| value * INV_K).collect();
    if !low_scaled.is_empty() && !high_scaled.is_empty() {
        // Undo step 4: low -= delta * (high[n-1] + high[n]).
        for (index, low_value) in low_scaled.iter_mut().enumerate() {
            let n = low_origin + index as i32;
            let left = lookup_f32(&high_scaled, high_origin, n - 1);
            let right = lookup_f32(&high_scaled, high_origin, n);
            *low_value -= DELTA * (left + right);
        }
        // Undo step 3: high -= gamma * (low[n] + low[n+1]).
        for (index, high_value) in high_scaled.iter_mut().enumerate() {
            let n = high_origin + index as i32;
            let left = lookup_f32(&low_scaled, low_origin, n);
            let right = lookup_f32(&low_scaled, low_origin, n + 1);
            *high_value -= GAMMA * (left + right);
        }
        // Undo step 2: low -= beta * (high[n-1] + high[n]).
        for (index, low_value) in low_scaled.iter_mut().enumerate() {
            let n = low_origin + index as i32;
            let left = lookup_f32(&high_scaled, high_origin, n - 1);
            let right = lookup_f32(&high_scaled, high_origin, n);
            *low_value -= BETA * (left + right);
        }
        // Undo step 1: high -= alpha * (low[n] + low[n+1]).
        for (index, high_value) in high_scaled.iter_mut().enumerate() {
            let n = high_origin + index as i32;
            let left = lookup_f32(&low_scaled, low_origin, n);
            let right = lookup_f32(&low_scaled, low_origin, n + 1);
            *high_value -= ALPHA * (left + right);
        }
    }
    let mut out = Vec::with_capacity(full_len);
    for offset in 0..full_len {
        let x = full_origin + offset as i32;
        let n = x.div_euclid(2);
        if x.rem_euclid(2) == 0 {
            out.push(
                clamp_index(n, low_origin, low_scaled.len())
                    .and_then(|index| low_scaled.get(index).copied())
                    .unwrap_or(0.0),
            );
        } else {
            let value = clamp_index(n, high_origin, high_scaled.len())
                .and_then(|index| high_scaled.get(index).copied())
                .unwrap_or(0.0);
            out.push(if full_len == 1 && full_origin.rem_euclid(2) != 0 {
                value / 2.0
            } else {
                value
            });
        }
    }
    out
}

fn take_band<T>(
    component: &ComponentGeometry,
    bands: &mut [Vec<T>],
    level: usize,
    index: usize,
) -> Result<(i32, i32, i32, i32, Vec<T>), Error> {
    let band = component
        .resolutions
        .get(level)
        .and_then(|resolution| resolution.bands.get(index))
        .ok_or_else(|| j2k_error("subband geometry index out of range"))?;
    let expected = band
        .width()
        .checked_mul(band.height())
        .ok_or_else(|| j2k_error("subband sample count overflow"))?;
    let slot = bands
        .get_mut(index)
        .ok_or_else(|| j2k_error("subband data index out of range"))?;
    if slot.len() != expected {
        return Err(j2k_error("subband data length does not match geometry"));
    }
    let data = std::mem::take(slot);
    Ok((band.x0, band.y0, band.x1, band.y1, data))
}

#[allow(clippy::needless_range_loop)]
pub(crate) fn inverse_5_3(
    component: &ComponentGeometry,
    mut levels: Vec<Vec<Vec<i32>>>,
) -> Result<PlaneI32, Error> {
    let numres = component.resolutions.len();
    if levels.len() != numres {
        return Err(j2k_error("resolution band table length mismatch"));
    }
    let res0 = &component.resolutions[0];
    let ll = levels
        .first_mut()
        .and_then(|bands| bands.first_mut())
        .ok_or_else(|| j2k_error("missing LL subband"))?;
    let expected0 = res0
        .bands
        .first()
        .map(|band| band.width().saturating_mul(band.height()))
        .unwrap_or(0);
    if ll.len() != expected0 {
        return Err(j2k_error("LL subband data length mismatch"));
    }
    let mut plane = PlaneI32 {
        x0: res0.x0,
        y0: res0.y0,
        width: (res0.x1 - res0.x0).max(0) as usize,
        height: (res0.y1 - res0.y0).max(0) as usize,
        data: levels[0][0].clone(),
    };
    for level in 1..numres {
        let resolution = &component.resolutions[level];
        if resolution.bands.len() != 3 {
            return Err(j2k_error("detail resolution does not have three subbands"));
        }
        let mut bands_data = std::mem::take(&mut levels[level]);
        let (hl_x0, hl_y0, hl_x1, hl_y1, hl_data) =
            take_band(component, &mut bands_data, level, 0)?;
        let (lh_x0, lh_y0, lh_x1, lh_y1, lh_data) =
            take_band(component, &mut bands_data, level, 1)?;
        let (hh_x0, hh_y0, hh_x1, hh_y1, hh_data) =
            take_band(component, &mut bands_data, level, 2)?;
        let low_x0 = resolution.x0.div_euclid(2);
        let low_x1 = low_x0 + (plane.width as i32);
        let _ = low_x1;
        let full_width = (resolution.x1 - resolution.x0).max(0) as usize;
        let full_height = (resolution.y1 - resolution.y0).max(0) as usize;
        let low_y0 = plane.y0;
        let low_y1 = plane.y0 + plane.height as i32;
        let hl_width = (hl_x1 - hl_x0).max(0) as usize;
        let hl_height = (hl_y1 - hl_y0).max(0) as usize;
        let lh_width = (lh_x1 - lh_x0).max(0) as usize;
        let hh_width = (hh_x1 - hh_x0).max(0) as usize;
        let hh_height = (hh_y1 - hh_y0).max(0) as usize;
        let _ = (hl_width, hl_height, lh_width, hh_width, hh_height);
        // Horizontal synthesis of the low-vertical (LL + HL) rows.
        let mut low_y_rows = Vec::with_capacity(plane.height * full_width);
        for y in low_y0..low_y1 {
            let row_low = if y >= plane.y0 && y < plane.y0 + plane.height as i32 {
                let start = (y - plane.y0) as usize * plane.width;
                &plane.data[start..start + plane.width]
            } else {
                &[][..]
            };
            let row_high = if y >= hl_y0 && y < hl_y1 {
                let start = (y - hl_y0) as usize * hl_width;
                &hl_data[start..start + hl_width]
            } else {
                &[][..]
            };
            let row = synth_5_3_1d(
                row_low,
                plane.x0,
                row_high,
                hl_x0,
                resolution.x0,
                full_width,
            );
            low_y_rows.extend_from_slice(&row);
        }
        // Horizontal synthesis of the high-vertical (LH + HH) rows.
        let high_y0 = lh_y0;
        let high_y1 = lh_y1;
        let high_height = (high_y1 - high_y0).max(0) as usize;
        let mut high_y_rows = Vec::with_capacity(high_height * full_width);
        for y in high_y0..high_y1 {
            let row_low = if y >= lh_y0 && y < lh_y1 {
                let start = (y - lh_y0) as usize * lh_width;
                &lh_data[start..start + lh_width]
            } else {
                &[][..]
            };
            let row_high = if y >= hh_y0 && y < hh_y1 {
                let start = (y - hh_y0) as usize * hh_width;
                &hh_data[start..start + hh_width]
            } else {
                &[][..]
            };
            let row = synth_5_3_1d(row_low, lh_x0, row_high, hh_x0, resolution.x0, full_width);
            high_y_rows.extend_from_slice(&row);
        }
        // Vertical synthesis for each column.
        let mut output = vec![0i32; full_width * full_height];
        for x in 0..full_width {
            let mut low_col = Vec::with_capacity(plane.height);
            for y in 0..plane.height {
                low_col.push(low_y_rows[y * full_width + x]);
            }
            let mut high_col = Vec::with_capacity(high_height);
            for y in 0..high_height {
                high_col.push(high_y_rows[y * full_width + x]);
            }
            let column = synth_5_3_1d(
                &low_col,
                low_y0,
                &high_col,
                high_y0,
                resolution.y0,
                full_height,
            );
            for y in 0..full_height {
                output[y * full_width + x] = column[y];
            }
        }
        let _ = (Orientation::Hl, Orientation::Lh, Orientation::Hh);
        plane = PlaneI32 {
            x0: resolution.x0,
            y0: resolution.y0,
            width: full_width,
            height: full_height,
            data: output,
        };
    }
    Ok(plane)
}

#[allow(clippy::needless_range_loop)]
pub(crate) fn inverse_9_7(
    component: &ComponentGeometry,
    mut levels: Vec<Vec<Vec<f32>>>,
) -> Result<PlaneF32, Error> {
    let numres = component.resolutions.len();
    if levels.len() != numres {
        return Err(j2k_error("resolution band table length mismatch"));
    }
    let res0 = &component.resolutions[0];
    let expected0 = res0
        .bands
        .first()
        .map(|band| band.width().saturating_mul(band.height()))
        .unwrap_or(0);
    if levels[0].first().map(|band| band.len()) != Some(expected0) {
        return Err(j2k_error("LL subband data length mismatch"));
    }
    let mut plane = PlaneF32 {
        x0: res0.x0,
        y0: res0.y0,
        width: (res0.x1 - res0.x0).max(0) as usize,
        height: (res0.y1 - res0.y0).max(0) as usize,
        data: levels[0][0].clone(),
    };
    for level in 1..numres {
        let resolution = &component.resolutions[level];
        if resolution.bands.len() != 3 {
            return Err(j2k_error("detail resolution does not have three subbands"));
        }
        let mut bands_data = std::mem::take(&mut levels[level]);
        let (hl_x0, hl_y0, hl_x1, hl_y1, hl_data) =
            take_band(component, &mut bands_data, level, 0)?;
        let (lh_x0, lh_y0, lh_x1, lh_y1, lh_data) =
            take_band(component, &mut bands_data, level, 1)?;
        let (hh_x0, hh_y0, hh_x1, hh_y1, hh_data) =
            take_band(component, &mut bands_data, level, 2)?;
        let full_width = (resolution.x1 - resolution.x0).max(0) as usize;
        let full_height = (resolution.y1 - resolution.y0).max(0) as usize;
        let low_y0 = plane.y0;
        let low_y1 = plane.y0 + plane.height as i32;
        let hl_width = (hl_x1 - hl_x0).max(0) as usize;
        let hl_height = (hl_y1 - hl_y0).max(0) as usize;
        let lh_width = (lh_x1 - lh_x0).max(0) as usize;
        let hh_width = (hh_x1 - hh_x0).max(0) as usize;
        let hh_height = (hh_y1 - hh_y0).max(0) as usize;
        let _ = (hl_height, lh_width, hh_width, hh_height);
        let mut low_y_rows = Vec::with_capacity(plane.height * full_width);
        for y in low_y0..low_y1 {
            let row_low = if y >= plane.y0 && y < plane.y0 + plane.height as i32 {
                let start = (y - plane.y0) as usize * plane.width;
                &plane.data[start..start + plane.width]
            } else {
                &[][..]
            };
            let row_high = if y >= hl_y0 && y < hl_y1 {
                let start = (y - hl_y0) as usize * hl_width;
                &hl_data[start..start + hl_width]
            } else {
                &[][..]
            };
            let row = synth_9_7_1d(
                row_low,
                plane.x0,
                row_high,
                hl_x0,
                resolution.x0,
                full_width,
            );
            low_y_rows.extend_from_slice(&row);
        }
        let high_y0 = lh_y0;
        let high_y1 = lh_y1;
        let high_height = (high_y1 - high_y0).max(0) as usize;
        let mut high_y_rows = Vec::with_capacity(high_height * full_width);
        for y in high_y0..high_y1 {
            let row_low = if y >= lh_y0 && y < lh_y1 {
                let start = (y - lh_y0) as usize * lh_width;
                &lh_data[start..start + lh_width]
            } else {
                &[][..]
            };
            let row_high = if y >= hh_y0 && y < hh_y1 {
                let start = (y - hh_y0) as usize * hh_width;
                &hh_data[start..start + hh_width]
            } else {
                &[][..]
            };
            let row = synth_9_7_1d(row_low, lh_x0, row_high, hh_x0, resolution.x0, full_width);
            high_y_rows.extend_from_slice(&row);
        }
        let mut output = vec![0.0f32; full_width * full_height];
        for x in 0..full_width {
            let mut low_col = Vec::with_capacity(plane.height);
            for y in 0..plane.height {
                low_col.push(low_y_rows[y * full_width + x]);
            }
            let mut high_col = Vec::with_capacity(high_height);
            for y in 0..high_height {
                high_col.push(high_y_rows[y * full_width + x]);
            }
            let column = synth_9_7_1d(
                &low_col,
                low_y0,
                &high_col,
                high_y0,
                resolution.y0,
                full_height,
            );
            for y in 0..full_height {
                output[y * full_width + x] = column[y];
            }
        }
        plane = PlaneF32 {
            x0: resolution.x0,
            y0: resolution.y0,
            width: full_width,
            height: full_height,
            data: output,
        };
    }
    Ok(plane)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ceil_div2(value: i32) -> i32 {
        value.div_euclid(2) + value.rem_euclid(2)
    }

    fn floor_div2(value: i32) -> i32 {
        value.div_euclid(2)
    }

    fn reflect_full(mut value: i32, origin: i32, len: usize) -> i32 {
        if len <= 1 {
            return origin;
        }
        let last = origin + len as i32 - 1;
        while value < origin || value > last {
            if value < origin {
                value = 2 * origin - value;
            }
            if value > last {
                value = 2 * last - value;
            }
        }
        value
    }

    fn low_bounds(origin: i32, len: usize) -> (i32, usize) {
        let start = ceil_div2(origin);
        let end = ceil_div2(origin + len as i32);
        (start, (end - start).max(0) as usize)
    }

    fn high_bounds(origin: i32, len: usize) -> (i32, usize) {
        let start = floor_div2(origin);
        let end = floor_div2(origin + len as i32);
        (start, (end - start).max(0) as usize)
    }

    fn reference_5_3(
        low: &[i32],
        low_origin: i32,
        high: &[i32],
        high_origin: i32,
        origin: i32,
        len: usize,
    ) -> Vec<i32> {
        if len == 1 && origin.rem_euclid(2) != 0 {
            return vec![high[0] >> 1];
        }
        let lookup_low = |n: i32| -> i32 { low[(n - low_origin) as usize] };
        let lookup_high = |n: i32| -> i32 { high[(n - high_origin) as usize] };
        let even_at = |x: i32| -> i32 {
            let rx = reflect_full(x, origin, len);
            let n = floor_div2(rx);
            let l = lookup_low(n);
            if high.is_empty() {
                return l;
            }
            let left = floor_div2(reflect_full(2 * n - 1, origin, len));
            let right = floor_div2(reflect_full(2 * n + 1, origin, len));
            let h_left = lookup_high(left);
            let h_right = lookup_high(right);
            l.wrapping_sub(h_left.wrapping_add(h_right).wrapping_add(2) >> 2)
        };
        let mut out = Vec::with_capacity(len);
        for offset in 0..len {
            let x = origin + offset as i32;
            if x.rem_euclid(2) == 0 {
                out.push(even_at(x));
            } else {
                let n = floor_div2(x);
                let h = lookup_high(n);
                if low.is_empty() {
                    out.push(h);
                } else {
                    let left = even_at(x - 1);
                    let right = even_at(x + 1);
                    out.push(h.wrapping_add(left.wrapping_add(right) >> 1));
                }
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn reference_9_7(
        low: &[f32],
        low_origin: i32,
        high: &[f32],
        high_origin: i32,
        origin: i32,
        len: usize,
    ) -> Vec<f32> {
        if len == 1 {
            if origin.rem_euclid(2) == 0 {
                return vec![low[0] * K];
            }
            return vec![high[0] * INV_K / 2.0];
        }
        let mut low_scaled: Vec<f32> = low.iter().map(|&value| value * K).collect();
        let mut high_scaled: Vec<f32> = high.iter().map(|&value| value * INV_K).collect();
        let lookup_low = |values: &[f32], n: i32| -> f32 {
            let rx = reflect_full(2 * n, origin, len);
            let index = floor_div2(rx) - low_origin;
            values[index as usize]
        };
        let lookup_high = |values: &[f32], n: i32| -> f32 {
            let rx = reflect_full(2 * n + 1, origin, len);
            let index = floor_div2(rx) - high_origin;
            values[index as usize]
        };
        for index in 0..low_scaled.len() {
            let n = low_origin + index as i32;
            low_scaled[index] -= DELTA * (lookup_high(&high_scaled, n - 1) + lookup_high(&high_scaled, n));
        }
        for index in 0..high_scaled.len() {
            let n = high_origin + index as i32;
            high_scaled[index] -= GAMMA * (lookup_low(&low_scaled, n) + lookup_low(&low_scaled, n + 1));
        }
        for index in 0..low_scaled.len() {
            let n = low_origin + index as i32;
            low_scaled[index] -= BETA * (lookup_high(&high_scaled, n - 1) + lookup_high(&high_scaled, n));
        }
        for index in 0..high_scaled.len() {
            let n = high_origin + index as i32;
            high_scaled[index] -= ALPHA * (lookup_low(&low_scaled, n) + lookup_low(&low_scaled, n + 1));
        }
        let mut out = Vec::with_capacity(len);
        for offset in 0..len {
            let x = origin + offset as i32;
            let n = floor_div2(x);
            if x.rem_euclid(2) == 0 {
                out.push(low_scaled[(n - low_origin) as usize]);
            } else {
                out.push(high_scaled[(n - high_origin) as usize]);
            }
        }
        out
    }

    #[test]
    fn inverse_5_3_matches_reference_for_all_origin_and_length_parities() {
        for origin in 0..6i32 {
            for len in 1..=8usize {
                let (low_origin, low_len) = low_bounds(origin, len);
                let (high_origin, high_len) = high_bounds(origin, len);
                let low: Vec<i32> = (0..low_len)
                    .map(|index| ((index * 13 + origin as usize * 5 + 7) % 31) as i32 - 15)
                    .collect();
                let high: Vec<i32> = (0..high_len)
                    .map(|index| ((index * 11 + origin as usize * 3 + 2) % 29) as i32 - 14)
                    .collect();
                let actual = synth_5_3_1d(
                    &low,
                    low_origin,
                    &high,
                    high_origin,
                    origin,
                    len,
                );
                let expected = reference_5_3(
                    &low,
                    low_origin,
                    &high,
                    high_origin,
                    origin,
                    len,
                );
                assert_eq!(
                    actual, expected,
                    "5/3 origin={origin} len={len} low={low:?} high={high:?}"
                );
            }
        }
    }

    #[test]
    fn inverse_9_7_matches_reference_for_all_origin_and_length_parities() {
        for origin in 0..6i32 {
            for len in 1..=8usize {
                let (low_origin, low_len) = low_bounds(origin, len);
                let (high_origin, high_len) = high_bounds(origin, len);
                let low: Vec<f32> = (0..low_len)
                    .map(|index| ((index * 13 + origin as usize * 5 + 7) % 31) as f32 - 15.0)
                    .collect();
                let high: Vec<f32> = (0..high_len)
                    .map(|index| ((index * 11 + origin as usize * 3 + 2) % 29) as f32 - 14.0)
                    .collect();
                let actual = synth_9_7_1d(
                    &low,
                    low_origin,
                    &high,
                    high_origin,
                    origin,
                    len,
                );
                let expected = reference_9_7(
                    &low,
                    low_origin,
                    &high,
                    high_origin,
                    origin,
                    len,
                );
                assert_eq!(actual.len(), expected.len());
                for (index, (&got, &want)) in actual.iter().zip(expected.iter()).enumerate() {
                    assert!(
                        (got - want).abs() <= 1e-3,
                        "9/7 origin={origin} len={len} sample={index} got={got} want={want}"
                    );
                }
            }
        }
    }
}
