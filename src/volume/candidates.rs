use std::collections::BTreeMap;
use std::sync::Arc;

use crate::dicom::{DicomImage, DimensionIndexDefinition, FrameMetadata};
use crate::error::Error;

use super::{SliceCandidate, geometry_error};

pub(super) fn fallback_metadata(image: &DicomImage) -> FrameMetadata {
    FrameMetadata {
        image_position: image.image_position,
        image_orientation: image.image_orientation,
        pixel_spacing_mm: image.pixel_spacing_mm,
        slice_thickness_mm: image.slice_thickness_mm,
        spacing_between_slices_mm: image.spacing_between_slices_mm,
        rescale_slope: image.rescale_slope,
        rescale_intercept: image.rescale_intercept,
        window_center: image.window_center,
        window_width: image.window_width,
        dimension_index_values: Default::default(),
        stack_id: None,
        in_stack_position: None,
        temporal_position_index: None,
        temporal_position_identifier: None,
        acquisition_number: None,
        acquisition_time: None,
        content_time: None,
        effective_echo_time: None,
        echo_time: None,
        echo_numbers: None,
        inversion_time: None,
        diffusion_b_value: None,
        diffusion_gradient_orientation: None,
        frame_reference_time: None,
        trigger_time: None,
        cardiac_cycle_position: None,
        frame_type: Arc::from(Vec::<String>::new()),
        image_type: Arc::from(Vec::<String>::new()),
        philips_scale: None,
    }
}

pub(super) fn expand_candidates(images: &[DicomImage]) -> Result<Vec<SliceCandidate>, Error> {
    let mut candidates = Vec::new();
    for (image_index, image) in images.iter().enumerate() {
        let monochrome1 = image.monochrome1;
        if image.enhanced_multiframe {
            if image.frame_metadata.len() != image.number_of_frames {
                return Err(geometry_error(format!(
                    "enhanced multi-frame image frame metadata count {} does not match NumberOfFrames={}",
                    image.frame_metadata.len(),
                    image.number_of_frames
                )));
            }
            if !image.frames.is_empty() && image.frames.len() != image.number_of_frames {
                return Err(geometry_error(format!(
                    "decoded frame count {} does not match NumberOfFrames={}",
                    image.frames.len(),
                    image.number_of_frames
                )));
            }
            for (frame_index, metadata) in image.frame_metadata.iter().enumerate() {
                candidates.push(SliceCandidate {
                    image_index,
                    frame_index,
                    metadata: metadata.clone(),
                    rows: image.rows,
                    cols: image.cols,
                    pixel_digest: image.pixel_digests.get(frame_index).copied().flatten(),
                    monochrome1,
                    enhanced: true,
                    instance_number: image.instance_number,
                });
            }
        } else {
            if image.number_of_frames != 1 || image.frames.len() > 1 {
                return Err(geometry_error(format!(
                    "multi-frame DICOM files are not supported for volume assembly (NumberOfFrames={}, decoded frames={})",
                    image.number_of_frames,
                    image.frames.len()
                )));
            }
            let metadata = image
                .frame_metadata
                .first()
                .cloned()
                .unwrap_or_else(|| fallback_metadata(image));
            candidates.push(SliceCandidate {
                image_index,
                frame_index: 0,
                metadata,
                rows: image.rows,
                cols: image.cols,
                pixel_digest: image.pixel_digests.first().copied().flatten(),
                monochrome1,
                enhanced: false,
                instance_number: image.instance_number,
            });
        }
    }
    Ok(candidates)
}

pub(super) fn candidate_image(source: &DicomImage, candidate: &SliceCandidate) -> DicomImage {
    let frames = source
        .frames
        .get(candidate.frame_index)
        .cloned()
        .map(|frame| vec![frame])
        .unwrap_or_default();
    DicomImage {
        transfer_syntax: source.transfer_syntax,
        series_uid: source.series_uid.clone(),
        modality: source.modality.clone(),
        rows: source.rows,
        cols: source.cols,
        samples_per_pixel: source.samples_per_pixel,
        photometric_interpretation: source.photometric_interpretation,
        planar_configuration: source.planar_configuration,
        palette_color_lut: source.palette_color_lut.clone(),
        has_geometry: source.has_geometry,
        bits_allocated: source.bits_allocated,
        bits_stored: source.bits_stored,
        high_bit: source.high_bit,
        pixel_representation: source.pixel_representation,
        number_of_frames: 1,
        pixel_spacing_mm: candidate.metadata.pixel_spacing_mm,
        image_position: candidate.metadata.image_position,
        image_orientation: candidate.metadata.image_orientation,
        rescale_slope: candidate.metadata.rescale_slope,
        rescale_intercept: candidate.metadata.rescale_intercept,
        spacing_between_slices_mm: candidate.metadata.spacing_between_slices_mm,
        slice_thickness_mm: candidate.metadata.slice_thickness_mm,
        instance_number: source.instance_number,
        monochrome1: candidate.monochrome1,
        lossy_image_compression: source.lossy_image_compression,
        window_center: candidate.metadata.window_center,
        window_width: candidate.metadata.window_width,
        frame_metadata: Vec::new(),
        dimension_indices: Vec::new(),
        enhanced_multiframe: false,
        series_description: source.series_description.clone(),
        study_uid: source.study_uid.clone(),
        study_description: source.study_description.clone(),
        body_part: source.body_part.clone(),
        warnings: source.warnings.clone(),
        image_type: source.image_type.clone(),
        patient_name: source.patient_name.clone(),
        patient_id: source.patient_id.clone(),
        patient_birth_date: source.patient_birth_date.clone(),
        accession_number: source.accession_number.clone(),
        pixel_digests: vec![
            source
                .pixel_digests
                .get(candidate.frame_index)
                .copied()
                .flatten(),
        ],
        frames_per_second: None,
        details: Arc::clone(&source.details),
        frames,
    }
}

