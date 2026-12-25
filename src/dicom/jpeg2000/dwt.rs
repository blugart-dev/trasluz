//! Inverse wavelet transforms of T.800 Annex F.
//!
//! Each level interleaves its four subbands by absolute coordinate parity
//! (even = low, odd = high) and then runs the lifting steps in place, first
//! along rows and then along columns, with whole-sample symmetric extension.

use super::geometry::{BandGeometry, ComponentGeometry, Orientation};
use super::j2k_error;
use crate::error::Error;

pub(crate) struct Plane<T> {
    pub width: usize,
    pub height: usize,
    pub data: Vec<T>,
}

/// Lifting kernel. Even-numbered steps update even (low-pass) coordinates,
/// odd-numbered steps update odd (high-pass) ones.
trait Kernel {
    type Sample: Copy + Default;
    const STEPS: usize;
    fn scale(value: Self::Sample, high: bool) -> Self::Sample;
    /// A line of length one at an odd coordinate holds twice its sample; at an
    /// even coordinate it holds the sample itself. No scaling applies (F.3.6).
    fn halve(value: Self::Sample) -> Self::Sample;
    fn lift(
        step: usize,
        value: Self::Sample,
        left: Self::Sample,
        right: Self::Sample,
    ) -> Self::Sample;
}

struct Reversible53;

impl Kernel for Reversible53 {
    type Sample = i32;
    const STEPS: usize = 2;

    #[inline(always)]
    fn scale(value: i32, _high: bool) -> i32 {
        value
    }

    #[inline(always)]
    fn halve(value: i32) -> i32 {
        value / 2
    }

    #[inline(always)]
    fn lift(step: usize, value: i32, left: i32, right: i32) -> i32 {
        let sum = left.wrapping_add(right);
        if step == 0 {
            value.wrapping_sub(sum.wrapping_add(2) >> 2)
        } else {
            value.wrapping_add(sum >> 1)
        }
    }
}

struct Irreversible97;

/// Table F.4. OpenJPEG rounds 2/K to 1.625732422 (1.625786132 is exact), which
/// moves its own lossy output away from this one: by 1 in any precision, by 2
/// in 15 bits and by up to 6 in 16 bits, as far as has been seen.
const K: f32 = 1.230_174_1;
const INV_K: f32 = 0.812_893_1;
/// delta, gamma, beta, alpha: the forward steps in reverse order.
const LIFT_97: [f32; 4] = [0.443_506_85, 0.882_911_1, -0.052_980_117, -1.586_134_3];

impl Kernel for Irreversible97 {
    type Sample = f32;
    const STEPS: usize = 4;

    #[inline(always)]
    fn scale(value: f32, high: bool) -> f32 {
        value * if high { INV_K } else { K }
    }

    #[inline(always)]
    fn halve(value: f32) -> f32 {
        value / 2.0
    }

    #[inline(always)]
    fn lift(step: usize, value: f32, left: f32, right: f32) -> f32 {
        value - LIFT_97[step] * (left + right)
    }
}

/// First index of the samples step `step` updates in a line whose first
/// sample has coordinate parity `parity`.
fn first_index(step: usize, parity: usize) -> usize {
    (step + parity) % 2
}

/// Synthesize one interleaved line in place.
fn synthesize_line<W: Kernel>(line: &mut [W::Sample], parity: usize) {
    let len = line.len();
    if len <= 1 {
        if parity == 1
            && let Some(value) = line.first_mut()
        {
            *value = W::halve(*value);
        }
        return;
    }
    for (index, value) in line.iter_mut().enumerate() {
        *value = W::scale(*value, (index + parity) % 2 == 1);
    }
    for step in 0..W::STEPS {
        for index in (first_index(step, parity)..len).step_by(2) {
            let left = line[if index == 0 { 1 } else { index - 1 }];
            let right = line[if index + 1 == len {
                index - 1
            } else {
                index + 1
            }];
            line[index] = W::lift(step, line[index], left, right);
        }
    }
}

