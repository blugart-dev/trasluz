use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use crate::dicom::DicomImage;
use crate::error::Error;

use super::candidates::{FeatureMap, arc_text, attribute_priority, candidate_features};
use super::geometry::{dot, geometry_error, spacing_close, validated_orientation};
use super::{DUPLICATE_EPS, ORIENTATION_EPS, SliceCandidate, Volume};

pub(super) fn group_is_valid_volume(candidates: &[SliceCandidate], indices: &[usize]) -> bool {
    let Some(&first_index) = indices.first() else {
        return false;
    };
    let Ok(orientation0) =
        validated_orientation(&candidates[first_index].metadata.image_orientation)
    else {
        return false;
    };
    let first_rows = candidates[first_index].rows;
    let first_cols = candidates[first_index].cols;
    let mut projections = Vec::with_capacity(indices.len());
    for &index in indices {
        if candidates[index].rows != first_rows || candidates[index].cols != first_cols {
            return false;
        }
        let metadata = &candidates[index].metadata;
        let Ok(orientation) = validated_orientation(&metadata.image_orientation) else {
            return false;
        };
        if (0..3).any(|axis| {
            (orientation.row[axis] - orientation0.row[axis]).abs() > ORIENTATION_EPS
                || (orientation.col[axis] - orientation0.col[axis]).abs() > ORIENTATION_EPS
        }) {
            return false;
        }
        if !metadata
            .image_position
            .iter()
            .all(|value| value.is_finite())
        {
            return false;
        }
        projections.push(dot(metadata.image_position, orientation0.normal));
    }
    projections.sort_by(f64::total_cmp);
    projections
        .windows(2)
        .all(|pair| pair[1] - pair[0] >= DUPLICATE_EPS)
}

