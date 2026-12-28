use std::sync::Arc;

use crate::dicom::csa::parse_csa_info;
use crate::error::Error;

use super::charset::CharacterSet;
use super::details::{Details, take_detail};
use super::primitives::*;
use super::tags::*;
use super::types::{FunctionalGroup, Header, PixelDataRaw, RawFields, Warnings};

pub(super) fn defined_pixel_bytes<'a>(
    pixel_data: &PixelDataRaw,
    data: &'a [u8],
) -> Result<&'a [u8], Error> {
    match pixel_data {
        PixelDataRaw::Defined { offset, len } => {
            let end = offset
                .checked_add(*len)
                .ok_or_else(|| parse_error("PixelData range overflow"))?;
            data.get(*offset..end)
                .ok_or_else(|| parse_error("PixelData range is outside the input file"))
        }
        PixelDataRaw::Encapsulated { .. } => Err(parse_error(
            "internal error: compressed pixel data requested as uncompressed",
        )),
    }
}

impl RawFields {
    pub(super) fn new() -> Self {
        Self {
            character_set: CharacterSet::default(),
            series_uid: None,
            sop_class_uid: None,
            modality: None,
            rows: None,
            cols: None,
            samples_per_pixel: None,
            planar_configuration: None,
            palette_red_descriptor: None,
            palette_green_descriptor: None,
            palette_blue_descriptor: None,
            palette_red_data: None,
            palette_green_data: None,
            palette_blue_data: None,
            bits_allocated: None,
            bits_stored: None,
            high_bit: None,
            pixel_representation: None,
            number_of_frames: None,
            frames_per_second: None,
            pixel_spacing: None,
            image_position: None,
            image_orientation: None,
            rescale_slope: None,
            rescale_intercept: None,
            spacing_between_slices: None,
            slice_thickness: None,
            instance_number: None,
            photometric_interpretation: None,
            lossy_image_compression: None,
            series_description: None,
            study_uid: None,
            study_description: None,
            body_part: None,
            patient_name: None,
            patient_id: None,
            patient_birth_date: None,
            accession_number: None,
            shared_functional_groups: None,
            per_frame_functional_groups: Vec::new(),
            dimension_indices: Vec::new(),
            dimension_organization_uids: Vec::new(),
            top_descriptors: FunctionalGroup::default(),
            has_modality_lut_sequence: false,
            has_float_pixels: false,
            has_enhanced_functional_groups: false,
            seen_per_frame_functional_groups: false,
            pixel_data: None,
            pixel_data_ow: false,
            csa_image_info: None,
            csa_series_info: None,
            mosaic_count: None,
            details: Details::default(),
            warnings: Warnings::default(),
        }
    }

    pub(super) fn set<T>(
        slot: &mut Option<T>,
        value: T,
        tag: Tag,
        name: &str,
    ) -> Result<(), Error> {
        if slot.is_some() {
            return Err(parse_error(format!(
                "duplicate {name} tag ({:04X},{:04X})",
                tag.0, tag.1
            )));
        }
        *slot = Some(value);
        Ok(())
    }

    /// For pixels of a deflated data set, which are read later.
    pub(super) fn set_pixel_length(&mut self, header: &Header, len: usize) {
        self.pixel_data = Some(PixelDataRaw::Defined { offset: 0, len });
        self.pixel_data_ow = header.vr == Some(*b"OW");
    }

    /// Bytes that all the frames take without compression, or somewhat more.
    pub(super) fn most_pixel_bytes(&self) -> Option<usize> {
        [
            self.rows?,
            // Colours at half the size take whole pairs of pixels.
            self.cols? + 1,
            self.samples_per_pixel.unwrap_or(1),
            usize::from(self.bits_allocated?).div_ceil(8),
            self.number_of_frames.unwrap_or(1),
        ]
        .into_iter()
        .try_fold(1usize, usize::checked_mul)
    }
}

