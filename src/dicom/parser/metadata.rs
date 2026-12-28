use std::sync::Arc;

use crate::error::Error;

use super::primitives::parse_error;
use super::types::{FrameMetadata, FunctionalGroup, RawFields, ValidatedImage};
use super::validate::WITHOUT_PLACE;

/// That of a DICOMDIR, whatever its name is.
pub(super) const INDEX_SOP_CLASS: &str = "1.2.840.10008.1.3.10";

/// How the class of every object that is stored begins.
const STORAGE: &str = "1.2.840.10008.5.1.4.1.1.";

/// The classes of the standard that are not images, after the part that all have:
/// the ones that end in a point are whole families.
const NOT_IMAGES: &[&str] = &[
    // Spectroscopy, which has numbers and no picture.
    "4.2",
    // Waveforms, presentation states, raw data with registrations and
    // segmentations, and maps of real values.
    "9.", "11.", "66", "66.", "67",
    // Meshes, relations between two photographs, and measurements of eyes.
    "68.", "77.1.5.3", "78.", "79.", "80.", // Reports, assessments and annotations.
    "88.", "90.", "91.",
    // Documents and models inside a DICOM file: PDF, CDA, STL, OBJ and MTL.
    "104.", // Layouts of a screen, protocols and inventories.
    "131", "200.", "201.", // Radiotherapy.
    "481.",
];

pub(super) fn is_known_non_image_sop_class(uid: &str) -> bool {
    uid == INDEX_SOP_CLASS
        || uid.strip_prefix(STORAGE).is_some_and(|class| {
            NOT_IMAGES.iter().any(|known| match known.ends_with('.') {
                true => class.starts_with(known),
                false => class == *known,
            })
        })
}

pub(super) fn is_standard_image_sop_class(uid: &str) -> bool {
    uid.starts_with(STORAGE) && !is_known_non_image_sop_class(uid)
}

pub(super) fn is_non_image_object(fields: &RawFields) -> bool {
    if fields
        .sop_class_uid
        .as_deref()
        .is_some_and(is_known_non_image_sop_class)
    {
        return true;
    }
    if fields.modality.as_deref().is_some_and(|modality| {
        matches!(
            modality.trim().to_ascii_uppercase().as_str(),
            "PR" | "SR" | "RAW" | "KO" | "REG"
        )
    }) {
        return true;
    }
    !describes_an_image(fields)
}

/// Whether anything is said of an image: its size, its bits or its place.
pub(super) fn describes_an_image(fields: &RawFields) -> bool {
    fields.rows.is_some()
        || fields.cols.is_some()
        || fields.pixel_spacing.is_some()
        || fields.image_position.is_some()
        || fields.image_orientation.is_some()
        || fields.bits_allocated.is_some()
        || fields.samples_per_pixel.is_some()
}