pub(super) fn exact_duplicate_equal(
    left: &SliceCandidate,
    right: &SliceCandidate,
    images: &[DicomImage],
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
    if left.instance_number != right.instance_number {
        return false;
    }
    if images[left.image_index].modality != images[right.image_index].modality {
        return false;
    }
    let lm = &left.metadata;
    let rm = &right.metadata;
    if !spacing_close(lm.pixel_spacing_mm[0], rm.pixel_spacing_mm[0])
        || !spacing_close(lm.pixel_spacing_mm[1], rm.pixel_spacing_mm[1])
        || lm.rescale_slope != rm.rescale_slope
        || lm.rescale_intercept != rm.rescale_intercept
    {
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
    if (0..3).any(|axis| {
        !lm.image_position[axis].is_finite()
            || !rm.image_position[axis].is_finite()
            || (lm.image_position[axis] - rm.image_position[axis]).abs() > DUPLICATE_EPS
    }) {
        return false;
    }
    if lm.acquisition_time != rm.acquisition_time || lm.content_time != rm.content_time {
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

pub(super) fn prune_exact_duplicates(
    candidates: Vec<SliceCandidate>,
    images: &[DicomImage],
) -> (Vec<SliceCandidate>, Vec<String>) {
    if candidates.len() < 2 {
        return (candidates, Vec::new());
    }
    type BucketKey = (usize, usize, String, [u64; 6], bool);
    let mut buckets: HashMap<BucketKey, Vec<usize>> = HashMap::new();
    for (index, candidate) in candidates.iter().enumerate() {
        let metadata = &candidate.metadata;
        let key = (
            candidate.rows,
            candidate.cols,
            images[candidate.image_index].modality.clone(),
            [
                metadata.image_orientation[0].to_bits(),
                metadata.image_orientation[1].to_bits(),
                metadata.image_orientation[2].to_bits(),
                metadata.image_orientation[3].to_bits(),
                metadata.image_orientation[4].to_bits(),
                metadata.image_orientation[5].to_bits(),
            ],
            candidate.monochrome1,
        );
        buckets.entry(key).or_default().push(index);
    }
    let mut removed = BTreeSet::new();
    let mut warnings = Vec::new();
    for indices in buckets.values() {
        let Some(&first_index) = indices.first() else {
            continue;
        };
        let Ok(orientation) =
            validated_orientation(&candidates[first_index].metadata.image_orientation)
        else {
            continue;
        };
        let mut sorted: Vec<(f64, usize)> = indices
            .iter()
            .map(|&index| {
                (
                    dot(
                        candidates[index].metadata.image_position,
                        orientation.normal,
                    ),
                    index,
                )
            })
            .collect();
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let mut start = 0usize;
        while start < sorted.len() {
            let cluster_start = sorted[start].0;
            let mut end = start + 1;
            while end < sorted.len() && (sorted[end].0 - cluster_start).abs() < DUPLICATE_EPS {
                end += 1;
            }
            if end - start > 1 {
                let mut cluster: Vec<usize> =
                    sorted[start..end].iter().map(|&(_, index)| index).collect();
                cluster.sort_unstable();
                let mut digest_buckets: HashMap<u128, Vec<usize>> = HashMap::new();
                for index in cluster {
                    let Some(digest) = candidates[index].pixel_digest else {
                        continue;
                    };
                    let bucket = digest_buckets.entry(digest).or_default();
                    let duplicate = bucket.iter().copied().any(|other| {
                        exact_duplicate_equal(&candidates[other], &candidates[index], images)
                    });
                    if duplicate {
                        removed.insert(index);
                        let position = dot(
                            candidates[index].metadata.image_position,
                            orientation.normal,
                        );
                        let message = format!(
                            "dropped duplicate slice at position {position:.4} mm (identical pixels and position); kept one copy"
                        );
                        if !warnings.contains(&message) {
                            warnings.push(message);
                        }
                    } else {
                        bucket.push(index);
                    }
                }
            }
            start = end;
        }
    }
    if removed.is_empty() {
        return (candidates, warnings);
    }
    let filtered = candidates
        .into_iter()
        .enumerate()
        .filter_map(|(index, candidate)| (!removed.contains(&index)).then_some(candidate))
        .collect();
    (filtered, warnings)
}

pub(super) struct SplitPlan {
    pub(super) partitions: Vec<Vec<usize>>,
    pub(super) labels: BTreeSet<String>,
    pub(super) group_features: Vec<FeatureMap>,
}

pub(super) fn mix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

pub(super) fn value_hash(label_index: usize, value_id: u32) -> (u64, u64) {
    let base = ((label_index as u64) << 32) ^ u64::from(value_id);
    (
        mix64(base ^ 0x243f_6a88_85a3_08d3),
        mix64(base ^ 0x1319_8a2e_0370_7344),
    )
}

pub(super) fn feature_columns(
    features: &[FeatureMap],
    labels: &BTreeSet<String>,
) -> (Vec<String>, Vec<Vec<u32>>) {
    let label_names: Vec<String> = labels.iter().cloned().collect();
    let mut columns = Vec::with_capacity(label_names.len());
    for label in &label_names {
        let mut value_ids: BTreeMap<Option<&str>, u32> = BTreeMap::new();
        let mut column = Vec::with_capacity(features.len());
        for feature in features {
            let value = feature.get(label).map(Arc::as_ref);
            let next_id = value_ids.len() as u32;
            let id = *value_ids.entry(value).or_insert(next_id);
            column.push(id);
        }
        columns.push(column);
    }
    (label_names, columns)
}

pub(super) fn partition_exact_ids(
    ids: &[Vec<u32>],
    selected: &[usize],
    candidate_count: usize,
) -> Vec<Vec<usize>> {
    let mut group_indices: HashMap<Vec<u32>, usize> = HashMap::with_capacity(candidate_count);
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (candidate, key) in (0..candidate_count).map(|candidate| {
        let key: Vec<u32> = selected
            .iter()
            .map(|&label| ids[label][candidate])
            .collect();
        (candidate, key)
    }) {
        if let Some(&group) = group_indices.get(&key) {
            groups[group].push(candidate);
        } else {
            let group = groups.len();
            group_indices.insert(key, group);
            groups.push(vec![candidate]);
        }
    }
    groups
}

pub(super) fn ids_equal_excluding(
    ids: &[Vec<u32>],
    selected: &[usize],
    excluded: usize,
    left: usize,
    right: usize,
) -> bool {
    selected
        .iter()
        .filter(|&&label| label != excluded)
        .all(|&label| ids[label][left] == ids[label][right])
}

pub(super) fn partition_without_label(
    ids: &[Vec<u32>],
    hashes1: &[Vec<u64>],
    hashes2: &[Vec<u64>],
    selected: &[usize],
    excluded: usize,
    base_signatures: &[(u64, u64)],
) -> Vec<Vec<usize>> {
    let mut buckets: HashMap<(u64, u64), Vec<usize>> =
        HashMap::with_capacity(base_signatures.len());
    let mut reps: Vec<usize> = Vec::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for candidate in 0..base_signatures.len() {
        let signature = (
            base_signatures[candidate]
                .0
                .wrapping_sub(hashes1[excluded][candidate]),
            base_signatures[candidate]
                .1
                .wrapping_sub(hashes2[excluded][candidate]),
        );
        let entry = buckets.entry(signature).or_default();
        let mut found = None;
        for &group in entry.iter() {
            let rep = reps[group];
            if ids_equal_excluding(ids, selected, excluded, rep, candidate) {
                found = Some(group);
                break;
            }
        }
        match found {
            Some(group) => groups[group].push(candidate),
            None => {
                let group = groups.len();
                entry.push(group);
                reps.push(candidate);
                groups.push(vec![candidate]);
            }
        }
    }
    groups
}

pub(super) fn choose_split_partition(
    candidates: &[SliceCandidate],
    features: &[FeatureMap],
) -> Option<SplitPlan> {
    let all_labels: BTreeSet<String> = features
        .iter()
        .flat_map(|feature| feature.keys().cloned())
        .collect();
    let mut labels = BTreeSet::new();
    for label in all_labels {
        let mut values = BTreeSet::new();
        for feature in features {
            values.insert(feature.get(&label).cloned());
        }
        if values.len() > 1 {
            labels.insert(label);
        }
    }
    if labels.is_empty() {
        return None;
    }
    let (label_names, ids) = feature_columns(features, &labels);
    let initial = partition_exact_ids(
        &ids,
        &(0..label_names.len()).collect::<Vec<_>>(),
        features.len(),
    );
    if !initial
        .iter()
        .all(|group| group_is_valid_volume(candidates, group))
    {
        return None;
    }
    let hashes1: Vec<Vec<u64>> = (0..label_names.len())
        .map(|label| {
            (0..features.len())
                .map(|candidate| value_hash(label, ids[label][candidate]).0)
                .collect()
        })
        .collect();
    let hashes2: Vec<Vec<u64>> = (0..label_names.len())
        .map(|label| {
            (0..features.len())
                .map(|candidate| value_hash(label, ids[label][candidate]).1)
                .collect()
        })
        .collect();
    // Keep one representative per equivalence class of identical partition
    // columns; this collapses hostile sets of redundant dimensions at once.
    let mut canonical: Vec<Vec<u32>> = Vec::with_capacity(label_names.len());
    for column in &ids {
        let mut remap: HashMap<u32, u32> = HashMap::new();
        let mut canonical_column = Vec::with_capacity(column.len());
        for &value in column {
            let next = remap.len() as u32;
            canonical_column.push(*remap.entry(value).or_insert(next));
        }
        canonical.push(canonical_column);
    }
    let mut class_representative: HashMap<Vec<u32>, usize> = HashMap::new();
    for label in 0..label_names.len() {
        if let Some(&existing) = class_representative.get(&canonical[label]) {
            let existing_rank = attribute_priority(&label_names[existing]);
            let rank = attribute_priority(&label_names[label]);
            let replace = rank < existing_rank
                || (rank == existing_rank && label_names[label] > label_names[existing]);
            if replace {
                class_representative.insert(canonical[label].clone(), label);
            }
        } else {
            class_representative.insert(canonical[label].clone(), label);
        }
    }
    let mut representatives: Vec<usize> = class_representative.into_values().collect();
    representatives.sort_unstable();
    let mut selected = representatives;
    let mut base_signatures: Vec<(u64, u64)> = (0..features.len())
        .map(|candidate| {
            let mut signature = (0u64, 0u64);
            for &label in &selected {
                signature.0 = signature.0.wrapping_add(hashes1[label][candidate]);
                signature.1 = signature.1.wrapping_add(hashes2[label][candidate]);
            }
            signature
        })
        .collect();
    loop {
        let mut best: Option<(usize, u32, String, usize)> = None;
        for (position, &label) in selected.iter().enumerate() {
            let partition = partition_without_label(
                &ids,
                &hashes1,
                &hashes2,
                &selected,
                label,
                &base_signatures,
            );
            if !partition
                .iter()
                .all(|group| group_is_valid_volume(candidates, group))
            {
                continue;
            }
            let group_count = partition.len();
            let label_name = &label_names[label];
            let rank = attribute_priority(label_name);
            let better = match &best {
                None => true,
                Some((best_groups, best_rank, best_label, _)) => {
                    group_count < *best_groups
                        || (group_count == *best_groups
                            && (rank > *best_rank
                                || (rank == *best_rank && label_name < best_label)))
                }
            };
            if better {
                best = Some((group_count, rank, label_name.clone(), position));
            }
        }
        match best {
            Some((_, _, _, position)) => {
                let removed = selected.remove(position);
                for candidate in 0..features.len() {
                    base_signatures[candidate].0 = base_signatures[candidate]
                        .0
                        .wrapping_sub(hashes1[removed][candidate]);
                    base_signatures[candidate].1 = base_signatures[candidate]
                        .1
                        .wrapping_sub(hashes2[removed][candidate]);
                }
            }
            None => break,
        }
    }
    let partition = partition_exact_ids(&ids, &selected, features.len());
    let selected_labels: BTreeSet<String> = selected
        .iter()
        .map(|&label| label_names[label].clone())
        .collect();
    let group_features = partition
        .iter()
        .filter_map(|group| group.first().map(|&index| features[index].clone()))
        .collect();
    Some(SplitPlan {
        partitions: partition,
        labels: selected_labels,
        group_features,
    })
}

pub(super) fn parse_temporal_number(value: &str) -> Option<f64> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
}

pub(super) fn temporal_key(candidate: &SliceCandidate) -> Vec<f64> {
    let metadata = &candidate.metadata;
    let mut key = Vec::new();
    if let Some(value) = metadata.trigger_time {
        key.push(value);
    }
    if let Some(value) = metadata.frame_reference_time {
        key.push(value);
    }
    if let Some(value) = metadata
        .acquisition_number
        .as_deref()
        .and_then(parse_temporal_number)
    {
        key.push(value);
    }
    if let Some(value) = metadata
        .temporal_position_identifier
        .as_deref()
        .and_then(parse_temporal_number)
    {
        key.push(value);
    }
    if let Some(value) = metadata.temporal_position_index {
        key.push(f64::from(value));
    }
    if let Some(value) = candidate.instance_number {
        key.push(f64::from(value));
    }
    key
}

pub(super) fn compare_temporal_keys(left: &[f64], right: &[f64]) -> std::cmp::Ordering {
    left.iter()
        .zip(right)
        .map(|(&a, &b)| a.total_cmp(&b))
        .find(|ordering| ordering.is_ne())
        .unwrap_or_else(|| left.len().cmp(&right.len()))
}

pub(super) fn temporal_split_plan(candidates: &[SliceCandidate]) -> Option<SplitPlan> {
    let first_orientation =
        validated_orientation(&candidates.first()?.metadata.image_orientation).ok()?;
    let mut projections = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let metadata = &candidate.metadata;
        let orientation = validated_orientation(&metadata.image_orientation).ok()?;
        if (0..3).any(|axis| {
            (orientation.row[axis] - first_orientation.row[axis]).abs() > ORIENTATION_EPS
                || (orientation.col[axis] - first_orientation.col[axis]).abs() > ORIENTATION_EPS
        }) {
            return None;
        }
        if !metadata
            .image_position
            .iter()
            .all(|value| value.is_finite())
        {
            return None;
        }
        projections.push(dot(metadata.image_position, first_orientation.normal));
    }
    let keys: Vec<Vec<f64>> = candidates.iter().map(temporal_key).collect();
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by(|&a, &b| projections[a].total_cmp(&projections[b]));
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    let mut cluster_start = 0.0_f64;
    for &index in &order {
        if clusters
            .last()
            .is_some_and(|_| (projections[index] - cluster_start).abs() < DUPLICATE_EPS)
        {
            clusters.last_mut().expect("cluster exists").push(index);
        } else {
            cluster_start = projections[index];
            clusters.push(vec![index]);
        }
    }
    let max_multiplicity = clusters.iter().map(Vec::len).max().unwrap_or(0);
    if max_multiplicity <= 1 {
        return None;
    }
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); max_multiplicity];
    for mut cluster in clusters {
        if cluster.len() > 1 {
            cluster.sort_by(|&a, &b| {
                compare_temporal_keys(&keys[a], &keys[b]).then_with(|| a.cmp(&b))
            });
            for pair in cluster.windows(2) {
                if compare_temporal_keys(&keys[pair[0]], &keys[pair[1]])
                    == std::cmp::Ordering::Equal
                {
                    return None;
                }
            }
        }
        for (rank, &index) in cluster.iter().enumerate() {
            groups[rank].push(index);
        }
    }
    groups.retain(|group| !group.is_empty());
    if groups.len() < 2
        || !groups
            .iter()
            .all(|group| group_is_valid_volume(candidates, group))
    {
        return None;
    }
    let labels = BTreeSet::from(["temporal_pass".to_string()]);
    let group_features = (0..groups.len())
        .map(|rank| {
            let mut feature = FeatureMap::new();
            feature.insert(
                "temporal_pass".to_string(),
                arc_text((rank + 1).to_string()),
            );
            feature
        })
        .collect();
    Some(SplitPlan {
        partitions: groups,
        labels,
        group_features,
    })
}

