//! Other ways to see a series than one image after another.

use crate::doctor::{Clip, Overall};

use super::series::{Role, SeriesDraft};
use super::stacks::Stack;

/// Scans made of slices: many images in one file are not a clip unless it says
/// how fast they go.
pub(super) const OF_SLICES: [&str; 4] = ["CT", "MR", "PT", "NM"];
/// With fewer slices than this there is not much of a body.
const MIN_FOR_OVERALL: usize = 10;
/// Tallest picture of a body.
const MAX_OVERALL: usize = 4096;
/// How much of an axis has to be along that of the body.
const STRAIGHT: f64 = 0.9;

/// The clips among the images that open, given as positions in the stack.
pub(super) fn clips(draft: &SeriesDraft, stack: &Stack, open: &[usize]) -> Vec<Clip> {
    if stack.has_positions() {
        return Vec::new();
    }
    let file = |slice: usize| stack.slices[slice].0;
    let mut start = 0;
    let mut clips = Vec::new();
    for images in open.chunk_by(|a, b| file(*a) == file(*b)) {
        let rate = draft.parsed[file(images[0])].image.frames_per_second;
        let moves = rate.is_some() || !OF_SLICES.contains(&draft.modality.as_str());
        if images.len() > 1 && moves {
            clips.push(Clip {
                start,
                length: images.len(),
                rate,
            });
        }
        start += images.len();
    }
    clips
}

/// How to see the whole body of a PET at once. In other scans the highest
/// value behind a point is that of a bone or of the skin.
pub(super) fn overall(draft: &SeriesDraft, stack: &Stack, open: &[usize]) -> Option<Overall> {
    let volume = stack.volume.as_ref()?;
    let spacing = volume.spacing_mm[0];
    let [right, front, feet] = [volume.row_dir[0], volume.col_dir[1], volume.normal[2]];
    let fits = draft.modality == "PT"
        && stack.role == Role::Volume
        && volume.has_geometry
        && !volume.color
        && !volume.monochrome1
        && volume.gantry_tilt.is_none()
        && volume.z_positions_mm.len() == stack.slices.len()
        && open.len() >= MIN_FOR_OVERALL
        && spacing > 0.0
        && volume.rows.max(volume.cols) <= MAX_OVERALL
        && [right, front, feet]
            .iter()
            .all(|part| part.abs() > STRAIGHT);
    if !fits {
        return None;
    }
    let height_of = |slice: &usize| volume.z_positions_mm[*slice] * feet.signum();
    let top = open.iter().map(height_of).fold(f64::MIN, f64::max);
    let rows = open.iter().map(|slice| (top - height_of(slice)) / spacing);
    let rows: Vec<usize> = rows.map(|row| row.round() as usize).collect();
    let height = rows.iter().max()? + 1;
    (height <= MAX_OVERALL).then_some(Overall {
        rows,
        height,
        row_mm: spacing,
        mirrored: [right < 0.0, front < 0.0],
        is_person: draft
            .parsed
            .iter()
            .all(|parsed| parsed.image.details.is_person),
    })
}