pub(super) fn hash_digest_bytes(hash: &mut (u64, u64), bytes: &[u8]) {
    let (chunks, remainder) = bytes.as_chunks::<8>();
    for chunk in chunks {
        let word = u64::from_le_bytes(*chunk);
        hash.0 = (hash.0 ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        hash.1 = (hash.1 ^ word.rotate_left(29)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    }
    for &byte in remainder {
        hash.0 = (hash.0 ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        hash.1 = (hash.1 ^ u64::from(byte)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

/// Digest of some pixels, given in pieces. The size of all of them but the
/// last must be a multiple of 8.
pub(super) struct Digest((u64, u64));

impl Digest {
    pub(super) fn new(params: &[u64]) -> Self {
        let mut hash = (0xcbf2_9ce4_8422_2325_u64, 0x243f_6a88_85a3_08d3_u64);
        for &param in params {
            hash_digest_bytes(&mut hash, &param.to_le_bytes());
        }
        Self(hash)
    }

    pub(super) fn add(&mut self, piece: &[u8]) {
        hash_digest_bytes(&mut self.0, piece);
    }

    pub(super) fn value(&self) -> u128 {
        (u128::from(self.0.0) << 64) | u128::from(self.0.1)
    }
}

/// To know later whether a file is still the same. Against accidents, and not
/// against somebody who wants two files to have the same one.
pub(crate) fn digest_of(file: &[u8]) -> u128 {
    let mut digest = Digest::new(&[file.len() as u64]);
    digest.add(file);
    digest.value()
}

impl ValidatedImage {
    /// Digests of what is in a stored frame that is not compressed: one, or
    /// one for each tile of a mosaic.
    pub(super) fn digests_in(&self, frame: &[u8]) -> Result<Vec<Option<u128>>, Error> {
        let Some(spec) = &self.mosaic else {
            let mut digest = Digest::new(&self.digest_params);
            digest.add(frame);
            return Ok(vec![Some(digest.value())]);
        };
        let bytes_per_sample = usize::from(self.bits_allocated / 8);
        let row_bytes = spec
            .tile_cols
            .checked_mul(bytes_per_sample)
            .ok_or_else(|| parse_error("mosaic tile row byte count overflow"))?;
        let mut digests = Vec::with_capacity(spec.slices);
        for slice_index in 0..spec.slices {
            let tile_row = slice_index / spec.grid;
            let tile_col = slice_index % spec.grid;
            let mut digest = Digest::new(&self.digest_params);
            for row in 0..spec.tile_rows {
                let stored_row = tile_row * spec.tile_rows + row;
                let start = stored_row
                    .checked_mul(self.cols)
                    .and_then(|base| base.checked_add(tile_col * spec.tile_cols))
                    .and_then(|base| base.checked_mul(bytes_per_sample))
                    .ok_or_else(|| parse_error("mosaic tile byte offset overflow"))?;
                let end = start
                    .checked_add(row_bytes)
                    .ok_or_else(|| parse_error("mosaic tile byte end overflow"))?;
                digest.add(
                    frame
                        .get(start..end)
                        .ok_or_else(|| parse_error("mosaic tile exceeds PixelData bounds"))?,
                );
            }
            digests.push(Some(digest.value()));
        }
        Ok(digests)
    }
}

pub(super) fn validate_uncompressed_pixel_data(
    actual_bytes: usize,
    expected_bytes: usize,
    rows: usize,
    cols: usize,
    number_of_frames: usize,
) -> Result<(), Error> {
    if actual_bytes == 0 {
        return Err(parse_error("PixelData (7FE0,0010) is empty"));
    }
    let length_ok = actual_bytes == expected_bytes
        || (expected_bytes % 2 == 1
            && actual_bytes == expected_bytes + 1
            && actual_bytes.is_multiple_of(2));
    if !length_ok {
        return Err(parse_error(format!(
            "PixelData length {} does not match expected {} bytes for {}x{}x{}",
            actual_bytes, expected_bytes, rows, cols, number_of_frames
        )));
    }
    Ok(())
}

pub(super) fn top_level_functional_group(fields: &RawFields) -> FunctionalGroup {
    let mut fg = fields.top_descriptors.clone();
    if fg.diffusion_b_value.is_none() {
        fg.diffusion_b_value = fields
            .csa_image_info
            .as_ref()
            .and_then(|info| info.diffusion_b_value)
            .or_else(|| {
                fields
                    .csa_series_info
                    .as_ref()
                    .and_then(|info| info.diffusion_b_value)
            });
    }
    if fg.diffusion_gradient_orientation.is_none() {
        fg.diffusion_gradient_orientation = fields
            .csa_image_info
            .as_ref()
            .and_then(|info| info.diffusion_gradient_orientation)
            .or_else(|| {
                fields
                    .csa_series_info
                    .as_ref()
                    .and_then(|info| info.diffusion_gradient_orientation)
            });
    }
    fg.pixel_spacing = fields.pixel_spacing;
    fg.image_position = fields.image_position;
    fg.image_orientation = fields.image_orientation;
    fg.rescale_slope = fields.rescale_slope;
    fg.rescale_intercept = fields.rescale_intercept;
    fg.spacing_between_slices = fields.spacing_between_slices;
    fg.slice_thickness = fields.slice_thickness;
    fg.philips_scale = fields.details.mr_scale.whole();
    fg
}

pub(super) fn frame_metadata_from_group(
    fg: &FunctionalGroup,
    frame_index: Option<usize>,
    allow_missing_geometry: bool,
) -> Result<FrameMetadata, Error> {
    let location = match frame_index {
        Some(index) => format!(" for frame {index} in shared/per-frame functional groups"),
        None => String::new(),
    };
    let without_place = |missing: &str| {
        Error::Unsupported(format!(
            "{WITHOUT_PLACE} (missing {missing}{location}); it can be viewed, but not used as a volume"
        ))
    };
    let pixel_spacing_mm = match fg.pixel_spacing {
        Some(spacing) => spacing,
        None if allow_missing_geometry => fg.pixel_shape.unwrap_or([1.0, 1.0]),
        None => {
            return Err(without_place("PixelSpacing (0028,0030)"));
        }
    };
    if pixel_spacing_mm[0] <= 0.0 || pixel_spacing_mm[1] <= 0.0 {
        return Err(parse_error(format!(
            "PixelSpacing values must be positive{location}"
        )));
    }
    let image_position = match fg.image_position {
        Some(position) => position,
        None if allow_missing_geometry => [0.0, 0.0, 0.0],
        None => {
            return Err(without_place("ImagePositionPatient (0020,0032)"));
        }
    };
    if !image_position.iter().all(|value| value.is_finite()) {
        return Err(parse_error(format!(
            "ImagePositionPatient contains non-finite values{location}"
        )));
    }
    let image_orientation = match fg.image_orientation {
        Some(orientation) => orientation,
        None if allow_missing_geometry => [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        None => {
            return Err(without_place("ImageOrientationPatient (0020,0037)"));
        }
    };
    if !image_orientation.iter().all(|value| value.is_finite()) {
        return Err(parse_error(format!(
            "ImageOrientationPatient contains non-finite values{location}"
        )));
    }
    let rescale_slope = fg.rescale_slope.unwrap_or(1.0);
    let rescale_intercept = fg.rescale_intercept.unwrap_or(0.0);
    if !rescale_slope.is_finite() || !rescale_intercept.is_finite() {
        return Err(parse_error(format!(
            "RescaleSlope and RescaleIntercept must be finite{location}"
        )));
    }
    Ok(FrameMetadata {
        image_position,
        image_orientation,
        pixel_spacing_mm,
        slice_thickness_mm: fg.slice_thickness,
        spacing_between_slices_mm: fg.spacing_between_slices,
        rescale_slope,
        rescale_intercept,
        window_center: fg.window_center,
        window_width: fg.window_width,
        dimension_index_values: fg.dimension_index_values.clone().unwrap_or_default(),
        stack_id: fg.stack_id.clone(),
        in_stack_position: fg.in_stack_position,
        temporal_position_index: fg.temporal_position_index,
        temporal_position_identifier: fg.temporal_position_identifier.clone(),
        acquisition_number: fg.acquisition_number.clone(),
        acquisition_time: fg.acquisition_time.clone(),
        content_time: fg.content_time.clone(),
        effective_echo_time: fg.effective_echo_time,
        echo_time: fg.echo_time,
        echo_numbers: fg.echo_numbers.clone(),
        inversion_time: fg.inversion_time,
        diffusion_b_value: fg.diffusion_b_value,
        diffusion_gradient_orientation: fg.diffusion_gradient_orientation,
        frame_reference_time: fg.frame_reference_time,
        trigger_time: fg.trigger_time,
        cardiac_cycle_position: fg.cardiac_cycle_position.clone(),
        frame_type: fg
            .frame_type
            .clone()
            .unwrap_or_else(|| Arc::from(Vec::<String>::new())),
        image_type: fg
            .image_type
            .clone()
            .unwrap_or_else(|| Arc::from(Vec::<String>::new())),
        philips_scale: fg.philips_scale,
    })
}

pub(super) fn shared_text_bytes(text: &Option<Arc<str>>) -> usize {
    text.as_deref().map_or(0, |value| value.len() + 32)
}

pub(super) fn multi_text_bytes(values: &Option<Arc<[String]>>) -> usize {
    values.as_deref().map_or(0, |items| {
        32 + items.iter().map(|item| item.len() + 32).sum::<usize>()
    })
}

pub(super) fn functional_group_heap_bytes(fg: &FunctionalGroup) -> usize {
    shared_text_bytes(&fg.stack_id)
        + shared_text_bytes(&fg.temporal_position_identifier)
        + shared_text_bytes(&fg.acquisition_number)
        + shared_text_bytes(&fg.acquisition_time)
        + shared_text_bytes(&fg.content_time)
        + shared_text_bytes(&fg.echo_numbers)
        + shared_text_bytes(&fg.cardiac_cycle_position)
        + multi_text_bytes(&fg.frame_type)
        + multi_text_bytes(&fg.image_type)
        + fg.dimension_index_values
            .as_ref()
            .map_or(0, |values| values.len() * 4 + 24)
}

pub(super) fn raw_metadata_heap_bytes(fields: &RawFields) -> usize {
    let mut bytes = std::mem::size_of::<FunctionalGroup>()
        .saturating_mul(fields.per_frame_functional_groups.len() + 2)
        .saturating_add(functional_group_heap_bytes(&fields.top_descriptors));
    if let Some(shared) = &fields.shared_functional_groups {
        bytes = bytes.saturating_add(functional_group_heap_bytes(shared));
    }
    for frame in &fields.per_frame_functional_groups {
        bytes = bytes.saturating_add(functional_group_heap_bytes(frame));
    }
    for definition in &fields.dimension_indices {
        bytes = bytes.saturating_add(
            definition
                .label
                .as_deref()
                .map_or(0, |label| label.len() + 32),
        );
        bytes = bytes.saturating_add(
            definition
                .organization_uid
                .as_deref()
                .map_or(0, |uid| uid.len() + 32),
        );
    }
    bytes
        .saturating_add(fields.series_uid.as_deref().map_or(0, |v| v.len() + 32))
        .saturating_add(fields.modality.as_deref().map_or(0, |v| v.len() + 32))
        .saturating_add(
            fields
                .series_description
                .as_deref()
                .map_or(0, |v| v.len() + 32),
        )
}

/// Whether every frame says how to turn its values into the real ones.
pub(super) fn all_have_rescale(fields: &RawFields) -> bool {
    let says = |group: Option<&FunctionalGroup>| {
        group.map_or([false; 2], |group| {
            [
                group.rescale_slope.is_some(),
                group.rescale_intercept.is_some(),
            ]
        })
    };
    let top = [
        fields.rescale_slope.is_some(),
        fields.rescale_intercept.is_some(),
    ];
    let shared = says(fields.shared_functional_groups.as_ref());
    let whole = |of_frame: [bool; 2]| (0..2).all(|at| top[at] || shared[at] || of_frame[at]);
    let frames = &fields.per_frame_functional_groups;
    whole([false; 2]) || !frames.is_empty() && frames.iter().all(|frame| whole(says(Some(frame))))
}

pub(super) fn resolve_enhanced_frames(
    fields: &RawFields,
    number_of_frames: usize,
    allow_missing_geometry: bool,
) -> Result<Vec<FrameMetadata>, Error> {
    let mut common = top_level_functional_group(fields);
    if let Some(shared) = &fields.shared_functional_groups {
        common.overlay_from(shared.clone());
    }
    let mut frames = Vec::with_capacity(number_of_frames);
    for frame_index in 0..number_of_frames {
        let mut fg = common.clone();
        if let Some(per_frame) = fields.per_frame_functional_groups.get(frame_index) {
            fg.overlay_from(per_frame.clone());
        }
        frames.push(frame_metadata_from_group(
            &fg,
            Some(frame_index),
            allow_missing_geometry,
        )?);
    }
    Ok(frames)
}
