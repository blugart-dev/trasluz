use std::collections::BTreeSet;

use crate::dicom::{DicomImage, configured_decode_memory_budget, pack_raw_sample};
use crate::error::Error;

use super::candidates::{FeatureMap, candidate_features, candidate_image, expand_candidates};
use super::geometry::{
    assign_axes, consistent_optional_hint, dot, geometry_error, is_integer_multiple,
    push_warning_unique, scale, spacing_close, sub, typical_gap, unit_patient_axis,
    validated_orientation,
};
use super::grouping::{
    choose_split_partition, compare_split_order, derived_volume_uid, group_canonical_key,
    group_description, group_is_valid_volume, ordered_sources, prune_exact_duplicates,
    split_order_key, temporal_split_plan,
};
use super::{
    AssembledSeries, DUPLICATE_EPS, GantryTilt, ORIENTATION_EPS, SPACING_ABS_TOL, SPACING_REL_TOL,
    SliceCandidate, SliceData, TILT_EPS, TILT_ROUNDING_EPS, TILT_WARNING_DEGREES, TILT_WARNING_EPS,
    Volume,
};

pub(super) fn assemble_series_single(images: &[DicomImage]) -> Result<Volume, Error> {
    let first = images
        .first()
        .ok_or_else(|| geometry_error("cannot assemble an empty series"))?;
    if first.series_uid.is_empty() {
        return Err(geometry_error("SeriesInstanceUID is empty"));
    }
    if first.modality.is_empty() {
        return Err(geometry_error("Modality is empty"));
    }
    let rows = first.rows;
    let cols = first.cols;
    if rows == 0 || cols == 0 {
        return Err(geometry_error("Rows and Columns must be positive"));
    }
    let series_uid = first.series_uid.clone();
    let modality = first.modality.clone();

    let orientation0 = validated_orientation(&first.image_orientation)?;
    let row0 = orientation0.row;
    let col0 = orientation0.col;
    let raw_normal0 = orientation0.normal;
    let initial_assignment = assign_axes([row0, col0, raw_normal0]);
    let slice_patient_axis = initial_assignment.patient_of_axis[2];
    let oriented_normal = if dot(raw_normal0, unit_patient_axis(slice_patient_axis)) < 0.0 {
        scale(raw_normal0, -1.0)
    } else {
        raw_normal0
    };

    let dy = first.pixel_spacing_mm[0];
    let dx = first.pixel_spacing_mm[1];
    if !dy.is_finite() || !dx.is_finite() || dy <= 0.0 || dx <= 0.0 {
        return Err(geometry_error(
            "PixelSpacing must contain two positive finite values",
        ));
    }

    let mut warnings = Vec::new();
    for image in images {
        for warning in &image.warnings {
            push_warning_unique(&mut warnings, warning.clone());
        }
    }
    let monochrome1 = first.monochrome1;
    let lossy_uids: BTreeSet<&'static str> = images
        .iter()
        .filter(|image| image.transfer_syntax.is_lossy())
        .map(|image| image.transfer_syntax.uid())
        .collect();
    let lossy_tagged = images.iter().any(|image| image.lossy_image_compression);
    if !lossy_uids.is_empty() || lossy_tagged {
        let mut reasons = Vec::new();
        for uid in &lossy_uids {
            let description = match *uid {
                "1.2.840.10008.1.2.4.50" => "JPEG Baseline",
                "1.2.840.10008.1.2.4.51" => "JPEG Extended Sequential",
                "1.2.840.10008.1.2.4.81" => "JPEG-LS Near-Lossless",
                "1.2.840.10008.1.2.4.91" => "JPEG 2000",
                _ => "lossy transfer syntax",
            };
            reasons.push(format!("{description} transfer syntax {uid}"));
        }
        if lossy_tagged {
            reasons.push("LossyImageCompression (0028,2110)=01".to_string());
        }
        warnings.push(format!(
            "image data was lossy compressed ({}); reconstructed pixel values are approximate",
            reasons.join(", ")
        ));
    }

    for image in images {
        if image.series_uid != series_uid {
            return Err(geometry_error(format!(
                "SeriesInstanceUID mismatch inside assembly: '{}' vs '{series_uid}'",
                image.series_uid
            )));
        }
        if image.modality != modality {
            return Err(geometry_error(format!(
                "inconsistent Modality across slices in series: '{}' vs '{modality}'",
                image.modality
            )));
        }
        if image.rows != rows || image.cols != cols {
            return Err(geometry_error(format!(
                "inconsistent dimensions in series: {}x{} vs {rows}x{cols} (rows x cols)",
                image.rows, image.cols
            )));
        }
        if image.number_of_frames != 1 || image.frames.len() > 1 {
            return Err(geometry_error(format!(
                "multi-frame DICOM files are not supported for volume assembly (NumberOfFrames={}, decoded frames={})",
                image.number_of_frames,
                image.frames.len()
            )));
        }
        if let Some(frame) = image.frames.first()
            && frame.samples.len() != rows * cols
        {
            return Err(geometry_error(format!(
                "decoded pixel count {} does not match declared dimensions {rows}x{cols}",
                frame.samples.len()
            )));
        }
        if !image.image_position.iter().all(|v| v.is_finite()) {
            return Err(geometry_error(
                "ImagePositionPatient contains non-finite values",
            ));
        }
        let image_dy = image.pixel_spacing_mm[0];
        let image_dx = image.pixel_spacing_mm[1];
        if !spacing_close(image_dy, dy) || !spacing_close(image_dx, dx) {
            return Err(geometry_error(format!(
                "inconsistent PixelSpacing across slices: [{image_dy}, {image_dx}] vs [{dy}, {dx}]"
            )));
        }
        if !image.rescale_slope.is_finite() || !image.rescale_intercept.is_finite() {
            return Err(geometry_error(
                "RescaleSlope and RescaleIntercept must be finite",
            ));
        }
        let orientation = validated_orientation(&image.image_orientation)?;
        let row_matches = (0..3).all(|i| (orientation.row[i] - row0[i]).abs() <= ORIENTATION_EPS);
        let col_matches = (0..3).all(|i| (orientation.col[i] - col0[i]).abs() <= ORIENTATION_EPS);
        if !row_matches || !col_matches {
            return Err(geometry_error(
                "mixed orientations across slices in series (inconsistent ImageOrientationPatient)",
            ));
        }
        if image.monochrome1 != monochrome1 {
            return Err(geometry_error(
                "inconsistent PhotometricInterpretation across slices in series (mixed MONOCHROME1/MONOCHROME2)",
            ));
        }
    }

    let spacing_hint = consistent_optional_hint(
        "SpacingBetweenSlices",
        images.iter().map(|image| image.spacing_between_slices_mm),
        &mut warnings,
    )?;
    let thickness_hint = consistent_optional_hint(
        "SliceThickness",
        images.iter().map(|image| image.slice_thickness_mm),
        &mut warnings,
    )?;

    let projections: Vec<f64> = images
        .iter()
        .map(|image| dot(image.image_position, oriented_normal))
        .collect();
    if projections.iter().any(|v| !v.is_finite()) {
        return Err(geometry_error("slice projections are not finite"));
    }
    let mut order: Vec<usize> = (0..images.len()).collect();
    order.sort_by(|&a, &b| projections[a].total_cmp(&projections[b]));

    for pair in order.windows(2) {
        let delta = projections[pair[1]] - projections[pair[0]];
        if delta < DUPLICATE_EPS {
            return Err(geometry_error(format!(
                "duplicate slice at position {:.4} mm along the slice normal (separation {:.6} mm); refusing to assemble",
                projections[pair[1]], delta
            )));
        }
    }

    let first_index = order[0];
    let origin = images[first_index].image_position;
    let first_projection = projections[first_index];
    let mut z_positions_mm = Vec::with_capacity(order.len());
    let mut slice_drift_mm = Vec::with_capacity(order.len());
    let mut slice_origins_mm = Vec::with_capacity(order.len());
    let tilt_tolerance = TILT_EPS.max(0.03 * dx.min(dy)).max(TILT_ROUNDING_EPS);
    let mut max_drift = 0.0_f64;
    for &index in &order {
        let difference = sub(images[index].image_position, origin);
        let drift_row = dot(difference, row0);
        let drift_col = dot(difference, col0);
        max_drift = max_drift.max(drift_row.hypot(drift_col));
        let z = projections[index] - first_projection;
        z_positions_mm.push(if z == 0.0 { 0.0 } else { z });
        slice_drift_mm.push([drift_row, drift_col]);
        slice_origins_mm.push(images[index].image_position);
    }

    let gantry_tilt = if max_drift > tilt_tolerance {
        let denominator: f64 = z_positions_mm.iter().map(|z| z * z).sum();
        if !denominator.is_finite() || denominator <= 0.0 {
            return Err(geometry_error(
                "gantry tilt shear cannot be fitted because slice positions are degenerate",
            ));
        }
        let slope_row: f64 = z_positions_mm
            .iter()
            .zip(&slice_drift_mm)
            .map(|(z, drift)| z * drift[0])
            .sum::<f64>()
            / denominator;
        let slope_col: f64 = z_positions_mm
            .iter()
            .zip(&slice_drift_mm)
            .map(|(z, drift)| z * drift[1])
            .sum::<f64>()
            / denominator;
        if !slope_row.is_finite() || !slope_col.is_finite() {
            return Err(geometry_error(
                "gantry tilt shear fit produced non-finite slope; refusing to assemble",
            ));
        }
        let mut max_residual = 0.0_f64;
        let mut worst_z = 0.0_f64;
        for (z, drift) in z_positions_mm.iter().zip(&slice_drift_mm) {
            let residual = (drift[0] - slope_row * z).hypot(drift[1] - slope_col * z);
            if residual > max_residual {
                max_residual = residual;
                worst_z = *z;
            }
        }
        if max_residual > tilt_tolerance {
            return Err(geometry_error(format!(
                "irregular in-plane slice offsets do not fit a single gantry tilt shear: slice at {:.3} mm along normal has {:.4} mm residual in-plane offset; refusing to assemble",
                worst_z, max_residual
            )));
        }
        let angle_deg = slope_row.hypot(slope_col).atan().to_degrees();
        let signed_angle_deg = if slope_row.abs() >= slope_col.abs() {
            if slope_row >= 0.0 {
                angle_deg
            } else {
                -angle_deg
            }
        } else if slope_col >= 0.0 {
            angle_deg
        } else {
            -angle_deg
        };
        Some(GantryTilt {
            signed_angle_deg,
            angle_deg,
            slope_mm_per_mm: [slope_row, slope_col],
            slice_drift_mm,
            slice_origins_mm,
        })
    } else {
        None
    };

    let gaps: Vec<f64> = z_positions_mm
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .collect();
    let nominal_z = match spacing_hint {
        Some(hint) if gaps.is_empty() || gaps.iter().all(|&gap| is_integer_multiple(gap, hint)) => {
            hint
        }
        _ if !gaps.is_empty() => typical_gap(&gaps),
        _ => thickness_hint.unwrap_or(1.0),
    };

    let mut missing_gaps: Vec<(u64, f64, f64, f64)> = Vec::new();
    let mut nonuniform_gaps: Vec<(f64, f64, f64)> = Vec::new();
    for (i, &gap) in gaps.iter().enumerate() {
        let ratio = gap / nominal_z;
        let nearest = ratio.round();
        let residual = (gap - nearest * nominal_z).abs();
        let tolerance = (SPACING_REL_TOL * (nearest * nominal_z).abs()).max(SPACING_ABS_TOL);
        if nearest >= 1.0 && residual <= tolerance {
            if nearest >= 2.0 {
                let missing = (nearest - 1.0).round() as u64;
                missing_gaps.push((missing, z_positions_mm[i], z_positions_mm[i + 1], gap));
            }
        } else {
            nonuniform_gaps.push((z_positions_mm[i], z_positions_mm[i + 1], gap));
        }
    }
    if missing_gaps.len() == 1 {
        let (missing, z0, z1, gap) = missing_gaps[0];
        warnings.push(format!(
            "missing {missing} slice{} between z={z0:.3} mm and z={z1:.3} mm (gap {gap:.3} mm, expected {nominal_z:.3} mm)",
            if missing == 1 { "" } else { "s" }
        ));
    } else if !missing_gaps.is_empty() {
        let total_missing: u64 = missing_gaps.iter().map(|entry| entry.0).sum();
        let z_start = missing_gaps
            .iter()
            .map(|entry| entry.1)
            .fold(f64::INFINITY, f64::min);
        let z_end = missing_gaps
            .iter()
            .map(|entry| entry.2)
            .fold(f64::NEG_INFINITY, f64::max);
        warnings.push(format!(
            "missing {total_missing} slice{} across {} gap(s) between z={z_start:.3} mm and z={z_end:.3} mm (expected nominal {nominal_z:.3} mm)",
            if total_missing == 1 { "" } else { "s" },
            missing_gaps.len()
        ));
    }
    if nonuniform_gaps.len() == 1 {
        let (z0, z1, gap) = nonuniform_gaps[0];
        warnings.push(format!(
            "non-uniform slice spacing between z={z0:.3} mm and z={z1:.3} mm (gap {gap:.3} mm, expected {nominal_z:.3} mm)"
        ));
    } else if !nonuniform_gaps.is_empty() {
        let min_gap = nonuniform_gaps
            .iter()
            .map(|entry| entry.2)
            .fold(f64::INFINITY, f64::min);
        let max_gap = nonuniform_gaps
            .iter()
            .map(|entry| entry.2)
            .fold(f64::NEG_INFINITY, f64::max);
        warnings.push(format!(
            "non-uniform slice spacing in {} of {} gap(s) (gaps {min_gap:.3} to {max_gap:.3} mm, expected nominal {nominal_z:.3} mm)",
            nonuniform_gaps.len(),
            gaps.len()
        ));
    }

    let final_assignment = assign_axes([row0, col0, oriented_normal]);
    if final_assignment.max_tilt_deg > TILT_WARNING_DEGREES + TILT_WARNING_EPS {
        warnings.push(format!(
            "volume is tilted {:.3} degrees from the patient axes (maximum axis deviation exceeds the 0.5 degree threshold)",
            final_assignment.max_tilt_deg
        ));
    }
    if let Some(tilt) = &gantry_tilt {
        warnings.push(format!(
            "gantry tilt {:.3} degrees (magnitude {:.3} degrees): slice origins drift in-plane at {:.3} mm per mm along the slice normal; axial slices remain acquired pixels, coronal/sagittal/MIP views are shear-corrected by in-plane interpolation",
            tilt.signed_angle_deg,
            tilt.angle_deg,
            tilt.slope_mm_per_mm[0].hypot(tilt.slope_mm_per_mm[1])
        ));
    }

    let data: Vec<SliceData> = order
        .iter()
        .map(|&index| {
            let image = &images[index];
            let signed = image.pixel_representation == 1;
            SliceData {
                raw: image
                    .frames
                    .first()
                    .map(|frame| {
                        frame
                            .samples
                            .iter()
                            .map(|&value| pack_raw_sample(value, signed))
                            .collect()
                    })
                    .unwrap_or_default(),
                signed,
                slope: image.rescale_slope,
                intercept: image.rescale_intercept,
            }
        })
        .collect();

    Ok(Volume {
        series_uid,
        modality,
        monochrome1,
        rows,
        cols,
        slices: order.len(),
        color: false,
        has_geometry: true,
        photometric_interpretation: None,
        spacing_mm: [nominal_z, dy, dx],
        warnings,
        description: None,
        study_uid: first.study_uid.clone(),
        study_description: first.study_description.clone(),
        series_description: first.series_description.clone(),
        body_part: first.body_part.clone(),
        diffusion_b_value: first
            .frame_metadata
            .first()
            .and_then(|metadata| metadata.diffusion_b_value),
        diffusion_gradient_orientation: first
            .frame_metadata
            .first()
            .and_then(|metadata| metadata.diffusion_gradient_orientation),
        source_directory: None,
        image_position: origin,
        row_dir: row0,
        col_dir: col0,
        normal: oriented_normal,
        z_positions_mm,
        gantry_tilt,
        data,
    })
}