pub(super) fn split_order_key(
    candidates: &[SliceCandidate],
    labels: &BTreeSet<String>,
    feature: &FeatureMap,
) -> (Vec<f64>, String) {
    let mut numbers = Vec::with_capacity(14);
    if let Some(first) = candidates.first() {
        let metadata = &first.metadata;
        numbers.push(metadata.diffusion_b_value.unwrap_or(f64::INFINITY));
        numbers.push(metadata.trigger_time.unwrap_or(f64::INFINITY));
        numbers.push(metadata.frame_reference_time.unwrap_or(f64::INFINITY));
        numbers.push(
            metadata
                .acquisition_number
                .as_deref()
                .and_then(parse_temporal_number)
                .unwrap_or(f64::INFINITY),
        );
        numbers.push(
            metadata
                .temporal_position_identifier
                .as_deref()
                .and_then(parse_temporal_number)
                .unwrap_or(f64::INFINITY),
        );
        numbers.push(
            metadata
                .temporal_position_index
                .map(f64::from)
                .unwrap_or(f64::INFINITY),
        );
        numbers.push(metadata.effective_echo_time.unwrap_or(f64::INFINITY));
        numbers.push(metadata.echo_time.unwrap_or(f64::INFINITY));
        numbers.push(metadata.inversion_time.unwrap_or(f64::INFINITY));
        if let Some(gradient) = metadata.diffusion_gradient_orientation {
            numbers.extend(gradient);
        } else {
            numbers.extend([f64::INFINITY; 3]);
        }
    }
    (numbers, group_canonical_key(labels, feature))
}

