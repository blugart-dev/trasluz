//! The same image in several files: a series copied twice, once as it was and
//! once compressed, or with its positions rounded.

use std::collections::{BTreeSet, HashMap};

use crate::dicom::DicomImage;

use super::candidates::candidate_features;
use super::geometry::{dot, spacing_close, validated_orientation};
use super::{DUPLICATE_EPS, ORIENTATION_EPS, SliceCandidate};

/// What copies of an image have in common, however they are written.
#[derive(PartialEq, Eq, Hash)]
enum Mark<'a> {
    Object(&'a str, &'a str),
    /// Its number and the exact place, for copies with new identifiers.
    Place(&'a str, i32, [u64; 3]),
}

/// Images that may be the same one stored in different ways: only their
/// decoded pixels can say it. Those that are equal as they are stored are not
/// among them, nor those that are alone, so there are hardly ever any.
pub(crate) fn possible_copies<'a>(images: impl IntoIterator<Item = &'a DicomImage>) -> Vec<usize> {
    let images: Vec<&DicomImage> = images.into_iter().collect();
    let mut marked: HashMap<Mark<'_>, Vec<usize>> = HashMap::new();
    for (at, image) in images.iter().enumerate() {
        let series = image.series_uid.as_str();
        if let Some(uid) = &image.details.sop_instance_uid {
            let mark = Mark::Object(series, uid);
            marked.entry(mark).or_default().push(at);
        }
        if let Some(number) = image.instance_number.filter(|_| image.has_geometry) {
            let place = image.image_position.map(f64::to_bits);
            let mark = Mark::Place(series, number, place);
            marked.entry(mark).or_default().push(at);
        }
    }
    let groups: Vec<(bool, Vec<usize>)> = marked
        .into_iter()
        .filter(|(_, group)| group.len() > 1)
        .map(|(mark, group)| (matches!(mark, Mark::Object(..)), group))
        .collect();
    let in_doubt = |(same_object, group): &(bool, Vec<usize>)| {
        let first = images[group[0]];
        let alike = group.iter().all(|&at| {
            let digests = &images[at].pixel_digests;
            digests.iter().all(Option::is_some) && *digests == first.pixel_digests
        });
        let several_ways = group
            .iter()
            .any(|&at| images[at].transfer_syntax != first.transfer_syntax);
        !alike && (several_ways || *same_object && first.transfer_syntax.is_compressed())
    };
    let mut wanted: BTreeSet<usize> = groups
        .iter()
        .filter(|group| in_doubt(group))
        .flat_map(|(_, group)| group.iter().copied())
        .collect();
    // Digests are only compared with others of the same kind.
    for (_, group) in &groups {
        if group.iter().any(|at| wanted.contains(at)) {
            wanted.extend(group);
        }
    }
    wanted.into_iter().collect()
}

/// Two files of one object. Frames of one file are never copies.
fn are_one_object(left: &SliceCandidate, right: &SliceCandidate, images: &[DicomImage]) -> bool {
    let uid = |candidate: &SliceCandidate| {
        let details = &images[candidate.image_index].details;
        details.sop_instance_uid.as_deref()
    };
    left.image_index != right.image_index
        && left.frame_index == right.frame_index
        && uid(left).is_some()
        && uid(left) == uid(right)
}

/// Written again, 0.954818 may be 0.954817999999999.
fn same_number(left: f64, right: f64) -> bool {
    (left - right).abs() <= 1e-9 * left.abs()
}

/// Two files that say the same time of acquisition, whenever each was written.
fn of_one_moment(left: &SliceCandidate, right: &SliceCandidate) -> bool {
    left.image_index != right.image_index
        && left.metadata.acquisition_time.is_some()
        && left.metadata.acquisition_time == right.metadata.acquisition_time
}

fn exact_duplicate_equal(
    left: &SliceCandidate,
    right: &SliceCandidate,
    images: &[DicomImage],
    renumbered: bool,
) -> bool {
    let Some(left_digest) = left.pixel_digest else {
        return false;
    };
    if right.pixel_digest != Some(left_digest) {
        return false;
    }
    if left.rows != right.rows || left.cols != right.cols || left.monochrome1 != right.monochrome1 {
        return false;
    }
    if left.instance_number != right.instance_number
        && (!renumbered || left.image_index == right.image_index)
    {
        return false;
    }
    if images[left.image_index].modality != images[right.image_index].modality {
        return false;
    }
    let lm = &left.metadata;
    let rm = &right.metadata;
    if !spacing_close(lm.pixel_spacing_mm[0], rm.pixel_spacing_mm[0])
        || !spacing_close(lm.pixel_spacing_mm[1], rm.pixel_spacing_mm[1])
        || !same_number(lm.rescale_slope, rm.rescale_slope)
        || !same_number(lm.rescale_intercept, rm.rescale_intercept)
    {
        return false;
    }
    if (0..3).any(|axis| {
        !lm.image_position[axis].is_finite()
            || !rm.image_position[axis].is_finite()
            || (lm.image_position[axis] - rm.image_position[axis]).abs() > DUPLICATE_EPS
    }) {
        return false;
    }
    let (Ok(lo), Ok(ro)) = (
        validated_orientation(&lm.image_orientation),
        validated_orientation(&rm.image_orientation),
    ) else {
        return false;
    };
    if (0..3).any(|axis| {
        (lo.row[axis] - ro.row[axis]).abs() > ORIENTATION_EPS
            || (lo.col[axis] - ro.col[axis]).abs() > ORIENTATION_EPS
    }) {
        return false;
    }
    if are_one_object(left, right, images) {
        return true;
    }
    let same_times =
        lm.acquisition_time == rm.acquisition_time && lm.content_time == rm.content_time;
    if !same_times && !(renumbered && of_one_moment(left, right)) {
        return false;
    }
    let mut left_features = candidate_features(left, images);
    let mut right_features = candidate_features(right, images);
    // The digest already incorporates dimensions; keep identity features out of
    // the comparison so they cannot mask a real difference.
    left_features.remove("dimensions");
    right_features.remove("dimensions");
    left_features == right_features
}