pub(super) fn ensure_volume_memory_budget(volume: &Volume) -> Result<(), Error> {
    let channel_multiplier = if volume.color { 3usize } else { 1usize };
    let samples_per_slice = volume
        .rows
        .checked_mul(volume.cols)
        .and_then(|pixels| pixels.checked_mul(channel_multiplier))
        .ok_or_else(|| geometry_error("volume sample count overflow"))?;
    let samples = samples_per_slice
        .checked_mul(volume.slices)
        .ok_or_else(|| geometry_error("volume sample count overflow"))?;
    let sample_bytes = samples
        .checked_mul(2)
        .ok_or_else(|| geometry_error("volume memory requirement overflow"))?;
    let metadata_bytes = volume
        .slices
        .checked_mul(
            std::mem::size_of::<SliceData>()
                + std::mem::size_of::<[f64; 3]>()
                + std::mem::size_of::<[f64; 2]>()
                + std::mem::size_of::<f64>(),
        )
        .ok_or_else(|| geometry_error("volume metadata memory requirement overflow"))?;
    let required = sample_bytes
        .checked_add(metadata_bytes)
        .ok_or_else(|| geometry_error("volume memory requirement overflow"))?;
    let budget = configured_decode_memory_budget()?;
    if required > budget {
        return Err(geometry_error(format!(
            "volume decoded memory requirement {required} bytes exceeds the configured memory budget limit of {budget} bytes; set VOXEL_DECODE_MEMORY_MB to adjust the limit"
        )));
    }
    Ok(())
}

