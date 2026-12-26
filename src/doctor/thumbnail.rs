//! One small preview per series: a middle slice, with the window the file
//! asks for, or one taken from its own values when that shows nothing.

use std::collections::BTreeMap;

use crate::dicom::{DicomImage, Reading, read_frames};
use crate::render::{RenderedImage, encode_png};

/// A preview needs at least this difference between its dark and light
/// parts, in grey levels, to show anything.
const MIN_CONTRAST: u8 = 12;

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let bytes = [0, 1, 2].map(|at| u32::from(chunk.get(at).copied().unwrap_or(0)));
        let bits = bytes[0] << 16 | bytes[1] << 8 | bytes[2];
        for position in 0..4 {
            if position <= chunk.len() {
                out.push(TABLE[(bits >> (18 - 6 * position) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Slices worth trying, best first: the middle, then further and further out.
pub(crate) fn slices_to_try(count: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for (part, of) in [(1, 2), (1, 3), (2, 3), (1, 6), (5, 6)] {
        let index = (count * part / of).min(count.saturating_sub(1));
        if count > 0 && !out.contains(&index) {
            out.push(index);
        }
    }
    out
}

/// Mean of each block of source pixels, on a grid with square pixels.
struct Shrunk {
    width: usize,
    height: usize,
    /// One plane for grey, three for colour.
    planes: Vec<Vec<f64>>,
}

fn shrink(image: &DicomImage, frame: usize, samples: &[u16], max_side: usize) -> Option<Shrunk> {
    let (rows, cols) = (image.rows, image.cols);
    let channels = if image.is_color() { 3 } else { 1 };
    if rows == 0 || cols == 0 || samples.len() != rows * cols * channels {
        return None;
    }
    let metadata = image.frame_metadata.get(frame);
    let (slope, intercept) = metadata.map_or((1.0, 0.0), |frame| {
        (frame.rescale_slope, frame.rescale_intercept)
    });
    let [row_mm, col_mm] = metadata
        .filter(|_| image.has_geometry)
        .map_or([1.0, 1.0], |frame| frame.pixel_spacing_mm);
    let (width_mm, height_mm) = (cols as f64 * col_mm, rows as f64 * row_mm);
    // Never enlarge, and keep absurd spacings from giving empty previews.
    let scale = (max_side as f64 / width_mm.max(height_mm)).min(1.0 / col_mm.min(row_mm));
    let side = |mm: f64| ((mm * scale).round() as usize).clamp(1, max_side);
    let (width, height) = (side(width_mm), side(height_mm));
    let signed = image.pixel_representation == 1 && channels == 1;
    let value = |index: usize| {
        let raw = samples[index];
        let raw = if signed {
            f64::from(raw as i16)
        } else {
            f64::from(raw)
        };
        if channels == 1 {
            raw * slope + intercept
        } else {
            f64::from(image.color_byte(raw as i32))
        }
    };
    let span = |at: usize, out: usize, source: usize| {
        let start = at * source / out;
        start..((at + 1) * source / out).max(start + 1)
    };
    let planes = (0..channels)
        .map(|channel| {
            let mut plane = Vec::with_capacity(width * height);
            for y in 0..height {
                for x in 0..width {
                    let (block_rows, block_cols) = (span(y, height, rows), span(x, width, cols));
                    let n = block_rows.len() * block_cols.len();
                    let sum: f64 = block_rows
                        .flat_map(|row| block_cols.clone().map(move |col| row * cols + col))
                        .map(|pixel| value(pixel * channels + channel))
                        .sum();
                    plane.push(sum / n as f64);
                }
            }
            plane
        })
        .collect();
    Some(Shrunk {
        width,
        height,
        planes,
    })
}

fn percentile(sorted: &[f64], part: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * part).round() as usize]
}

/// Difference between the lightest and darkest 2 %.
fn contrast(pixels: &[u8]) -> u8 {
    let mut sorted = pixels.to_vec();
    sorted.sort_unstable();
    let last = sorted.len() - 1;
    sorted[last - last / 50] - sorted[last / 50]
}

fn window(plane: &[f64], low: f64, high: f64, inverted: bool) -> Vec<u8> {
    let width = (high - low).max(f64::MIN_POSITIVE);
    plane
        .iter()
        .map(|value| {
            let level = ((value - low) / width * 255.0).clamp(0.0, 255.0) as u8;
            if inverted { 255 - level } else { level }
        })
        .collect()
}

/// The lowest and highest value to tell apart: those the file asks for, or
/// those of the image if they show nothing.
fn grey_window(image: &DicomImage, frame: usize, plane: &[f64]) -> Option<(f64, f64)> {
    let shows = |&(low, high): &(f64, f64)| {
        high > low && contrast(&window(plane, low, high, false)) >= MIN_CONTRAST
    };
    let metadata = image.frame_metadata.get(frame);
    let asked = metadata.and_then(|frame| Some((frame.window_center?, frame.window_width?)));
    let asked = asked
        .filter(|(center, width)| center.is_finite() && width.is_finite() && *width >= 1.0)
        .map(|(center, width)| (center - width / 2.0, center + width / 2.0))
        .filter(shows);
    if asked.is_some() {
        return asked;
    }
    let mut sorted: Vec<f64> = plane.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_unstable_by(f64::total_cmp);
    let trimmed = (percentile(&sorted, 0.01), percentile(&sorted, 0.99));
    let full = (sorted[0], sorted[sorted.len() - 1]);
    [trimmed, full].into_iter().find(shows)
}

/// The same for the viewer, which shows an image even if it is all equal.
pub(crate) fn window_of(image: &DicomImage, frame: usize, samples: &[u16]) -> (f64, f64) {
    let shrunk = shrink(image, frame, samples, 240);
    match shrunk.as_ref().map(|shrunk| shrunk.planes.as_slice()) {
        Some([grey]) => grey_window(image, frame, grey).unwrap_or_else(|| {
            let value = grey.iter().copied().find(|value| value.is_finite());
            let value = value.unwrap_or(0.0);
            (value - 0.5, value + 0.5)
        }),
        _ => (0.0, 255.0),
    }
}

fn render(image: &DicomImage, frame: usize, samples: &[u16], max_side: usize) -> Option<Vec<u8>> {
    let shrunk = shrink(image, frame, samples, max_side)?;
    let pixels = match shrunk.planes.as_slice() {
        [grey] => {
            let (low, high) = grey_window(image, frame, grey)?;
            window(grey, low, high, image.monochrome1)
        }
        planes => {
            let pixels: Vec<u8> = (0..shrunk.width * shrunk.height)
                .flat_map(|pixel| planes.iter().map(move |plane| plane[pixel].round() as u8))
                .collect();
            (contrast(&pixels) >= MIN_CONTRAST).then_some(pixels)?
        }
    };
    encode_png(&RenderedImage {
        width: shrunk.width,
        height: shrunk.height,
        pixels,
    })
    .ok()
}

/// Those of `frames` that show something, as PNG data URIs. The file is read
/// only once.
pub(crate) fn previews_of(
    file: &[u8],
    frames: &[usize],
    max_side: usize,
) -> BTreeMap<usize, String> {
    let mut found = BTreeMap::new();
    for reading in Reading::ALL {
        let read = read_frames(file, frames, reading, |image, frame, samples| {
            let png = samples
                .ok()
                .and_then(|samples| render(image, frame, &samples, max_side));
            if let Some(png) = png {
                let uri = format!("data:image/png;base64,{}", base64_encode(&png));
                found.insert(frame, uri);
            }
            Ok(())
        });
        if read.is_ok() || !found.is_empty() {
            break;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_examples() {
        for (input, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(input.as_bytes()), expected);
        }
    }

    #[test]
    fn the_middle_slice_comes_first() {
        assert_eq!(slices_to_try(300), [150, 100, 200, 50, 250]);
        assert_eq!(slices_to_try(1), [0]);
        assert_eq!(slices_to_try(2), [1, 0]);
        assert!(slices_to_try(0).is_empty());
    }
}