/// The axis of the patient along which these candidates are furthest apart.
fn widest_axis(candidates: &[SliceCandidate], group: &[usize]) -> usize {
    let width = |axis: usize| {
        let places = group
            .iter()
            .map(|&at| candidates[at].metadata.image_position[axis]);
        let (low, high) = places.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), place| {
            (low.min(place), high.max(place))
        });
        high - low
    };
    (0..3)
        .max_by(|&a, &b| width(a).total_cmp(&width(b)))
        .unwrap_or(2)
}

/// The candidates that are copies of another one, `renumbered` if also with
/// another number.
fn copies_among(
    candidates: &[SliceCandidate],
    images: &[DicomImage],
    renumbered: bool,
) -> BTreeSet<usize> {
    let mut buckets: HashMap<(u128, Option<i32>), Vec<usize>> = HashMap::new();
    for (index, candidate) in candidates.iter().enumerate() {
        if let Some(digest) = candidate.pixel_digest {
            let number = candidate.instance_number.filter(|_| !renumbered);
            buckets.entry((digest, number)).or_default().push(index);
        }
    }
    let mut removed = BTreeSet::new();
    for mut group in buckets.into_values().filter(|group| group.len() > 1) {
        let axis = widest_axis(candidates, &group);
        let place = |index: usize| candidates[index].metadata.image_position[axis];
        group.sort_by(|&a, &b| place(a).total_cmp(&place(b)).then(a.cmp(&b)));
        let mut kept: Vec<usize> = Vec::with_capacity(group.len());
        // Those before this one are too far from the next ones.
        let mut near = 0;
        for index in group {
            while near < kept.len() && place(kept[near]) < place(index) - 2.0 * DUPLICATE_EPS {
                near += 1;
            }
            let same = kept[near..].iter_mut().find(|other| {
                exact_duplicate_equal(&candidates[**other], &candidates[index], images, renumbered)
            });
            match same {
                // The first file is the one that stays.
                Some(other) if index < *other => {
                    removed.insert(std::mem::replace(other, index));
                }
                Some(_) => {
                    removed.insert(index);
                }
                None => kept.push(index),
            }
        }
    }
    removed
}

/// Without those `removed`, there is one image in each place.
fn are_apart(candidates: &[SliceCandidate], removed: &BTreeSet<usize>) -> bool {
    let mut left: Vec<usize> = (0..candidates.len())
        .filter(|index| !removed.contains(index))
        .collect();
    let axis = widest_axis(candidates, &left);
    let place = |index: usize| candidates[index].metadata.image_position;
    left.sort_by(|&a, &b| place(a)[axis].total_cmp(&place(b)[axis]));
    left.iter().enumerate().all(|(at, &one)| {
        left[at + 1..]
            .iter()
            .take_while(|&&other| place(other)[axis] - place(one)[axis] <= DUPLICATE_EPS)
            .all(|&other| {
                (0..3).any(|axis| (place(other)[axis] - place(one)[axis]).abs() > DUPLICATE_EPS)
            })
    })
}

pub(super) fn prune_exact_duplicates(
    candidates: Vec<SliceCandidate>,
    images: &[DicomImage],
) -> (Vec<SliceCandidate>, Vec<String>) {
    // Some scanners and archives send a slice again as another image. Where other
    // images differ in one place there are several moments, and those that are
    // equal, such as the blank ones, are of each of them.
    let mut removed = copies_among(&candidates, images, true);
    if !removed.is_empty() && !are_apart(&candidates, &removed) {
        removed = copies_among(&candidates, images, false);
    }
    let mut positions: Vec<f64> = removed
        .iter()
        .filter_map(|&index| {
            let metadata = &candidates[index].metadata;
            let orientation = validated_orientation(&metadata.image_orientation).ok()?;
            Some(dot(metadata.image_position, orientation.normal))
        })
        .collect();
    positions.sort_by(f64::total_cmp);
    let mut warnings: Vec<String> = positions
        .into_iter()
        .map(|position| {
            format!(
                "dropped duplicate slice at position {position:.4} mm (identical pixels and position); kept one copy"
            )
        })
        .collect();
    warnings.dedup();
    let left = candidates
        .into_iter()
        .enumerate()
        .filter_map(|(index, candidate)| (!removed.contains(&index)).then_some(candidate))
        .collect();
    (left, warnings)
}