pub(super) fn dimension_is_spatial(definition: &DimensionIndexDefinition) -> bool {
    let slice_label = definition
        .label
        .as_deref()
        .is_some_and(|label| label.to_ascii_lowercase().contains("slice"));
    let slice_pointer = matches!(
        definition.dimension_index_pointer,
        Some((0x0020, 0x9057)) | Some((0x0020, 0x0013))
    );
    slice_label || slice_pointer
}

pub(super) fn format_f64(value: f64) -> String {
    if value == 0.0 {
        "0".to_string()
    } else {
        format!("{value}")
    }
}

pub(super) fn format_orientation(orientation: [f64; 6]) -> String {
    orientation
        .iter()
        .map(|&value| format_f64(value))
        .collect::<Vec<_>>()
        .join(",")
}

pub(super) type FeatureMap = BTreeMap<String, Arc<str>>;

pub(super) fn arc_text(value: impl Into<String>) -> Arc<str> {
    Arc::from(value.into())
}

pub(super) fn candidate_features(candidate: &SliceCandidate, images: &[DicomImage]) -> FeatureMap {
    let metadata = &candidate.metadata;
    let mut features = BTreeMap::new();
    features.insert(
        "orientation".to_string(),
        arc_text(format_orientation(metadata.image_orientation)),
    );
    features.insert(
        "dimensions".to_string(),
        arc_text(format!("{}x{}", candidate.rows, candidate.cols)),
    );
    if let Some(value) = metadata.effective_echo_time {
        features.insert(
            "effective_echo_time".to_string(),
            arc_text(format_f64(value)),
        );
    }
    if let Some(value) = metadata.echo_time {
        features.insert("echo".to_string(), arc_text(format_f64(value)));
    }
    if let Some(value) = &metadata.echo_numbers {
        features.insert("echo_numbers".to_string(), value.clone());
    }
    if let Some(value) = metadata.inversion_time {
        features.insert("inversion_time".to_string(), arc_text(format_f64(value)));
    }
    if let Some(value) = metadata.diffusion_b_value {
        features.insert("diffusion_b_value".to_string(), arc_text(format_f64(value)));
    }
    if let Some(value) = metadata.diffusion_gradient_orientation {
        features.insert(
            "diffusion_gradient_orientation".to_string(),
            arc_text(
                value
                    .iter()
                    .map(|&component| format_f64(component))
                    .collect::<Vec<_>>()
                    .join(","),
            ),
        );
    }
    if let Some(value) = &metadata.acquisition_number {
        features.insert("acquisition_number".to_string(), value.clone());
    }
    if let Some(value) = &metadata.temporal_position_identifier {
        features.insert("temporal_position_identifier".to_string(), value.clone());
    }
    if let Some(value) = metadata.temporal_position_index {
        features.insert(
            "temporal_position_index".to_string(),
            arc_text(value.to_string()),
        );
    }
    if let Some(value) = metadata.trigger_time {
        features.insert("trigger_time".to_string(), arc_text(format_f64(value)));
    }
    if let Some(value) = &metadata.cardiac_cycle_position {
        features.insert("cardiac_cycle_position".to_string(), value.clone());
    }
    if let Some(value) = metadata.frame_reference_time {
        features.insert(
            "frame_reference_time".to_string(),
            arc_text(format_f64(value)),
        );
    }
    if !metadata.frame_type.is_empty() {
        features.insert(
            "frame_type".to_string(),
            arc_text(metadata.frame_type.join("/")),
        );
    }
    if !metadata.image_type.is_empty() {
        features.insert(
            "image_type".to_string(),
            arc_text(metadata.image_type.join("/")),
        );
    }
    if let Some(value) = &metadata.stack_id {
        features.insert("stack_id".to_string(), value.clone());
    }
    let definitions = &images[candidate.image_index].dimension_indices;
    for (dimension_index, definition) in definitions.iter().enumerate() {
        if dimension_is_spatial(definition) {
            continue;
        }
        let Some(&value) = metadata.dimension_index_values.get(dimension_index) else {
            continue;
        };
        let label = definition.label.clone().unwrap_or_else(|| {
            definition
                .dimension_index_pointer
                .map(|(group, element)| format!("{group:04X}{element:04X}"))
                .unwrap_or_else(|| format!("index_{dimension_index}"))
        });
        features.insert(format!("dimension_{label}"), arc_text(value.to_string()));
    }
    features
}

pub(super) fn attribute_priority(label: &str) -> u32 {
    const PREFERRED: &[&str] = &[
        "orientation",
        "dimensions",
        "effective_echo_time",
        "echo",
        "diffusion_b_value",
        "diffusion_gradient_orientation",
        "inversion_time",
        "acquisition_number",
        "temporal_position_identifier",
        "temporal_position_index",
        "trigger_time",
        "cardiac_cycle_position",
        "frame_reference_time",
        "frame_type",
        "image_type",
        "echo_numbers",
        "stack_id",
    ];
    if let Some(index) = PREFERRED.iter().position(|&name| name == label) {
        return index as u32;
    }
    if label.starts_with("dimension_") {
        return (PREFERRED.len() as u32) + 1;
    }
    (PREFERRED.len() as u32) + 2
}
