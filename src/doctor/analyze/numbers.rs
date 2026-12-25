//! Images that may be missing, by the numbers of the others.
//!
//! Slices with a position say by themselves whether one is missing. The
//! numbers are for the rest: radiographs, whole phases, and every other slice.
//! They are only a hint, as hospitals discard images and number them as they
//! like.

use std::collections::{BTreeMap, BTreeSet};

use crate::doctor::text::{join, sentence};
use crate::doctor::{Issue, Language, Severity};

/// Machines that count in larger steps do not count images.
const MAX_STEP: i64 = 10;
/// Fewer images than this do not show in what steps they are numbered.
const MIN_FOR_STEP: usize = 4;
/// With more missing numbers than this for each image, they are not a count.
const MAX_MISSING_PER_IMAGE: usize = 10;
const MAX_LISTED: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Numbering {
    /// How many are missing, and the first and last of every hole.
    Missing(usize, Vec<(i64, i64)>),
    /// 1, 3, 5... or 4, 8, 12...
    Every(i64),
}

fn greatest_common_divisor(a: i64, b: i64) -> i64 {
    if b == 0 {
        a
    } else {
        greatest_common_divisor(b, a % b)
    }
}

/// `elsewhere` are the numbers of other series that share the count;
/// `neighbours`, pairs of numbers whose slices touch.
pub(super) fn check_numbers(
    present: &BTreeSet<i32>,
    elsewhere: &BTreeSet<i32>,
    neighbours: &BTreeSet<(i32, i32)>,
) -> Option<Numbering> {
    let numbers: Vec<i32> = present.iter().copied().collect();
    let distance = |a: i32, b: i32| i64::from(b) - i64::from(a);
    let step = if numbers.len() < MIN_FOR_STEP {
        1
    } else {
        numbers.windows(2).fold(0, |step, pair| {
            greatest_common_divisor(step, distance(pair[0], pair[1]))
        })
    };
    if step > MAX_STEP {
        return None;
    }
    let mut total = 0usize;
    let mut holes = Vec::new();
    for pair in numbers.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let missing = usize::try_from(distance(a, b) / step - 1).unwrap_or(usize::MAX);
        // In-phase images from 1 and out-of-phase ones from 1001, for example.
        let new_block = missing > numbers.len() && matches!(b.rem_euclid(100), 0 | 1);
        if missing == 0
            || new_block
            || neighbours.contains(&(a, b))
            || elsewhere.range(a..b).take(missing).count() >= missing
        {
            continue;
        }
        total = total.saturating_add(missing);
        holes.push((i64::from(a) + step, i64::from(b) - step));
    }
    if !holes.is_empty() {
        let plausible = total <= numbers.len() * MAX_MISSING_PER_IMAGE;
        return plausible.then_some(Numbering::Missing(total, holes));
    }
    let (first, last) = (*numbers.first()?, *numbers.last()?);
    let between = usize::try_from(distance(first, last) + 1).unwrap_or(usize::MAX) - numbers.len();
    (step > 1 && elsewhere.range(first..last).take(between).count() < between)
        .then_some(Numbering::Every(step))
}

/// Numbers of the images of every series, even of those that do not open.
#[derive(Debug, Default)]
pub(super) struct SeriesNumbers(BTreeMap<String, BTreeSet<i32>>);

impl SeriesNumbers {
    pub(super) fn add(&mut self, series_uid: &str, number: Option<i32>) {
        if let Some(number) = number {
            let known = self.0.entry(series_uid.to_string()).or_default();
            known.insert(number);
        }
    }

    pub(super) fn of(&self, series_uid: &str) -> BTreeSet<i32> {
        self.0.get(series_uid).cloned().unwrap_or_default()
    }

    /// Numbers of the other series that share the count with this one: those
    /// without a number in common.
    pub(super) fn sharing_count_with(&self, series_uid: &str) -> BTreeSet<i32> {
        let own = self.of(series_uid);
        self.0
            .iter()
            .filter(|(uid, numbers)| *uid != series_uid && numbers.is_disjoint(&own))
            .flat_map(|(_, numbers)| numbers)
            .copied()
            .collect()
    }
}