fn assemble_color_series_groups(images: &[DicomImage]) -> Result<Vec<AssembledSeries>, Error> {
    if images.is_empty() {
        return Err(geometry_error("cannot assemble an empty series"));
    }
    if !images.iter().all(DicomImage::is_color) {
        return Err(geometry_error(
            "series mixes color and grayscale images; refusing to assemble an inconsistent series",
        ));
    }
    let first = &images[0];
    let series_uid = first.series_uid.clone();
    let modality = first.modality.clone();
    let rows = first.rows;
    let cols = first.cols;
    if rows == 0 || cols == 0 {
        return Err(geometry_error("Rows and Columns must be positive"));
    }
    for image in images {
        if image.series_uid != series_uid {
            return Err(geometry_error(format!(
                "SeriesInstanceUID mismatch inside assembly: '{}' vs '{series_uid}'",
                image.series_uid
            )));
        }
        if image.modality != modality {
            return Err(geometry_error(format!(
                "inconsistent Modality across slices in series: '{}' vs '{modality}'",
                image.modality
            )));
        }
        if image.rows != rows || image.cols != cols {
            return Err(geometry_error(format!(
                "inconsistent dimensions in series: {}x{} vs {rows}x{cols} (rows x cols)",
                image.rows, image.cols
            )));
        }
        if image.number_of_frames == 0
            || (!image.frames.is_empty() && image.frames.len() != image.number_of_frames)
        {
            return Err(geometry_error(format!(
                "decoded frame count {} does not match NumberOfFrames={}",
                image.frames.len(),
                image.number_of_frames
            )));
        }
    }
    let total_slices = images.iter().try_fold(0usize, |total, image| {
        total
            .checked_add(image.number_of_frames)
            .ok_or_else(|| geometry_error("color frame count overflow"))
    })?;
    let mut warnings = Vec::new();
    for image in images {
        for warning in &image.warnings {
            push_warning_unique(&mut warnings, warning.clone());
        }
    }
    let mut has_geometry = images.iter().all(|image| image.has_geometry);
    let mut row_dir = [1.0, 0.0, 0.0];
    let mut col_dir = [0.0, 1.0, 0.0];
    let mut normal = [0.0, 0.0, 1.0];
    let mut image_position = [0.0, 0.0, 0.0];
    let mut spacing_mm = [1.0, 1.0, 1.0];
    let mut z_positions_mm: Vec<f64> = (0..total_slices).map(|index| index as f64).collect();
    if has_geometry {
        match validated_orientation(&first.image_orientation) {
            Ok(orientation) => {
                let dy = first.pixel_spacing_mm[0];
                let dx = first.pixel_spacing_mm[1];
                if !dy.is_finite() || !dx.is_finite() || dy <= 0.0 || dx <= 0.0 {
                    has_geometry = false;
                } else {
                    row_dir = orientation.row;
                    col_dir = orientation.col;
                    normal = orientation.normal;
                    image_position = first.image_position;
                    let hint = [first.spacing_between_slices_mm, first.slice_thickness_mm]
                        .into_iter()
                        .flatten()
                        .find(|value| value.is_finite() && *value > 0.0)
                        .unwrap_or(1.0);
                    let mut positions = Vec::with_capacity(total_slices);
                    for image in images {
                        for frame_index in 0..image.number_of_frames {
                            let metadata = image
                                .frame_metadata
                                .get(frame_index)
                                .or_else(|| image.frame_metadata.first());
                            let position = metadata
                                .map(|metadata| metadata.image_position)
                                .unwrap_or(image.image_position);
                            if !position.iter().all(|value| value.is_finite()) {
                                positions.clear();
                                break;
                            }
                            positions.push(dot(position, normal));
                        }
                    }
                    let use_actual = positions.len() == total_slices
                        && positions
                            .windows(2)
                            .all(|pair| pair[1] - pair[0] > DUPLICATE_EPS);
                    if use_actual {
                        let base = positions[0];
                        z_positions_mm = positions.iter().map(|position| position - base).collect();
                        let gaps: Vec<f64> = z_positions_mm
                            .windows(2)
                            .map(|pair| pair[1] - pair[0])
                            .collect();
                        let dz = if gaps.is_empty() {
                            hint
                        } else {
                            typical_gap(&gaps)
                        };
                        spacing_mm = [dz, dy, dx];
                    } else {
                        z_positions_mm =
                            (0..total_slices).map(|index| index as f64 * hint).collect();
                        spacing_mm = [hint, dy, dx];
                    }
                }
            }
            Err(_) => has_geometry = false,
        }
    }
    if !has_geometry {
        row_dir = [1.0, 0.0, 0.0];
        col_dir = [0.0, 1.0, 0.0];
        normal = [0.0, 0.0, 1.0];
        image_position = [0.0, 0.0, 0.0];
        spacing_mm = [1.0, 1.0, 1.0];
        z_positions_mm = (0..total_slices).map(|index| index as f64).collect();
    }
    if !warnings
        .iter()
        .any(|warning| warning.contains("burned-in") && warning.contains("text"))
    {
        push_warning_unique(
            &mut warnings,
            "colour image may contain burned-in patient text or annotations (ultrasound/secondary capture); burned-in text is not interpreted or redacted"
                .to_string(),
        );
    }
    if !has_geometry
        && !warnings
            .iter()
            .any(|warning| warning.contains("no DICOM geometry"))
    {
        push_warning_unique(
            &mut warnings,
            "colour series has no DICOM geometry (PixelSpacing/ImagePositionPatient/ImageOrientationPatient); it is viewable slice by slice only and is not a measurable volume"
                .to_string(),
        );
    }
    let expected_frame_samples = rows
        .checked_mul(cols)
        .and_then(|pixels| pixels.checked_mul(3))
        .ok_or_else(|| geometry_error("color frame sample count overflow"))?;
    let mut data = Vec::with_capacity(total_slices);
    let mut slice_sources = Vec::with_capacity(total_slices);
    for (image_index, image) in images.iter().enumerate() {
        for frame_index in 0..image.number_of_frames {
            let raw = match image.frames.get(frame_index) {
                Some(frame) => {
                    if frame.samples.len() != expected_frame_samples {
                        return Err(geometry_error(format!(
                            "color frame {frame_index} has {} channel samples, expected {expected_frame_samples}",
                            frame.samples.len()
                        )));
                    }
                    frame
                        .samples
                        .iter()
                        .map(|&value| value.clamp(0, 255) as u16)
                        .collect()
                }
                None => Vec::new(),
            };
            data.push(SliceData {
                raw,
                signed: false,
                slope: 1.0,
                intercept: 0.0,
            });
            slice_sources.push((image_index, frame_index));
        }
    }
    let volume = Volume {
        series_uid,
        modality,
        monochrome1: false,
        rows,
        cols,
        slices: total_slices,
        color: true,
        has_geometry,
        photometric_interpretation: Some(first.photometric_interpretation.as_str().to_string()),
        spacing_mm,
        warnings,
        description: None,
        study_uid: first.study_uid.clone(),
        study_description: first.study_description.clone(),
        series_description: first.series_description.clone(),
        body_part: first.body_part.clone(),
        diffusion_b_value: None,
        diffusion_gradient_orientation: None,
        source_directory: None,
        image_position,
        row_dir,
        col_dir,
        normal,
        z_positions_mm,
        gantry_tilt: None,
        data,
    };
    ensure_volume_memory_budget(&volume)?;
    Ok(vec![AssembledSeries {
        volume,
        slice_sources,
    }])
}

