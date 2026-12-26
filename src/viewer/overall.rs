//! The whole body at once: the highest value behind each point, seen from the
//! front and from the side. One slice of a PET tells little without it.

use serde_json::json;

use crate::dicom::DicomImage;
use crate::doctor::{Overall, Unit};

use super::images::{SUV_WINDOW, begin};
use super::sides::OVERALL;

/// Of the points of a body, those lighter than this part of them are white. A
/// few places, as the bladder, are much brighter than the rest.
const NOT_WHITE: f64 = 0.99;

/// The highest values of a slice, along its columns and along its rows.
pub(super) struct Highest {
    values: [Vec<f64>; 2],
    /// Between two columns and between two rows.
    mm: [f64; 2],
}

fn highest(image: &DicomImage, frame: usize, samples: &[u16]) -> Option<Highest> {
    let metadata = image.frame_metadata.get(frame)?;
    let signed = image.pixel_representation == 1;
    let mut values = [vec![f64::MIN; image.cols], vec![f64::MIN; image.rows]];
    if samples.len() != image.cols * image.rows {
        return None;
    }
    for (row, line) in samples.chunks_exact(image.cols).enumerate() {
        for (col, &sample) in line.iter().enumerate() {
            let stored = match signed {
                true => f64::from(sample as i16),
                false => f64::from(sample),
            };
            let value = stored * metadata.rescale_slope + metadata.rescale_intercept;
            values[0][col] = values[0][col].max(value);
            values[1][row] = values[1][row].max(value);
        }
    }
    let [row_mm, col_mm] = image.pixel_shape(frame);
    Some(Highest {
        values,
        mm: [col_mm, row_mm],
    })
}

/// What is made of a slice when it is read.
type Work<'a> = &'a dyn Fn(&DicomImage, usize, &[u16]) -> Option<Highest>;

/// As the page draws them. `read` gives a slice to what makes something of it,
/// one after another: all of them together may not fit in memory.
pub(super) fn pictures(
    overall: &Overall,
    unit: Unit,
    mut read: impl FnMut(usize, Work<'_>) -> Option<Option<Highest>>,
) -> Option<[Vec<u8>; 2]> {
    let mut lines = Vec::new();
    for slice in 0..overall.rows.len() {
        lines.push(read(slice, &highest)??);
    }
    let picture = |view: usize| picture(overall, unit, &lines, view);
    Some([picture(0)?, picture(1)?])
}

fn picture(overall: &Overall, unit: Unit, lines: &[Highest], view: usize) -> Option<Vec<u8>> {
    let width = lines.first()?.values[view].len();
    if lines.iter().any(|line| line.values[view].len() != width) {
        return None;
    }
    // Where a slice is missing, nothing is seen.
    let mut values = vec![0.0; width * overall.height];
    for (line, &row) in lines.iter().zip(&overall.rows) {
        let place = &mut values[row * width..][..width];
        place.copy_from_slice(&line.values[view]);
        if overall.mirrored[view] {
            place.reverse();
        }
    }
    let mut sorted = values.clone();
    sorted.sort_unstable_by(f64::total_cmp);
    let (low, high) = (sorted[0].min(0.0), *sorted.last()?);
    let white = sorted[((sorted.len() - 1) as f64 * NOT_WHITE) as usize];
    let white = if white > 0.0 { white } else { high.max(1.0) };
    let white = match unit {
        Unit::Suv(_) => SUV_WINDOW.1,
        _ => white * unit.factor(),
    };
    let step = match (high - low) / f64::from(u16::MAX) {
        step if step > 0.0 && step.is_finite() => step,
        _ => 1.0,
    };
    // As `encode` in `images.rs`: grey, not to be measured.
    let head = [
        width as f64,
        overall.height as f64,
        1.0,
        0.0,
        step * unit.factor(),
        low * unit.factor(),
        0.0,
        0.0,
        white,
        overall.row_mm,
        lines[0].mm[view],
        0.0,
    ];
    let sides = overall.is_person.then_some(OVERALL[view]);
    let more = json!({ "unit": unit.name(), "sides": sides });
    let samples = values
        .iter()
        .map(|value| ((value - low) / step).round() as u16);
    let mut out = begin(&head, &more, 2 * values.len());
    out.extend(samples.flat_map(u16::to_le_bytes));
    Some(out)
}