pub(super) fn compare_split_order(
    left: &(Vec<f64>, String),
    right: &(Vec<f64>, String),
) -> std::cmp::Ordering {
    for (a, b) in left.0.iter().zip(&right.0) {
        let ordering = a.total_cmp(b);
        if ordering.is_ne() {
            return ordering;
        }
    }
    left.0
        .len()
        .cmp(&right.0.len())
        .then_with(|| left.1.cmp(&right.1))
}

pub(super) fn group_description(labels: &BTreeSet<String>, feature: &FeatureMap) -> String {
    labels
        .iter()
        .map(|label| {
            let value = feature.get(label).map(Arc::as_ref).unwrap_or("<none>");
            format!("{label}={value}")
        })
        .collect::<Vec<_>>()
        .join("; ")
}

pub(super) fn group_canonical_key(labels: &BTreeSet<String>, feature: &FeatureMap) -> String {
    let mut canonical = String::new();
    for label in labels {
        canonical.push_str(&format!(
            "{label:?}={:?};",
            feature.get(label).map(Arc::as_ref)
        ));
    }
    canonical
}

pub(super) fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

pub(super) fn derived_volume_uid(
    original_uid: &str,
    canonical: &str,
    used: &mut BTreeSet<String>,
) -> String {
    let mut hash = fnv1a64(canonical.as_bytes());
    loop {
        let uid = format!("{original_uid}#{hash:016x}");
        if used.insert(uid.clone()) {
            return uid;
        }
        hash = hash.wrapping_add(1);
    }
}

pub(super) fn ordered_sources(
    candidates: &[SliceCandidate],
    volume: &Volume,
) -> Result<Vec<(usize, usize)>, Error> {
    if candidates.len() != volume.slices {
        return Err(geometry_error(
            "series source candidates do not match assembled slice count",
        ));
    }
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by(|&a, &b| {
        dot(candidates[a].metadata.image_position, volume.normal)
            .total_cmp(&dot(candidates[b].metadata.image_position, volume.normal))
    });
    let base = dot(candidates[order[0]].metadata.image_position, volume.normal);
    for (slice_index, &candidate_index) in order.iter().enumerate() {
        let z = dot(
            candidates[candidate_index].metadata.image_position,
            volume.normal,
        ) - base;
        if (z - volume.z_positions_mm[slice_index]).abs() > 1e-6 {
            return Err(geometry_error(
                "series source ordering does not match assembled slice positions",
            ));
        }
    }
    Ok(order
        .into_iter()
        .map(|candidate_index| {
            let candidate = &candidates[candidate_index];
            (candidate.image_index, candidate.frame_index)
        })
        .collect())
}
