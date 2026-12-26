//! Where images are missing in a series, or are there and do not open.

use std::collections::{BTreeMap, BTreeSet};

use crate::doctor::Gap;

use super::failures::FailedRecord;
use super::series::{Role, SeriesDraft};
use super::stacks::{Distance, Stack, distances};

/// Slices this many times further apart than the others may have one between
/// them, even if the distance is not of whole slices.
const WIDE: f64 = 1.5;

/// The numbers of the slices of a stack, and whether they go down. `None` if
/// they do not say the order.
fn numbers_in_order(draft: &SeriesDraft, stack: &Stack) -> Option<(Vec<i32>, bool)> {
    let numbers = stack.slices.iter();
    let numbers = numbers.map(|&(at, _)| draft.parsed[at].image.instance_number);
    let numbers: Vec<i32> = numbers.collect::<Option<_>>()?;
    let down = numbers.first()? > numbers.last()?;
    let ordered = match down {
        true => numbers.is_sorted_by(|a, b| a >= b),
        false => numbers.is_sorted(),
    };
    ordered.then_some((numbers, down))
}

/// Where a file with this number goes among the slices, unless another one has
/// it.
fn place_of(number: i32, numbers: &[i32], down: bool) -> Option<usize> {
    let before = |other: &i32| match down {
        true => *other > number,
        false => *other < number,
    };
    let place = numbers.partition_point(before);
    (numbers.get(place) != Some(&number)).then_some(place)
}

/// The places without an image, and how many of those that seemed to be missing
/// are among the `failed` files, which must be of this stack. `corrupt` are the
/// slices that do not open.
pub(super) fn find_gaps(
    draft: &SeriesDraft,
    stack: &Stack,
    corrupt: &BTreeSet<usize>,
    failed: &[FailedRecord],
) -> (Vec<Gap>, usize) {
    // Before which slice, how many are missing and how many do not open.
    let mut found: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
    let positions = stack
        .volume
        .as_ref()
        .filter(|volume| stack.role == Role::Volume && volume.has_geometry)
        .filter(|volume| volume.z_positions_mm.len() == stack.slices.len());
    for (before, distance) in positions.into_iter().flat_map(distances).enumerate() {
        match distance {
            Distance::Whole(0) => {}
            Distance::Whole(missing) => {
                found.insert(before + 1, (missing, 0));
            }
            Distance::Uneven(times) if times >= WIDE => {
                found.insert(before + 1, (0, 0));
            }
            Distance::Uneven(_) => {}
        }
    }
    let mut explained = 0;
    let numbers = numbers_in_order(draft, stack);
    for record in failed {
        let place = numbers
            .as_ref()
            .and_then(|(numbers, down)| place_of(record.summary.instance_number?, numbers, *down));
        let Some(place) = place else {
            continue;
        };
        let between = place > 0 && place < stack.slices.len();
        if positions.is_none() || !between {
            found.entry(place).or_default().1 += 1;
        } else if let Some((missing, unreadable)) = found.get_mut(&place) {
            // The positions say how many there is room for.
            if *missing > 0 {
                *missing -= 1;
                *unreadable += 1;
                explained += 1;
            }
        }
    }
    for &slice in corrupt {
        found.entry(slice).or_default().1 += 1;
    }
    // The slices that do not open are not in the album.
    let mut gaps: Vec<Gap> = Vec::new();
    for (place, (missing, unreadable)) in found {
        let at = place - corrupt.range(..place).count();
        match gaps.last_mut().filter(|gap| gap.at == at) {
            Some(gap) => {
                gap.missing += missing;
                gap.unreadable += unreadable;
            }
            None => gaps.push(Gap {
                at,
                missing,
                unreadable,
            }),
        }
    }
    (gaps, explained)
}