pub(super) fn assemble_series_groups(images: &[DicomImage]) -> Result<Vec<AssembledSeries>, Error> {
    if images.is_empty() {
        return Err(geometry_error("cannot assemble an empty series"));
    }
    if images.iter().any(DicomImage::is_color) {
        return assemble_color_series_groups(images);
    }
    let candidates = expand_candidates(images)?;
    if candidates.is_empty() {
        return Err(geometry_error("cannot assemble an empty series"));
    }
    let (candidates, duplicate_warnings) = prune_exact_duplicates(candidates, images);
    let all_indices: Vec<usize> = (0..candidates.len()).collect();
    let plan = if group_is_valid_volume(&candidates, &all_indices) {
        None
    } else {
        let features: Vec<FeatureMap> = candidates
            .iter()
            .map(|candidate| candidate_features(candidate, images))
            .collect();
        let attribute_plan = choose_split_partition(&candidates, &features);
        let temporal_plan = temporal_split_plan(&candidates);
        match (attribute_plan, temporal_plan) {
            (Some(attribute), Some(temporal))
                if temporal.partitions.len() < attribute.partitions.len() =>
            {
                Some(temporal)
            }
            (Some(attribute), _) => Some(attribute),
            (None, temporal) => temporal,
        }
    };
    let (partitions, split_labels, mut group_features) = match plan {
        Some(plan) if plan.partitions.len() > 1 => {
            (plan.partitions, Some(plan.labels), plan.group_features)
        }
        _ => (vec![all_indices], None, Vec::new()),
    };
    let split = partitions.len() > 1;
    let mut slots: Vec<Option<SliceCandidate>> = candidates.into_iter().map(Some).collect();
    let mut groups: Vec<Vec<SliceCandidate>> = Vec::with_capacity(partitions.len());
    for (partition_index, partition) in partitions.iter().enumerate() {
        if partition.is_empty() {
            return Err(geometry_error("internal error: empty split partition"));
        }
        let _ = partition_index;
        let mut group = Vec::with_capacity(partition.len());
        for &index in partition {
            let candidate = slots[index]
                .take()
                .ok_or_else(|| geometry_error("internal error: slice candidate used twice"))?;
            group.push(candidate);
        }
        groups.push(group);
    }
    if split && groups.len() > 1 {
        let labels = split_labels
            .as_ref()
            .ok_or_else(|| geometry_error("internal error: split labels are missing"))?;
        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.sort_by(|&a, &b| {
            compare_split_order(
                &split_order_key(&groups[a], labels, &group_features[a]),
                &split_order_key(&groups[b], labels, &group_features[b]),
            )
        });
        let mut old_groups: Vec<Option<Vec<SliceCandidate>>> =
            groups.into_iter().map(Some).collect();
        groups = order
            .iter()
            .map(|&index| {
                old_groups[index]
                    .take()
                    .expect("split group permutation is a bijection")
            })
            .collect();
        let mut old_features: Vec<Option<FeatureMap>> =
            group_features.into_iter().map(Some).collect();
        group_features = order
            .iter()
            .map(|&index| {
                old_features[index]
                    .take()
                    .expect("split feature permutation is a bijection")
            })
            .collect();
    }
    let descriptions: Vec<String> = if split {
        let Some(labels) = &split_labels else {
            return Err(geometry_error(
                "internal error: split partition has no distinguishing attributes",
            ));
        };
        group_features
            .iter()
            .map(|feature| group_description(labels, feature))
            .collect()
    } else {
        vec![String::new()]
    };
    let original_uid = images[0].series_uid.clone();
    let mut used_uids = BTreeSet::new();
    let mut assembled = Vec::with_capacity(groups.len());
    for (group_index, group_candidates) in groups.into_iter().enumerate() {
        let classic_single_group = !split
            && group_candidates.len() == images.len()
            && group_candidates
                .iter()
                .enumerate()
                .all(|(index, candidate)| {
                    !candidate.enhanced
                        && candidate.image_index == index
                        && candidate.frame_index == 0
                });
        let mut volume = if classic_single_group {
            assemble_series_single(images)?
        } else {
            let synthetic: Vec<DicomImage> = group_candidates
                .iter()
                .map(|candidate| candidate_image(&images[candidate.image_index], candidate))
                .collect();
            assemble_series_single(&synthetic)?
        };
        if let Some(first_candidate) = group_candidates.first() {
            volume.diffusion_b_value = first_candidate.metadata.diffusion_b_value;
            volume.diffusion_gradient_orientation =
                first_candidate.metadata.diffusion_gradient_orientation;
        }
        ensure_volume_memory_budget(&volume)?;
        for warning in &duplicate_warnings {
            push_warning_unique(&mut volume.warnings, warning.clone());
        }
        if split {
            let Some(labels) = &split_labels else {
                return Err(geometry_error(
                    "internal error: split partition has no distinguishing attributes",
                ));
            };
            let canonical = group_canonical_key(labels, &group_features[group_index]);
            volume.series_uid = derived_volume_uid(&original_uid, &canonical, &mut used_uids);
            volume.description = Some(descriptions[group_index].clone());
        }
        let slice_sources = ordered_sources(&group_candidates, &volume)?;
        assembled.push(AssembledSeries {
            volume,
            slice_sources,
        });
    }
    Ok(assembled)
}

/// Assemble one volume from parsed DICOM images. Series that contain several
/// distinct volumes must be loaded through directory scanning/selection.
pub fn assemble_series(images: &[DicomImage]) -> Result<Volume, Error> {
    let mut groups = assemble_series_groups(images)?;
    if groups.len() == 1 {
        Ok(groups.remove(0).volume)
    } else {
        Err(geometry_error(format!(
            "series contains {} separate volumes (for example split by dimensions, orientation, or other distinguishing attributes); select one through the directory API",
            groups.len()
        )))
    }
}

/// A volume and the `(image, frame)` index behind each of its slices.
pub(crate) type SourcedVolume = (Volume, Vec<(usize, usize)>);

/// Assemble all volumes represented by metadata-only images.
pub(crate) fn assemble_volumes_from_images(
    images: &[DicomImage],
) -> Result<Vec<SourcedVolume>, Error> {
    Ok(assemble_series_groups(images)?
        .into_iter()
        .map(|assembled| (assembled.volume, assembled.slice_sources))
        .collect())
}