/// Synthesize every column in place, working on whole rows at a time.
fn synthesize_columns<W: Kernel>(
    data: &mut [W::Sample],
    width: usize,
    height: usize,
    parity: usize,
) {
    if height <= 1 {
        if parity == 1 {
            data.iter_mut().for_each(|value| *value = W::halve(*value));
        }
        return;
    }
    for (y, row) in data.chunks_exact_mut(width).enumerate() {
        let high = (y + parity) % 2 == 1;
        row.iter_mut()
            .for_each(|value| *value = W::scale(*value, high));
    }
    for step in 0..W::STEPS {
        for y in (first_index(step, parity)..height).step_by(2) {
            let (above, rest) = data.split_at_mut(y * width);
            let (row, below) = rest.split_at_mut(width);
            let (up, down) = match (y, y + 1 == height) {
                (0, _) => (&below[..width], &below[..width]),
                (_, true) => {
                    let up = &above[(y - 1) * width..];
                    (up, up)
                }
                (_, false) => (&above[(y - 1) * width..], &below[..width]),
            };
            for ((value, &left), &right) in row.iter_mut().zip(up).zip(down) {
                *value = W::lift(step, *value, left, right);
            }
        }
    }
}

/// Copy a subband into its interleaved positions of the level being built.
fn interleave<T: Copy>(
    out: &mut [T],
    (x0, y0, width): (i32, i32, usize),
    band: &BandGeometry,
    samples: &[T],
) {
    let (odd_x, odd_y) = match band.orientation {
        Orientation::Ll => (0, 0),
        Orientation::Hl => (1, 0),
        Orientation::Lh => (0, 1),
        Orientation::Hh => (1, 1),
    };
    if band.is_empty() {
        return;
    }
    let first_x = (2 * band.x0 + odd_x - x0) as usize;
    let first_y = (2 * band.y0 + odd_y - y0) as usize;
    for (row, line) in samples.chunks_exact(band.width()).enumerate() {
        let start = (first_y + 2 * row) * width + first_x;
        for (slot, &value) in out[start..].iter_mut().step_by(2).zip(line) {
            *slot = value;
        }
    }
}

fn check_len<T>(band: &BandGeometry, samples: &[T]) -> Result<(), Error> {
    if samples.len() != band.width() * band.height() {
        return Err(j2k_error("subband data length does not match geometry"));
    }
    Ok(())
}

fn inverse<W: Kernel>(
    component: &ComponentGeometry,
    levels: Vec<Vec<Vec<W::Sample>>>,
) -> Result<Plane<W::Sample>, Error> {
    if levels.len() != component.resolutions.len() {
        return Err(j2k_error("resolution band table length mismatch"));
    }
    // `low` always holds the LL band of the next level.
    let mut low: Vec<W::Sample> = Vec::new();
    for (level, (resolution, mut bands)) in component.resolutions.iter().zip(levels).enumerate() {
        if bands.len() != resolution.bands.len() {
            return Err(j2k_error("resolution has an unexpected number of subbands"));
        }
        for (band, samples) in resolution.bands.iter().zip(&bands) {
            check_len(band, samples)?;
        }
        if level == 0 {
            low = std::mem::take(&mut bands[0]);
            continue;
        }
        let previous = &component.resolutions[level - 1];
        let width = (resolution.x1 - resolution.x0).max(0) as usize;
        let height = (resolution.y1 - resolution.y0).max(0) as usize;
        if width == 0 || height == 0 {
            low = Vec::new();
            continue;
        }
        let mut data = vec![W::Sample::default(); width * height];
        let layout = (resolution.x0, resolution.y0, width);
        let low_band = BandGeometry {
            orientation: Orientation::Ll,
            x0: previous.x0,
            y0: previous.y0,
            x1: previous.x1,
            y1: previous.y1,
            ..resolution.bands[0].clone()
        };
        check_len(&low_band, &low)?;
        interleave(&mut data, layout, &low_band, &low);
        for (band, samples) in resolution.bands.iter().zip(&bands) {
            interleave(&mut data, layout, band, samples);
        }
        let parity_x = resolution.x0.rem_euclid(2) as usize;
        let parity_y = resolution.y0.rem_euclid(2) as usize;
        for row in data.chunks_exact_mut(width) {
            synthesize_line::<W>(row, parity_x);
        }
        synthesize_columns::<W>(&mut data, width, height, parity_y);
        low = data;
    }
    Ok(Plane {
        width: (component.x1 - component.x0).max(0) as usize,
        height: (component.y1 - component.y0).max(0) as usize,
        data: low,
    })
}

