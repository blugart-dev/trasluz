//! From the components of a frame to the pixels of the image.
//!
//! Based in part on the work of the Independent JPEG Group: see its notice in
//! `THIRD-PARTY-LICENSES.txt`.

use super::super::JpegInfo;
use super::Plane;
use super::headers::{Component, FrameHeader};
use crate::dicom::rle::decode_sample;

/// A row of a component at twice its width: each new sample is three parts of
/// the nearest one and one part of the next nearest. The values of `row` are
/// `scale / 4` times the samples, and `round` is what is added before dividing
/// in the left and in the right half of each.
fn double_row(row: &[u32], scale: u32, round: [u32; 2], out: &mut Vec<u8>) {
    let last = row.len() - 1;
    for (x, &here) in row.iter().enumerate() {
        let before = if x == 0 { here } else { row[x - 1] };
        let after = if x == last { here } else { row[x + 1] };
        out.push(((here * 3 + before + round[0]) / scale) as u8);
        out.push(((here * 3 + after + round[1]) / scale) as u8);
    }
}

/// A component in the size of the image.
fn enlarge(plane: &Plane, frame: &FrameHeader, component: &Component) -> Vec<u8> {
    let (width, height) = frame.size(component);
    let across = frame.max_sampling.0 / component.sampling.0;
    let down = frame.max_sampling.1 / component.sampling.1;
    let row = |y: usize| &plane.samples[y * plane.stride..][..width];
    // The row that has a part in row `y` of the image besides the nearest.
    let nearest = |y: usize| {
        let here = y / 2;
        let other = if y.is_multiple_of(2) {
            here.saturating_sub(1)
        } else {
            (here + 1).min(height - 1)
        };
        (here, other)
    };
    let mut out = Vec::with_capacity(frame.width * frame.height);
    let mut line: Vec<u8> = Vec::new();
    let mut sums: Vec<u32> = Vec::new();
    for y in 0..frame.height {
        line.clear();
        sums.clear();
        match (across, down) {
            (1, 1) => line.extend(row(y).iter().map(|&value| value as u8)),
            // libjpeg does not smooth components this narrow.
            (2, 1) if width > 2 => {
                sums.extend(row(y).iter().map(|&value| u32::from(value)));
                double_row(&sums, 4, [1, 2], &mut line);
            }
            (2, 2) if width > 2 => {
                let (here, other) = nearest(y);
                sums.extend(
                    row(here)
                        .iter()
                        .zip(row(other))
                        .map(|(&here, &other)| u32::from(here) * 3 + u32::from(other)),
                );
                double_row(&sums, 16, [8, 7], &mut line);
            }
            (1, 2) => {
                let (here, other) = nearest(y);
                let round = if y.is_multiple_of(2) { 1 } else { 2 };
                line.extend(row(here).iter().zip(row(other)).map(|(&here, &other)| {
                    ((u32::from(here) * 3 + u32::from(other) + round) / 4) as u8
                }));
            }
            _ => {
                for &value in row(y / down) {
                    line.extend(std::iter::repeat_n(value as u8, across));
                }
            }
        }
        out.extend_from_slice(&line[..frame.width]);
    }
    out
}

/// YCbCr to RGB with the fixed-point constants of libjpeg.
fn ycc_to_rgb([y, cb, cr]: [u8; 3]) -> [u8; 3] {
    const HALF: i32 = 1 << 15;
    let y = i32::from(y);
    let (cb, cr) = (i32::from(cb) - 128, i32::from(cr) - 128);
    [
        y + ((91_881 * cr + HALF) >> 16),
        y + ((-22_554 * cb - 46_802 * cr + HALF) >> 16),
        y + ((116_130 * cb + HALF) >> 16),
    ]
    .map(|value| value.clamp(0, 255) as u8)
}

/// What the markers of a stream say of its colours.
#[derive(Default)]
pub(super) struct ColorMarkers {
    jfif: bool,
    /// The transform of the Adobe marker.
    adobe: Option<u8>,
}

impl ColorMarkers {
    pub(super) fn read(&mut self, marker: u8, payload: &[u8]) {
        if marker == 0xE0 && payload.starts_with(b"JFIF\0") {
            self.jfif = true;
        } else if marker == 0xEE && payload.len() >= 12 && payload.starts_with(b"Adobe") {
            self.adobe = Some(payload[11]);
        }
    }

    /// Whether the components are YCbCr. Many files are wrong about it, or
    /// were compressed by a program that changed the colours and not the
    /// header, so the stream comes first.
    fn is_ycc(&self, frame: &FrameHeader, header_says: bool) -> bool {
        if self.jfif {
            return true;
        }
        match self.adobe {
            Some(0) => return false,
            Some(1) => return true,
            _ => {}
        }
        let ids: Vec<u8> = frame.components.iter().map(|part| part.id).collect();
        if ids == *b"RGB" {
            return false;
        }
        // Nobody takes detail away from red, green or blue.
        header_says
            || frame
                .components
                .iter()
                .any(|part| part.sampling != frame.max_sampling)
    }
}

/// The samples of the image, with those of a pixel together.
pub(super) fn finish_frame(
    frame: &FrameHeader,
    planes: &[Plane],
    colors: &ColorMarkers,
    info: &JpegInfo,
) -> Vec<i32> {
    if let ([_], [plane]) = (&frame.components[..], planes) {
        return plane
            .samples
            .chunks_exact(plane.stride)
            .take(frame.height)
            .flat_map(|row| &row[..frame.width])
            .map(|&value| decode_sample(u32::from(value), info.bits_stored, info.signed))
            .collect();
    }
    let channels: Vec<Vec<u8>> = planes
        .iter()
        .zip(&frame.components)
        .map(|(plane, component)| enlarge(plane, frame, component))
        .collect();
    let is_ycc = colors.is_ycc(frame, info.ybr);
    let mut out = Vec::with_capacity(frame.width * frame.height * 3);
    for ((&a, &b), &c) in channels[0].iter().zip(&channels[1]).zip(&channels[2]) {
        let pixel = [a, b, c];
        let pixel = if is_ycc { ycc_to_rgb(pixel) } else { pixel };
        out.extend(pixel.map(i32::from));
    }
    out
}