fn hole_label(&(first, last): &(i64, i64)) -> String {
    if first == last {
        first.to_string()
    } else {
        format!("{first}-{last}")
    }
}

/// `contiguous` when the slices touch, so none seems to be missing between
/// them.
pub(super) fn numbering_issue(
    lang: Language,
    numbering: &Numbering,
    minor: bool,
    contiguous: bool,
) -> Issue {
    const CODE: &str = "numbering_gaps";
    let severity = if minor || (contiguous && matches!(numbering, Numbering::Every(_))) {
        Severity::Info
    } else {
        Severity::Notice
    };
    match numbering {
        Numbering::Missing(count, holes) => {
            let mut list: Vec<String> = holes.iter().take(MAX_LISTED).map(hole_label).collect();
            if holes.len() > MAX_LISTED {
                list.push(lang.pick("otros", "others").to_string());
            }
            let message = sentence(
                lang,
                *count,
                (
                    "Por la numeración, puede que falte 1 imagen (número {list}), o que el hospital la descartara.",
                    "Por la numeración, puede que falten {} imágenes (números {list}), o que el hospital las descartara.",
                ),
                (
                    "Going by the numbers, 1 image may be missing (number {list}), or the hospital may have discarded it.",
                    "Going by the numbers, {} images may be missing (numbers {list}), or the hospital may have discarded them.",
                ),
            )
            .replace("{list}", &join(lang, &list));
            Issue::counted(CODE, severity, *count, message)
        }
        Numbering::Every(step) => {
            let message = match (lang, contiguous) {
                (Language::Es, false) => format!(
                    "Las imágenes están numeradas de {step} en {step}: puede que falten las de en medio, o que la máquina las numerara así."
                ),
                (Language::Es, true) => format!(
                    "Las imágenes están numeradas de {step} en {step}, pero no quedan huecos entre los cortes; suele ser normal."
                ),
                (Language::En, false) => format!(
                    "The images are numbered in steps of {step}: those in between may be missing, or the machine may have numbered them so."
                ),
                (Language::En, true) => format!(
                    "The images are numbered in steps of {step}, but there are no gaps between slices; this is usually normal."
                ),
            };
            Issue::new(CODE, severity, message)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(present: &[i32], elsewhere: &[i32], neighbours: &[(i32, i32)]) -> Option<Numbering> {
        check_numbers(
            &present.iter().copied().collect(),
            &elsewhere.iter().copied().collect(),
            &neighbours.iter().copied().collect(),
        )
    }

    #[test]
    fn holes_are_found_and_explained() {
        for (present, elsewhere, neighbours, expected) in [
            (&[][..], &[][..], &[][..], None),
            (&[7], &[], &[], None),
            (&[1, 2, 3], &[], &[], None),
            (&[1, 3], &[], &[], Some(Numbering::Missing(1, vec![(2, 2)]))),
            (
                &[1, 2, 5, 9],
                &[],
                &[(2, 5)],
                Some(Numbering::Missing(3, vec![(6, 8)])),
            ),
            (&[1, 2, 5], &[3, 4], &[], None),
            (
                &[1, 2, 5],
                &[3],
                &[],
                Some(Numbering::Missing(2, vec![(3, 4)])),
            ),
            (&[1, 3, 5, 7], &[], &[], Some(Numbering::Every(2))),
            (&[1, 3, 5, 7], &[2, 4, 6], &[], None),
            (
                &[4, 8, 12, 24],
                &[],
                &[],
                Some(Numbering::Missing(2, vec![(16, 20)])),
            ),
            (&[1, 2, 1001, 1002], &[], &[], None),
            (&[100, 200, 300, 400], &[], &[], None),
            (&[3, 50_000, 123_456], &[], &[], None),
            (&[i32::MIN, 0, i32::MAX], &[], &[], None),
        ] {
            assert_eq!(
                check(present, elsewhere, neighbours),
                expected,
                "{present:?}"
            );
        }
    }
}
