//! Whether the slices of a series fill a block that can be cut in other
//! directions, and where each one goes in it.

use std::collections::BTreeSet;

use crate::doctor::Grid;
use crate::volume::assign_axes;

use super::series::{Role, SeriesDraft};
use super::stacks::{Distance, Stack, distances};
use super::views::OF_SLICES;

/// With fewer slices than this, a cut across them is a few stripes.
const MIN_LAYERS: usize = 8;
/// No side of a cut may be larger.
const MAX_SIDE: usize = 4096;
/// With more than this part of the slices missing, it is not offered.
const MOST_MISSING: f64 = 0.1;
/// How far a slice may be from its place in the grid, as a part of the distance
/// between two.
const OUT_OF_PLACE: f64 = 0.1;

/// `None` if any slice has a doubtful place: a cut across them would show a
/// body that is not that of the patient. `open` are the slices that open, as
/// positions in the stack.
pub(super) fn grid(draft: &SeriesDraft, stack: &Stack, open: &[usize]) -> Option<Grid> {
    let volume = stack.volume.as_ref()?;
    let fits = OF_SLICES.contains(&draft.modality.as_str())
        && stack.role == Role::Volume
        && volume.has_geometry
        && !volume.color
        && volume.z_positions_mm.len() == stack.slices.len()
        && open.len() >= MIN_LAYERS;
    if !fits {
        return None;
    }
    let details = |slice: &usize| &draft.parsed[stack.slices[*slice].0].image.details;
    // Two points of reference may be anywhere from each other.
    let references: BTreeSet<Option<&str>> = open
        .iter()
        .map(|slice| details(slice).frame_of_reference_uid.as_deref())
        .collect();
    if references.len() != 1 {
        return None;
    }

    let mut layers = vec![0];
    for distance in distances(volume) {
        let Distance::Whole(missing) = distance else {
            return None;
        };
        layers.push(layers.last()? + missing + 1);
    }
    let last = *layers.last()?;
    if layers.len() != stack.slices.len() || last == 0 {
        return None;
    }
    let from = &volume.z_positions_mm;
    // From end to end, so that small differences do not add up.
    let step_mm = (from.last()? - from[0]) / last as f64;
    let in_place = layers.iter().zip(from).all(|(&layer, mm)| {
        (mm - from[0] - layer as f64 * step_mm).abs() <= OUT_OF_PLACE * step_mm
    });
    // Those at the ends that do not open leave nothing to be seen there.
    let (first, last) = (layers[*open.first()?], layers[*open.last()?]);
    let depth = last - first + 1;
    let missing = depth.checked_sub(open.len())?;
    if !in_place || missing as f64 > depth as f64 * MOST_MISSING {
        return None;
    }

    let [_, row_mm, col_mm] = volume.spacing_mm;
    // A tilted scanner moves each slice a little further than the one before.
    let shift = |slice: usize| match &volume.gantry_tilt {
        Some(tilt) => {
            let [across, down] = tilt.slice_drift_mm[slice];
            [across / col_mm, down / row_mm].map(|pixels| pixels.round() as i64)
        }
        None => [0, 0],
    };
    let shifts: Vec<[i64; 2]> = open.iter().map(|&slice| shift(slice)).collect();
    let least = |axis: usize| shifts.iter().map(|shift| shift[axis]).min();
    let most = |axis: usize| shifts.iter().map(|shift| shift[axis]).max();
    let least = [least(0)?, least(1)?];
    let wider = [most(0)? - least[0], most(1)? - least[1]];
    let size = [
        volume.cols.checked_add(usize::try_from(wider[0]).ok()?)?,
        volume.rows.checked_add(usize::try_from(wider[1]).ok()?)?,
        depth,
    ];
    if size.iter().any(|&side| side > MAX_SIDE) {
        return None;
    }
    let shifts: Vec<[usize; 2]> = shifts
        .iter()
        .map(|shift| [0, 1].map(|axis| (shift[axis] - least[axis]) as usize))
        .collect();

    let directions = [volume.row_dir, volume.col_dir, volume.normal];
    let mm = [col_mm, row_mm, step_mm];
    let before = [least[0] as f64, least[1] as f64, first as f64];
    let origin = std::array::from_fn(|part| {
        let along = |axis: usize| directions[axis][part] * before[axis] * mm[axis];
        volume.image_position[part] + along(0) + along(1) + along(2)
    });
    Some(Grid {
        size,
        mm,
        origin,
        directions,
        patient_axes: assign_axes(directions).patient_of_axis,
        image: [volume.cols, volume.rows],
        layers: open.iter().map(|&slice| layers[slice] - first).collect(),
        shifts,
        is_person: open.iter().all(|slice| details(slice).is_person),
    })
}