fn decode_palette_descriptor(header: &Header, value: &[u8], name: &str) -> Result<[u16; 3], Error> {
    if value.len() != 6 {
        return Err(parse_error(format!(
            "{name} must have length 6 bytes, found {}",
            value.len()
        )));
    }
    let order = header.order;
    Ok([
        order.u16([value[0], value[1]]),
        order.u16([value[2], value[3]]),
        order.u16([value[4], value[5]]),
    ])
}

fn decode_palette_data(header: &Header, value: &[u8], name: &str) -> Result<Vec<u16>, Error> {
    if header.vr == Some(*b"OB") {
        return Ok(value.iter().map(|&byte| u16::from(byte)).collect());
    }
    if !value.len().is_multiple_of(2) {
        return Err(parse_error(format!(
            "{name} length {} is not even",
            value.len()
        )));
    }
    let (words, _) = value.as_chunks::<2>();
    Ok(words.iter().map(|word| header.order.u16(*word)).collect())
}

pub(super) fn parse_defined_element(
    fields: &mut RawFields,
    header: &Header,
    value: &[u8],
) -> Result<(), Error> {
    if largest_value(header.tag).is_none() {
        return Ok(());
    }
    match header.tag {
        // Always the first of the texts, as tags are in order.
        TAG_SPECIFIC_CHARACTER_SET => fields.character_set = CharacterSet::from_value(value),
        TAG_SOP_CLASS_UID => {
            let decoded = expect_vr(header, &[*b"UI"]).and_then(|()| {
                let text = decode_text(value)?;
                if text.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(text))
                }
            });
            match decoded {
                Ok(Some(uid)) => fields.sop_class_uid = Some(uid),
                Ok(None) => {}
                Err(err) => fields.warnings.push(optional_warning("SOPClassUID", &err)),
            }
        }
        TAG_SERIES_UID => {
            expect_vr(header, &[*b"UI"])?;
            let text = decode_text(value)?;
            RawFields::set(
                &mut fields.series_uid,
                text,
                header.tag,
                "SeriesInstanceUID",
            )?;
        }
        TAG_MODALITY => {
            expect_vr(header, &[*b"CS"])?;
            let text = decode_text(value)?;
            RawFields::set(&mut fields.modality, text, header.tag, "Modality")?;
        }
        TAG_ROWS => {
            expect_vr(header, &[*b"US"])?;
            let rows = usize::from(decode_us(value, "Rows", header.order)?);
            if rows == 0 {
                return Err(parse_error("Rows must be at least 1"));
            }
            RawFields::set(&mut fields.rows, rows, header.tag, "Rows")?;
        }
        TAG_COLS => {
            expect_vr(header, &[*b"US"])?;
            let cols = usize::from(decode_us(value, "Columns", header.order)?);
            if cols == 0 {
                return Err(parse_error("Columns must be at least 1"));
            }
            RawFields::set(&mut fields.cols, cols, header.tag, "Columns")?;
        }
        TAG_SAMPLES_PER_PIXEL => {
            expect_vr(header, &[*b"US"])?;
            let samples = usize::from(decode_us(value, "SamplesPerPixel", header.order)?);
            RawFields::set(
                &mut fields.samples_per_pixel,
                samples,
                header.tag,
                "SamplesPerPixel",
            )?;
        }
        TAG_PLANAR_CONFIGURATION => {
            expect_vr(header, &[*b"US"])?;
            let configuration = decode_us(value, "PlanarConfiguration", header.order)?;
            RawFields::set(
                &mut fields.planar_configuration,
                configuration,
                header.tag,
                "PlanarConfiguration",
            )?;
        }
        TAG_BITS_ALLOCATED => {
            expect_vr(header, &[*b"US"])?;
            let bits = decode_us(value, "BitsAllocated", header.order)?;
            RawFields::set(
                &mut fields.bits_allocated,
                bits,
                header.tag,
                "BitsAllocated",
            )?;
        }
        TAG_BITS_STORED => {
            expect_vr(header, &[*b"US"])?;
            let bits = decode_us(value, "BitsStored", header.order)?;
            RawFields::set(&mut fields.bits_stored, bits, header.tag, "BitsStored")?;
        }
        TAG_HIGH_BIT => {
            expect_vr(header, &[*b"US"])?;
            let bit = decode_us(value, "HighBit", header.order)?;
            RawFields::set(&mut fields.high_bit, bit, header.tag, "HighBit")?;
        }
        TAG_PIXEL_REPRESENTATION => {
            expect_vr(header, &[*b"US"])?;
            let representation = decode_us(value, "PixelRepresentation", header.order)?;
            RawFields::set(
                &mut fields.pixel_representation,
                representation,
                header.tag,
                "PixelRepresentation",
            )?;
        }
        TAG_LOSSY_IMAGE_COMPRESSION => {
            let decoded = (|| -> Result<Option<bool>, Error> {
                expect_vr(header, &[*b"CS"])?;
                let text = decode_text(value)?;
                if text.is_empty() {
                    return Ok(None);
                }
                let mut lossy = false;
                for part in text.split('\\') {
                    match part.trim() {
                        "00" => {}
                        "01" | "1" => lossy = true,
                        other => {
                            return Err(parse_error(format!(
                                "invalid LossyImageCompression value '{other}'; expected 00 or 01"
                            )));
                        }
                    }
                }
                Ok(Some(lossy))
            })();
            match decoded {
                Ok(Some(lossy)) => RawFields::set(
                    &mut fields.lossy_image_compression,
                    lossy,
                    header.tag,
                    "LossyImageCompression",
                )?,
                Ok(None) => {}
                Err(err) => fields
                    .warnings
                    .push(optional_warning("LossyImageCompression", &err)),
            }
        }
        TAG_NUMBER_OF_FRAMES => {
            expect_vr(header, &[*b"IS"])?;
            let text = decode_text(value)?;
            let frames: usize = text
                .parse()
                .map_err(|_| parse_error(format!("invalid NumberOfFrames '{text}'")))?;
            if frames == 0 {
                return Err(parse_error("NumberOfFrames must be at least 1"));
            }
            RawFields::set(
                &mut fields.number_of_frames,
                frames,
                header.tag,
                "NumberOfFrames",
            )?;
        }
        TAG_PHOTOMETRIC_INTERPRETATION => {
            expect_vr(header, &[*b"CS"])?;
            let text = decode_text(value)?;
            if !text.is_empty() {
                RawFields::set(
                    &mut fields.photometric_interpretation,
                    text,
                    header.tag,
                    "PhotometricInterpretation",
                )?;
            }
        }
        TAG_PIXEL_SPACING => {
            expect_vr(header, &[*b"DS"])?;
            if is_blank(value) {
                return Ok(());
            }
            let values = decode_ds_list(value, 2, "PixelSpacing")?;
            RawFields::set(
                &mut fields.pixel_spacing,
                [values[0], values[1]],
                header.tag,
                "PixelSpacing",
            )?;
        }
        // In order of preference, as tags are in order.
        TAG_IMAGER_PIXEL_SPACING | TAG_PIXEL_ASPECT_RATIO => {
            match expect_vr(header, &[*b"DS", *b"IS"])
                .and_then(|()| decode_pixel_shape(value, "PixelAspectRatio"))
            {
                Ok(shape) => {
                    let known = &mut fields.top_descriptors.pixel_shape;
                    *known = known.or(shape);
                }
                Err(err) => fields
                    .warnings
                    .push(optional_warning("PixelAspectRatio", &err)),
            }
        }
        TAG_IPP => {
            expect_vr(header, &[*b"DS"])?;
            if is_blank(value) {
                return Ok(());
            }
            let values = decode_ds_list(value, 3, "ImagePositionPatient")?;
            RawFields::set(
                &mut fields.image_position,
                [values[0], values[1], values[2]],
                header.tag,
                "ImagePositionPatient",
            )?;
        }
        TAG_IOP => {
            expect_vr(header, &[*b"DS"])?;
            if is_blank(value) {
                return Ok(());
            }
            let values = decode_ds_list(value, 6, "ImageOrientationPatient")?;
            RawFields::set(
                &mut fields.image_orientation,
                [
                    values[0], values[1], values[2], values[3], values[4], values[5],
                ],
                header.tag,
                "ImageOrientationPatient",
            )?;
        }
        TAG_RESCALE_SLOPE => {
            expect_vr(header, &[*b"DS"])?;
            if let Some(value) = decode_optional_ds(value, "RescaleSlope")? {
                RawFields::set(&mut fields.rescale_slope, value, header.tag, "RescaleSlope")?;
            }
        }
        TAG_RESCALE_INTERCEPT => {
            expect_vr(header, &[*b"DS"])?;
            if let Some(value) = decode_optional_ds(value, "RescaleIntercept")? {
                RawFields::set(
                    &mut fields.rescale_intercept,
                    value,
                    header.tag,
                    "RescaleIntercept",
                )?;
            }
        }
        TAG_SPACING_BETWEEN_SLICES => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "SpacingBetweenSlices"))
            {
                Ok(Some(hint)) => RawFields::set(
                    &mut fields.spacing_between_slices,
                    hint,
                    header.tag,
                    "SpacingBetweenSlices",
                )?,
                Ok(None) => {}
                Err(err) => fields
                    .warnings
                    .push(optional_warning("SpacingBetweenSlices", &err)),
            }
        }
        TAG_SLICE_THICKNESS => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "SliceThickness"))
            {
                Ok(Some(thickness)) => RawFields::set(
                    &mut fields.slice_thickness,
                    thickness,
                    header.tag,
                    "SliceThickness",
                )?,
                Ok(None) => {}
                Err(err) => fields
                    .warnings
                    .push(optional_warning("SliceThickness", &err)),
            }
        }
        TAG_INSTANCE_NUMBER => {
            let decoded = (|| -> Result<Option<i32>, Error> {
                expect_vr(header, &[*b"IS"])?;
                let text = decode_text(value)?;
                if text.is_empty() {
                    return Ok(None);
                }
                let number: i32 = text
                    .parse()
                    .map_err(|_| parse_error(format!("invalid InstanceNumber '{text}'")))?;
                Ok(Some(number))
            })();
            match decoded {
                Ok(Some(number)) => RawFields::set(
                    &mut fields.instance_number,
                    number,
                    header.tag,
                    "InstanceNumber",
                )?,
                Ok(None) => {}
                Err(err) => fields
                    .warnings
                    .push(optional_warning("InstanceNumber", &err)),
            }
        }
        TAG_SERIES_DESCRIPTION => {
            match expect_vr(header, &[*b"LO"]).map(|()| fields.character_set.decode_readable(value))
            {
                Ok(text) if !text.is_empty() => fields.series_description = Some(text),
                Ok(_) => {}
                Err(err) => fields
                    .warnings
                    .push(optional_warning("SeriesDescription", &err)),
            }
        }
        TAG_PATIENT_NAME => {
            match expect_vr(header, &[*b"PN"]).map(|()| fields.character_set.decode(value)) {
                Ok(text) if !text.is_empty() => fields.patient_name = Some(text),
                Ok(_) => {}
                Err(err) => fields.warnings.push(optional_warning("PatientName", &err)),
            }
        }
        TAG_PATIENT_ID => {
            match expect_vr(header, &[*b"LO"]).map(|()| fields.character_set.decode(value)) {
                Ok(text) if !text.is_empty() => fields.patient_id = Some(text),
                Ok(_) => {}
                Err(err) => fields.warnings.push(optional_warning("PatientID", &err)),
            }
        }
        TAG_PATIENT_BIRTH_DATE => {
            match expect_vr(header, &[*b"DA"]).and_then(|()| decode_text(value)) {
                Ok(text) if !text.is_empty() => fields.patient_birth_date = Some(text),
                Ok(_) => {}
                Err(err) => fields
                    .warnings
                    .push(optional_warning("PatientBirthDate", &err)),
            }
        }
        TAG_ACCESSION_NUMBER => {
            match expect_vr(header, &[*b"SH"]).map(|()| fields.character_set.decode(value)) {
                Ok(text) if !text.is_empty() => fields.accession_number = Some(text),
                Ok(_) => {}
                Err(err) => fields
                    .warnings
                    .push(optional_warning("AccessionNumber", &err)),
            }
        }
        TAG_ACQUISITION_TIME => {
            match expect_vr(header, &[*b"TM"])
                .and_then(|()| decode_optional_text(value, "AcquisitionTime"))
            {
                Ok(value) => fields.top_descriptors.acquisition_time = value.map(Arc::from),
                Err(err) => fields
                    .warnings
                    .push(optional_warning("AcquisitionTime", &err)),
            }
        }
        TAG_CONTENT_TIME => {
            match expect_vr(header, &[*b"TM"])
                .and_then(|()| decode_optional_text(value, "ContentTime"))
            {
                Ok(value) => fields.top_descriptors.content_time = value.map(Arc::from),
                Err(err) => fields.warnings.push(optional_warning("ContentTime", &err)),
            }
        }
        TAG_STUDY_UID => match expect_vr(header, &[*b"UI"]).and_then(|()| decode_text(value)) {
            Ok(text) if !text.is_empty() => fields.study_uid = Some(text),
            Ok(_) => {}
            Err(err) => fields
                .warnings
                .push(optional_warning("StudyInstanceUID", &err)),
        },
        TAG_STUDY_DESCRIPTION => {
            match expect_vr(header, &[*b"LO"]).map(|()| fields.character_set.decode_readable(value))
            {
                Ok(text) if !text.is_empty() => fields.study_description = Some(text),
                Ok(_) => {}
                Err(err) => fields
                    .warnings
                    .push(optional_warning("StudyDescription", &err)),
            }
        }
        TAG_BODY_PART_EXAMINED => {
            match expect_vr(header, &[*b"CS"]).map(|()| fields.character_set.decode_readable(value))
            {
                Ok(text) if !text.is_empty() => fields.body_part = Some(text),
                Ok(_) => {}
                Err(err) => fields
                    .warnings
                    .push(optional_warning("BodyPartExamined", &err)),
            }
        }
        TAG_WINDOW_CENTER => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds_first(value, "WindowCenter"))
            {
                Ok(value) => fields.top_descriptors.window_center = value,
                Err(err) => fields.warnings.push(optional_warning("WindowCenter", &err)),
            }
        }
        TAG_WINDOW_WIDTH => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds_first(value, "WindowWidth"))
            {
                Ok(value) => fields.top_descriptors.window_width = value,
                Err(err) => fields.warnings.push(optional_warning("WindowWidth", &err)),
            }
        }
        TAG_IMAGE_TYPE => {
            match expect_vr(header, &[*b"CS"]).and_then(|()| decode_multi_text(value, "ImageType"))
            {
                Ok(items) => fields.top_descriptors.image_type = Some(Arc::from(items)),
                Err(err) => fields.warnings.push(optional_warning("ImageType", &err)),
            }
        }
        TAG_FRAME_TYPE => {
            match expect_vr(header, &[*b"CS"]).and_then(|()| decode_multi_text(value, "FrameType"))
            {
                Ok(items) => fields.top_descriptors.frame_type = Some(Arc::from(items)),
                Err(err) => fields.warnings.push(optional_warning("FrameType", &err)),
            }
        }
        TAG_ECHO_TIME => {
            match expect_vr(header, &[*b"DS"]).and_then(|()| decode_optional_ds(value, "EchoTime"))
            {
                Ok(value) => fields.top_descriptors.echo_time = value,
                Err(err) => fields.warnings.push(optional_warning("EchoTime", &err)),
            }
        }
        TAG_EFFECTIVE_ECHO_TIME => {
            match expect_vr(header, &[*b"FD"])
                .and_then(|()| decode_optional_fd(value, "EffectiveEchoTime", header.order))
            {
                Ok(value) => fields.top_descriptors.effective_echo_time = value,
                Err(err) => fields
                    .warnings
                    .push(optional_warning("EffectiveEchoTime", &err)),
            }
        }
        TAG_ECHO_NUMBERS => {
            match expect_vr(header, &[*b"IS"])
                .and_then(|()| decode_optional_text(value, "EchoNumbers"))
            {
                Ok(value) => fields.top_descriptors.echo_numbers = value.map(Arc::from),
                Err(err) => fields.warnings.push(optional_warning("EchoNumbers", &err)),
            }
        }
        TAG_INVERSION_TIME => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "InversionTime"))
            {
                Ok(value) => fields.top_descriptors.inversion_time = value,
                Err(err) => fields
                    .warnings
                    .push(optional_warning("InversionTime", &err)),
            }
        }
        TAG_DIFFUSION_B_VALUE => {
            match expect_vr(header, &[*b"FD"])
                .and_then(|()| decode_optional_fd(value, "DiffusionBValue", header.order))
            {
                Ok(value) => fields.top_descriptors.diffusion_b_value = value,
                Err(err) => fields
                    .warnings
                    .push(optional_warning("DiffusionBValue", &err)),
            }
        }
        TAG_DIFFUSION_GRADIENT_ORIENTATION => {
            match expect_vr(header, &[*b"FD"]).and_then(|()| {
                decode_optional_fd_vec3(value, "DiffusionGradientOrientation", header.order)
            }) {
                Ok(value) => fields.top_descriptors.diffusion_gradient_orientation = value,
                Err(err) => fields
                    .warnings
                    .push(optional_warning("DiffusionGradientOrientation", &err)),
            }
        }
        TAG_ACQUISITION_NUMBER => {
            match expect_vr(header, &[*b"IS"])
                .and_then(|()| decode_optional_text(value, "AcquisitionNumber"))
            {
                Ok(value) => fields.top_descriptors.acquisition_number = value.map(Arc::from),
                Err(err) => fields
                    .warnings
                    .push(optional_warning("AcquisitionNumber", &err)),
            }
        }
        TAG_TEMPORAL_POSITION_IDENTIFIER => {
            match expect_vr(header, &[*b"IS"])
                .and_then(|()| decode_optional_text(value, "TemporalPositionIdentifier"))
            {
                Ok(value) => {
                    fields.top_descriptors.temporal_position_identifier = value.map(Arc::from)
                }
                Err(err) => fields
                    .warnings
                    .push(optional_warning("TemporalPositionIdentifier", &err)),
            }
        }
        TAG_TEMPORAL_POSITION_INDEX => {
            match expect_vr(header, &[*b"UL"])
                .and_then(|()| decode_single_u32(value, "TemporalPositionIndex", header.order))
            {
                Ok(value) => fields.top_descriptors.temporal_position_index = Some(value),
                Err(err) => fields
                    .warnings
                    .push(optional_warning("TemporalPositionIndex", &err)),
            }
        }
        TAG_STACK_ID => {
            match expect_vr(header, &[*b"SH"]).and_then(|()| decode_optional_text(value, "StackID"))
            {
                Ok(value) => fields.top_descriptors.stack_id = value.map(Arc::from),
                Err(err) => fields.warnings.push(optional_warning("StackID", &err)),
            }
        }
        TAG_IN_STACK_POSITION_NUMBER => {
            match expect_vr(header, &[*b"UL"])
                .and_then(|()| decode_single_u32(value, "InStackPositionNumber", header.order))
            {
                Ok(value) => fields.top_descriptors.in_stack_position = Some(value),
                Err(err) => fields
                    .warnings
                    .push(optional_warning("InStackPositionNumber", &err)),
            }
        }
        TAG_DIMENSION_INDEX_VALUES => {
            match expect_vr(header, &[*b"UL"])
                .and_then(|()| decode_u32_list(value, "DimensionIndexValues", header.order))
            {
                Ok(value) => fields.top_descriptors.dimension_index_values = Some(value),
                Err(err) => fields
                    .warnings
                    .push(optional_warning("DimensionIndexValues", &err)),
            }
        }
        TAG_FRAME_REFERENCE_TIME => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "FrameReferenceTime"))
            {
                Ok(value) => fields.top_descriptors.frame_reference_time = value,
                Err(err) => fields
                    .warnings
                    .push(optional_warning("FrameReferenceTime", &err)),
            }
        }
        TAG_TRIGGER_TIME => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "TriggerTime"))
            {
                Ok(value) => fields.top_descriptors.trigger_time = value,
                Err(err) => fields.warnings.push(optional_warning("TriggerTime", &err)),
            }
        }
        // In order of preference, as tags are in order.
        TAG_RECOMMENDED_FRAME_RATE | TAG_CINE_RATE | TAG_FRAME_TIME | TAG_FRAME_TIME_VECTOR => {
            match expect_vr(header, &[*b"IS", *b"DS"])
                .and_then(|()| decode_frame_rate(header.tag, value))
            {
                Ok(rate) => fields.frames_per_second = fields.frames_per_second.or(rate),
                Err(err) => fields.warnings.push(optional_warning("frame rate", &err)),
            }
        }
        TAG_CARDIAC_CYCLE_POSITION => {
            match expect_vr(header, &[*b"CS"])
                .and_then(|()| decode_optional_text(value, "CardiacCyclePosition"))
            {
                Ok(value) => fields.top_descriptors.cardiac_cycle_position = value.map(Arc::from),
                Err(err) => fields
                    .warnings
                    .push(optional_warning("CardiacCyclePosition", &err)),
            }
        }
        TAG_PALETTE_RED_DESCRIPTOR => {
            expect_vr(header, &[*b"US", *b"SS", *b"OW"])?;
            let descriptor =
                decode_palette_descriptor(header, value, "RedPaletteColorLookupTableDescriptor")?;
            RawFields::set(
                &mut fields.palette_red_descriptor,
                descriptor,
                header.tag,
                "RedPaletteColorLookupTableDescriptor",
            )?;
        }
        TAG_PALETTE_GREEN_DESCRIPTOR => {
            expect_vr(header, &[*b"US", *b"SS", *b"OW"])?;
            let descriptor =
                decode_palette_descriptor(header, value, "GreenPaletteColorLookupTableDescriptor")?;
            RawFields::set(
                &mut fields.palette_green_descriptor,
                descriptor,
                header.tag,
                "GreenPaletteColorLookupTableDescriptor",
            )?;
        }
        TAG_PALETTE_BLUE_DESCRIPTOR => {
            expect_vr(header, &[*b"US", *b"SS", *b"OW"])?;
            let descriptor =
                decode_palette_descriptor(header, value, "BluePaletteColorLookupTableDescriptor")?;
            RawFields::set(
                &mut fields.palette_blue_descriptor,
                descriptor,
                header.tag,
                "BluePaletteColorLookupTableDescriptor",
            )?;
        }
        TAG_PALETTE_RED_DATA => {
            expect_vr(header, &[*b"OB", *b"OW"])?;
            let data = decode_palette_data(header, value, "RedPaletteColorLookupTableData")?;
            RawFields::set(
                &mut fields.palette_red_data,
                data,
                header.tag,
                "RedPaletteColorLookupTableData",
            )?;
        }
        TAG_PALETTE_GREEN_DATA => {
            expect_vr(header, &[*b"OB", *b"OW"])?;
            let data = decode_palette_data(header, value, "GreenPaletteColorLookupTableData")?;
            RawFields::set(
                &mut fields.palette_green_data,
                data,
                header.tag,
                "GreenPaletteColorLookupTableData",
            )?;
        }
        TAG_PALETTE_BLUE_DATA => {
            expect_vr(header, &[*b"OB", *b"OW"])?;
            let data = decode_palette_data(header, value, "BluePaletteColorLookupTableData")?;
            RawFields::set(
                &mut fields.palette_blue_data,
                data,
                header.tag,
                "BluePaletteColorLookupTableData",
            )?;
        }
        TAG_MOSAIC_COUNT => match decode_mosaic_count(header, value) {
            Ok(Some(count)) => fields.mosaic_count = Some(count),
            Ok(None) => {}
            Err(err) => fields
                .warnings
                .push(optional_warning("NumberOfImagesInMosaic", &err)),
        },
        TAG_CSA_IMAGE_HEADER => {
            fields.csa_image_info = Some(parse_csa_info(value));
        }
        TAG_CSA_SERIES_HEADER => {
            fields.csa_series_info = Some(parse_csa_info(value));
        }
        _ => take_detail(&mut fields.details, &mut fields.warnings, header, value),
    }
    Ok(())
}