pub(crate) fn inverse_5_3(
    component: &ComponentGeometry,
    levels: Vec<Vec<Vec<i32>>>,
) -> Result<Plane<i32>, Error> {
    inverse::<Reversible53>(component, levels)
}

pub(crate) fn inverse_9_7(
    component: &ComponentGeometry,
    levels: Vec<Vec<Vec<f32>>>,
) -> Result<Plane<f32>, Error> {
    inverse::<Irreversible97>(component, levels)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whole-sample symmetric extension by explicit reflection.
    fn at(line: &[f64], index: i64) -> f64 {
        let last = line.len() as i64 - 1;
        let mut index = index;
        while index < 0 || index > last {
            index = if index < 0 { -index } else { 2 * last - index };
        }
        line[index as usize]
    }

    /// Forward transform of T.800 F.4.8, written from the equations in
    /// floating point and independent from the kernels under test.
    fn forward(line: &[f64], parity: usize, reversible: bool) -> Vec<f64> {
        if line.len() == 1 {
            return vec![if parity == 1 { 2.0 * line[0] } else { line[0] }];
        }
        let mut out = line.to_vec();
        let mut update = |odd: bool, f: &dyn Fn(f64, f64) -> f64| {
            let source = out.clone();
            for index in 0..source.len() {
                if ((index + parity) % 2 == 1) == odd {
                    let i = index as i64;
                    out[index] = f(source[index], at(&source, i - 1) + at(&source, i + 1));
                }
            }
        };
        if reversible {
            update(true, &|v, sum| v - (sum / 2.0).floor());
            update(false, &|v, sum| v + ((sum + 2.0) / 4.0).floor());
            return out;
        }
        update(true, &|v, sum| v - 1.586_134_342_059_924 * sum);
        update(false, &|v, sum| v - 0.052_980_118_572_961 * sum);
        update(true, &|v, sum| v + 0.882_911_075_530_934 * sum);
        update(false, &|v, sum| v + 0.443_506_852_043_971 * sum);
        let k = 1.230_174_104_914_001;
        for (index, value) in out.iter_mut().enumerate() {
            *value *= if (index + parity) % 2 == 1 {
                k
            } else {
                1.0 / k
            };
        }
        out
    }

    fn line(len: usize, seed: usize) -> Vec<f64> {
        (0..len)
            .map(|i| ((i * 7919 + seed * 104_729 + 13) % 4001) as f64 - 2000.0)
            .collect()
    }

    #[test]
    fn inverse_undoes_the_forward_transform_for_every_parity_and_length() {
        for parity in 0..2 {
            for len in 1..=17 {
                let source = line(len, parity);
                let mut exact: Vec<i32> = forward(&source, parity, true)
                    .into_iter()
                    .map(|v| v as i32)
                    .collect();
                let mut columns = exact.clone();
                synthesize_line::<Reversible53>(&mut exact, parity);
                synthesize_columns::<Reversible53>(&mut columns, 1, len, parity);
                let expected: Vec<i32> = source.iter().map(|&v| v as i32).collect();
                assert_eq!(exact, expected, "5/3 parity={parity} len={len}");
                assert_eq!(columns, expected, "5/3 columns parity={parity} len={len}");

                let mut close: Vec<f32> = forward(&source, parity, false)
                    .into_iter()
                    .map(|v| v as f32)
                    .collect();
                let mut columns = close.clone();
                synthesize_line::<Irreversible97>(&mut close, parity);
                synthesize_columns::<Irreversible97>(&mut columns, 1, len, parity);
                for ((got, column), want) in close.iter().zip(&columns).zip(&source) {
                    assert!(
                        (f64::from(*got) - want).abs() < 0.01,
                        "9/7 parity={parity} len={len}: {got} != {want}"
                    );
                    assert_eq!(got, column, "9/7 columns parity={parity} len={len}");
                }
            }
        }
    }
}
