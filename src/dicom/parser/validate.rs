use crate::dicom::jpeg_dct::{JpegDctInfo, validate_jpeg_dct_frames};
use crate::dicom::jpeg_lossless::{JpegLosslessInfo, validate_jpeg_lossless_frames};
use crate::dicom::jpeg_ls::{JpegLsInfo, validate_jpeg_ls_frames};
use crate::dicom::jpeg2000::{Jpeg2000Info, validate_jpeg2000_frames};
use crate::dicom::uncompressed_encap::validate_uncompressed_encapsulated_frames;
use crate::error::Error;

use super::elements::defined_pixel_bytes;
use super::metadata::{
    bytes_digest, frame_metadata_from_group, hash_digest_bytes, is_known_non_image_sop_class,
    is_non_image_object, is_standard_image_sop_class, push_unique_warnings,
    raw_metadata_heap_bytes, resolve_enhanced_frames, top_level_functional_group,
    validate_uncompressed_pixel_data,
};
use super::mosaic::{detect_mosaic, offset_position};
use super::primitives::parse_error;
use super::tags::*;
use super::types::{
    FrameMetadata, PaletteChannel, PaletteColorLut, PhotometricInterpretation, PixelDataRaw,
    RawFields, TransferSyntax, ValidatedImage,
};

fn build_palette_channel(
    descriptor: Option<[u16; 3]>,
    data: Option<Vec<u16>>,
    name: &str,
) -> Result<PaletteChannel, Error> {
    let descriptor = descriptor.ok_or_else(|| {
        Error::Unsupported(format!(
            "PALETTE COLOR {name} Palette Color Lookup Table Descriptor is missing; PALETTE COLOR without complete palette LUT metadata is not supported"
        ))
    })?;
    let data = data.ok_or_else(|| {
        Error::Unsupported(format!(
            "PALETTE COLOR {name} Palette Color Lookup Table Data is missing; PALETTE COLOR without LUT data is not supported"
        ))
    })?;
    let declared_entries = usize::from(descriptor[0]);
    let entry_count = if declared_entries == 0 {
        65_536
    } else {
        declared_entries
    };
    let bits_per_entry = descriptor[2];
    if bits_per_entry != 8 && bits_per_entry != 16 {
        return Err(Error::Unsupported(format!(
            "PALETTE COLOR {name} palette LUT bits per entry {bits_per_entry} is not supported; only 8 and 16 bits per entry are supported"
        )));
    }
    if data.len() < entry_count {
        return Err(parse_error(format!(
            "PALETTE COLOR {name} palette LUT has {} entries, descriptor declares {entry_count}",
            data.len()
        )));
    }
    let mut values = data;
    values.truncate(entry_count);
    Ok(PaletteChannel {
        first_mapped_value: i32::from(descriptor[1]),
        bits_per_entry: bits_per_entry as u8,
        values,
    })
}

fn build_palette(fields: &RawFields) -> Result<PaletteColorLut, Error> {
    Ok(PaletteColorLut {
        red: build_palette_channel(
            fields.palette_red_descriptor,
            fields.palette_red_data.clone(),
            "Red",
        )?,
        green: build_palette_channel(
            fields.palette_green_descriptor,
            fields.palette_green_data.clone(),
            "Green",
        )?,
        blue: build_palette_channel(
            fields.palette_blue_descriptor,
            fields.palette_blue_data.clone(),
            "Blue",
        )?,
    })
}

/// Whether an image must say where it lies in the patient.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Geometry {
    /// Grayscale images without position, orientation or spacing are errors.
    Required,
    /// Read the picture only; `has_geometry` is false. For radiographs and
    /// other images that are complete without a position.
    Ignored,
}

/// How much a file may lack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reading {
    pub(crate) geometry: Geometry,
    /// Whether to repair what other programs also forgive.
    pub(crate) lenient: bool,
}

impl Reading {
    pub(crate) const STRICT: Self = Self {
        geometry: Geometry::Required,
        lenient: false,
    };
    /// From the strictest to the most tolerant.
    pub(crate) const ALL: [Self; 4] = [
        Self::STRICT,
        Self {
            geometry: Geometry::Ignored,
            lenient: false,
        },
        Self {
            geometry: Geometry::Required,
            lenient: true,
        },
        Self {
            geometry: Geometry::Ignored,
            lenient: true,
        },
    ];
}

pub(super) fn validate_image_fields(
    transfer_syntax: TransferSyntax,
    fields: RawFields,
    validate_payload_structure: bool,
    geometry: Geometry,
    memory_budget_bytes: usize,
    data: &[u8],
) -> Result<ValidatedImage, Error> {
    if let Some(sop_class) = fields.sop_class_uid.as_deref()
        && is_known_non_image_sop_class(sop_class)
    {
        return Err(Error::NotImage(format!(
            "SOP Class UID {sop_class} identifies a non-image DICOM object (not a supported grayscale image)"
        )));
    }
    if fields.pixel_data.is_none() {
        let sop_class = fields.sop_class_uid.as_deref();
        let non_image = match sop_class {
            Some(uid) => !is_standard_image_sop_class(uid),
            None => is_non_image_object(&fields),
        };
        if non_image {
            let detail = sop_class
                .map(|uid| format!(" (SOP Class UID {uid})"))
                .unwrap_or_default();
            return Err(Error::NotImage(format!(
                "missing PixelData (7FE0,0010); file is not a supported DICOM image object{detail}"
            )));
        }
        return Err(parse_error(
            "missing PixelData (7FE0,0010); file is not a supported image object",
        ));
    }
    if fields.has_modality_lut_sequence {
        return Err(Error::Unsupported(
            "Modality LUT Sequence (0028,3000) is not supported; refusing to report un-LUTed values"
                .to_string(),
        ));
    }
    let number_of_frames = fields.number_of_frames.unwrap_or(1);
    let has_functional_groups = fields.has_enhanced_functional_groups;
    let photometric_text = fields
        .photometric_interpretation
        .as_deref()
        .unwrap_or("MONOCHROME2")
        .trim()
        .to_ascii_uppercase();
    let photometric = match photometric_text.as_str() {
        "" | "MONOCHROME2" => PhotometricInterpretation::Monochrome2,
        "MONOCHROME1" => PhotometricInterpretation::Monochrome1,
        "RGB" => PhotometricInterpretation::Rgb,
        "YBR_FULL" => PhotometricInterpretation::YbrFull,
        "YBR_FULL_422" => PhotometricInterpretation::YbrFull422,
        "YBR_RCT" => PhotometricInterpretation::YbrRct,
        "YBR_ICT" => PhotometricInterpretation::YbrIct,
        "PALETTE COLOR" => PhotometricInterpretation::PaletteColor,
        other => {
            return Err(Error::Unsupported(format!(
                "PhotometricInterpretation '{other}' is not supported; supported photometric interpretations are MONOCHROME1, MONOCHROME2, RGB, YBR_FULL, YBR_FULL_422, YBR_RCT, YBR_ICT, and PALETTE COLOR"
            )));
        }
    };
    let is_color = photometric.is_color();
    let is_jpeg2000 = matches!(
        transfer_syntax,
        TransferSyntax::Jpeg2000Lossless | TransferSyntax::Jpeg2000
    );
    if is_jpeg2000
        && is_color
        && matches!(
            photometric,
            PhotometricInterpretation::YbrFull422 | PhotometricInterpretation::PaletteColor
        )
    {
        return Err(Error::Unsupported(format!(
            "color/colour PhotometricInterpretation '{}' with JPEG 2000 is not supported; JPEG 2000 color supports RGB and YBR_FULL with three full-resolution components",
            photometric.as_str()
        )));
    }
    if !is_jpeg2000
        && matches!(
            photometric,
            PhotometricInterpretation::YbrRct | PhotometricInterpretation::YbrIct
        )
    {
        return Err(Error::Unsupported(format!(
            "PhotometricInterpretation '{}' is only supported with JPEG 2000",
            photometric.as_str()
        )));
    }
    if is_color
        && matches!(
            transfer_syntax,
            TransferSyntax::RleLossless
                | TransferSyntax::JpegBaseline
                | TransferSyntax::JpegExtended
                | TransferSyntax::JpegLsLossless
                | TransferSyntax::JpegLsNearLossless
                | TransferSyntax::JpegLosslessProcess14
                | TransferSyntax::JpegLosslessSv1
        )
    {
        return Err(Error::Unsupported(format!(
            "color/colour PhotometricInterpretation '{}' with transfer syntax {} is not supported; color images are supported only with uncompressed transfer syntaxes",
            photometric.as_str(),
            transfer_syntax.uid()
        )));
    }
    if !has_functional_groups
        && number_of_frames > 1
        && !is_color
        && geometry == Geometry::Required
        && (fields.pixel_spacing.is_none()
            || fields.image_position.is_none()
            || fields.image_orientation.is_none())
    {
        return Err(Error::Unsupported(format!(
            "multi-frame DICOM without per-frame image positions (for example legacy ultrasound or XA multi-frame, NumberOfFrames={number_of_frames}) is not supported; enhanced multi-frame objects with per-frame functional groups are supported"
        )));
    }
    let per_frame_mismatch = has_functional_groups
        && ((fields.seen_per_frame_functional_groups
            && fields.per_frame_functional_groups.len() != number_of_frames)
            || (number_of_frames > 1
                && fields.per_frame_functional_groups.len() != number_of_frames));
    if per_frame_mismatch {
        return Err(Error::Unsupported(format!(
            "enhanced multi-frame DICOM NumberOfFrames={number_of_frames} does not match the {} PerFrameFunctionalGroupsSequence item(s); not supported",
            fields.per_frame_functional_groups.len()
        )));
    }
    let series_uid = fields
        .series_uid
        .clone()
        .ok_or_else(|| parse_error("missing SeriesInstanceUID (0020,000E)"))?;
    if series_uid.is_empty() {
        return Err(parse_error("SeriesInstanceUID (0020,000E) is empty"));
    }
    let modality = fields
        .modality
        .clone()
        .ok_or_else(|| parse_error("missing Modality (0008,0060)"))?;
    if modality.is_empty() {
        return Err(parse_error("Modality (0008,0060) is empty"));
    }
    let rows = fields
        .rows
        .ok_or_else(|| parse_error("missing Rows (0028,0010)"))?;
    let cols = fields
        .cols
        .ok_or_else(|| parse_error("missing Columns (0028,0011)"))?;
    let bits_allocated = fields
        .bits_allocated
        .ok_or_else(|| parse_error("missing BitsAllocated (0028,0100)"))?;
    if bits_allocated != 8 && bits_allocated != 16 {
        return Err(Error::Unsupported(format!(
            "BitsAllocated={bits_allocated} is not supported; only 8 and 16 are supported"
        )));
    }
    let samples_per_pixel = fields.samples_per_pixel.unwrap_or(1);
    match photometric {
        PhotometricInterpretation::Monochrome1 | PhotometricInterpretation::Monochrome2 => {
            if samples_per_pixel != 1 {
                return Err(Error::Unsupported(format!(
                    "SamplesPerPixel={samples_per_pixel} is not supported for grayscale data; only single-sample grayscale is supported, while color/multi-sample pixel data requires RGB, YBR_FULL, YBR_FULL_422, or PALETTE COLOR"
                )));
            }
        }
        PhotometricInterpretation::Rgb
        | PhotometricInterpretation::YbrFull
        | PhotometricInterpretation::YbrFull422
        | PhotometricInterpretation::YbrRct
        | PhotometricInterpretation::YbrIct => {
            if samples_per_pixel != 3 {
                return Err(Error::Unsupported(format!(
                    "SamplesPerPixel={samples_per_pixel} is not supported for PhotometricInterpretation '{}'; RGB/YBR color requires 3 samples per pixel",
                    photometric.as_str()
                )));
            }
        }
        PhotometricInterpretation::PaletteColor => {
            if samples_per_pixel != 1 {
                return Err(Error::Unsupported(format!(
                    "SamplesPerPixel={samples_per_pixel} is not supported for PhotometricInterpretation 'PALETTE COLOR'; palette color requires 1 sample per pixel (a palette index)"
                )));
            }
        }
    }
    let monochrome1 = photometric == PhotometricInterpretation::Monochrome1;
    let pixel_representation = fields.pixel_representation.unwrap_or(0);
    if pixel_representation > 1 {
        return Err(parse_error(format!(
            "PixelRepresentation must be 0 or 1, found {pixel_representation}"
        )));
    }
    if is_color && pixel_representation != 0 && !is_jpeg2000 {
        return Err(Error::Unsupported(
            "signed color/colour pixel data (PixelRepresentation=1) is not supported; color channels must be unsigned"
                .to_string(),
        ));
    }
    if matches!(
        photometric,
        PhotometricInterpretation::Rgb
            | PhotometricInterpretation::YbrFull
            | PhotometricInterpretation::YbrFull422
            | PhotometricInterpretation::YbrRct
            | PhotometricInterpretation::YbrIct
    ) && bits_allocated != 8
        && !is_jpeg2000
    {
        return Err(Error::Unsupported(format!(
            "BitsAllocated={bits_allocated} color/colour pixel data is not supported; RGB/YBR color requires 8-bit samples"
        )));
    }
    let planar_configuration = if is_color {
        let configured = fields.planar_configuration.unwrap_or(0);
        if configured > 1 {
            return Err(parse_error(format!(
                "PlanarConfiguration must be 0 or 1, found {configured}"
            )));
        }
        configured as u8
    } else {
        0
    };
    let palette_color = if photometric == PhotometricInterpretation::PaletteColor {
        Some(build_palette(&fields)?)
    } else {
        None
    };
    let bits_stored = fields.bits_stored.unwrap_or(bits_allocated);
    if bits_stored == 0 || bits_stored > bits_allocated {
        return Err(parse_error(format!(
            "BitsStored={bits_stored} must be in 1..={bits_allocated}"
        )));
    }
    let high_bit = fields.high_bit.unwrap_or(bits_stored - 1);
    if high_bit != bits_stored - 1 {
        return Err(parse_error(format!(
            "HighBit={high_bit} must equal BitsStored-1 ({})",
            bits_stored - 1
        )));
    }
    if number_of_frames > MAX_FRAMES {
        return Err(Error::over_limit(format!(
            "NumberOfFrames={number_of_frames} exceeds the maximum supported frame count of {MAX_FRAMES}"
        )));
    }
    let samples_per_frame = rows
        .checked_mul(cols)
        .ok_or_else(|| parse_error("Rows*Columns overflow"))?;
    let decoded_channels = if is_color { 3usize } else { 1usize };
    let decoded_samples_per_frame = samples_per_frame
        .checked_mul(decoded_channels)
        .ok_or_else(|| parse_error("decoded frame sample count overflow"))?;
    if decoded_samples_per_frame > MAX_SAMPLES_PER_FRAME {
        let message = format!(
            "frame sample count {decoded_samples_per_frame} exceeds the per-frame safety limit of {MAX_SAMPLES_PER_FRAME} samples"
        );
        // Uncompressed samples that are not in the file: the size is wrong.
        let missing = matches!(&fields.pixel_data, Some(PixelDataRaw::Defined { len, .. })
            if *len < samples_per_frame);
        return Err(if missing {
            parse_error(message)
        } else {
            Error::over_limit(message)
        });
    }
    let total_samples = decoded_samples_per_frame
        .checked_mul(number_of_frames)
        .ok_or_else(|| parse_error("pixel sample count overflow"))?;
    let sample_bytes = total_samples
        .checked_mul(BYTES_PER_COMPACT_SAMPLE)
        .ok_or_else(|| parse_error("decoded pixel memory requirement overflow"))?;
    let metadata_bytes = number_of_frames
        .checked_mul(std::mem::size_of::<FrameMetadata>())
        .and_then(|bytes| bytes.checked_mul(2))
        .ok_or_else(|| parse_error("frame metadata memory requirement overflow"))?;
    let extra_metadata_bytes = raw_metadata_heap_bytes(&fields, number_of_frames);
    let required_bytes = sample_bytes
        .checked_add(metadata_bytes)
        .and_then(|bytes| bytes.checked_add(extra_metadata_bytes))
        .ok_or_else(|| parse_error("decoded memory requirement overflow"))?;
    if required_bytes > memory_budget_bytes {
        return Err(Error::over_limit(format!(
            "decoded pixel memory requirement {required_bytes} bytes for the declared frames exceeds the configured memory budget limit of {memory_budget_bytes} bytes; set VOXEL_DECODE_MEMORY_MB to adjust the limit"
        )));
    }
    let signed = pixel_representation == 1;
    let lossy_image_compression = fields.lossy_image_compression.unwrap_or(false);
    let swap_8bit_ow = transfer_syntax == TransferSyntax::ExplicitVrBigEndian
        && bits_allocated == 8
        && fields.pixel_data_ow;
    let pixel_data_ref = fields
        .pixel_data
        .as_ref()
        .ok_or_else(|| parse_error("missing PixelData (7FE0,0010)"))?;
    let bytes_per_sample = usize::from(bits_allocated / 8);
    let expected_frame_bytes = match photometric {
        PhotometricInterpretation::YbrFull422 => {
            let pairs = cols.div_ceil(2);
            if planar_configuration == 0 {
                rows.checked_mul(pairs)
                    .and_then(|value| value.checked_mul(4))
                    .ok_or_else(|| parse_error("frame byte count overflow"))?
            } else {
                rows.checked_mul(cols)
                    .and_then(|luma| {
                        rows.checked_mul(pairs)
                            .and_then(|chroma| chroma.checked_mul(2))
                            .and_then(|chroma| luma.checked_add(chroma))
                    })
                    .ok_or_else(|| parse_error("frame byte count overflow"))?
            }
        }
        _ => samples_per_frame
            .checked_mul(samples_per_pixel)
            .and_then(|value| value.checked_mul(bytes_per_sample))
            .ok_or_else(|| parse_error("frame byte count overflow"))?,
    };
    let expected_total_bytes = expected_frame_bytes
        .checked_mul(number_of_frames)
        .ok_or_else(|| parse_error("PixelData byte count overflow"))?;
    match (transfer_syntax, pixel_data_ref) {
        (TransferSyntax::RleLossless, PixelDataRaw::Defined { .. }) => {
            return Err(parse_error(
                "RLE Lossless requires encapsulated Pixel Data with undefined length",
            ));
        }
        (
            TransferSyntax::JpegLosslessProcess14 | TransferSyntax::JpegLosslessSv1,
            PixelDataRaw::Defined { .. },
        ) => {
            return Err(parse_error(
                "JPEG Lossless requires encapsulated Pixel Data with undefined length",
            ));
        }
        (
            TransferSyntax::JpegBaseline | TransferSyntax::JpegExtended,
            PixelDataRaw::Defined { .. },
        ) => {
            return Err(parse_error(
                "JPEG Baseline/Extended requires encapsulated Pixel Data with undefined length",
            ));
        }
        (
            TransferSyntax::JpegLsLossless | TransferSyntax::JpegLsNearLossless,
            PixelDataRaw::Defined { .. },
        ) => {
            return Err(parse_error(
                "JPEG-LS requires encapsulated Pixel Data with undefined length",
            ));
        }
        (
            TransferSyntax::Jpeg2000Lossless | TransferSyntax::Jpeg2000,
            PixelDataRaw::Defined { .. },
        ) => {
            return Err(parse_error(
                "JPEG 2000 requires encapsulated Pixel Data with undefined length",
            ));
        }
        (
            TransferSyntax::ExplicitVrLittleEndian
            | TransferSyntax::ImplicitVrLittleEndian
            | TransferSyntax::ExplicitVrBigEndian
            | TransferSyntax::DeflatedExplicitVrLittleEndian,
            PixelDataRaw::Encapsulated { .. },
        ) => {
            return Err(Error::Unsupported(
                "encapsulated Pixel Data requires an encapsulated transfer syntax (Encapsulated Uncompressed, RLE Lossless, or JPEG)"
                    .to_string(),
            ));
        }
        (
            TransferSyntax::ExplicitVrLittleEndian
            | TransferSyntax::ImplicitVrLittleEndian
            | TransferSyntax::ExplicitVrBigEndian
            | TransferSyntax::DeflatedExplicitVrLittleEndian,
            PixelDataRaw::Defined { .. },
        ) => {
            let bytes = defined_pixel_bytes(pixel_data_ref, data)?;
            validate_uncompressed_pixel_data(
                bytes,
                expected_total_bytes,
                rows,
                cols,
                number_of_frames,
            )?;
        }
        (TransferSyntax::RleLossless, PixelDataRaw::Encapsulated { fragments, .. }) => {
            if validate_payload_structure && fragments.is_empty() {
                return Err(parse_error(
                    "encapsulated RLE Pixel Data contains no pixel fragments",
                ));
            }
        }
        (
            TransferSyntax::EncapsulatedUncompressedExplicitVrLittleEndian,
            PixelDataRaw::Defined { .. },
        ) => {
            return Err(parse_error(
                "Encapsulated Uncompressed Explicit VR Little Endian requires encapsulated Pixel Data with undefined length",
            ));
        }
        (
            TransferSyntax::EncapsulatedUncompressedExplicitVrLittleEndian,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            validate_uncompressed_encapsulated_frames(
                number_of_frames,
                expected_frame_bytes,
                bot,
                fragments,
            )?;
        }
        (
            TransferSyntax::JpegLosslessProcess14 | TransferSyntax::JpegLosslessSv1,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            if validate_payload_structure {
                let info = JpegLosslessInfo {
                    frames: number_of_frames,
                    rows,
                    cols,
                    bits_allocated,
                    bits_stored,
                    signed,
                };
                validate_jpeg_lossless_frames(&info, bot, fragments)?;
            }
        }
        (
            TransferSyntax::JpegBaseline | TransferSyntax::JpegExtended,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            if validate_payload_structure {
                let info = JpegDctInfo {
                    frames: number_of_frames,
                    rows,
                    cols,
                    bits_allocated,
                    bits_stored,
                    signed,
                    extended: transfer_syntax == TransferSyntax::JpegExtended,
                };
                validate_jpeg_dct_frames(&info, bot, fragments)?;
            }
        }
        (
            TransferSyntax::JpegLsLossless | TransferSyntax::JpegLsNearLossless,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            if validate_payload_structure {
                let info = JpegLsInfo {
                    frames: number_of_frames,
                    rows,
                    cols,
                    bits_allocated,
                    bits_stored,
                    signed,
                    near_allowed: transfer_syntax == TransferSyntax::JpegLsNearLossless,
                };
                validate_jpeg_ls_frames(&info, bot, fragments)?;
            }
        }
        (
            TransferSyntax::Jpeg2000Lossless | TransferSyntax::Jpeg2000,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            if validate_payload_structure {
                let info = Jpeg2000Info {
                    frames: number_of_frames,
                    rows,
                    cols,
                    samples_per_pixel,
                    bits_allocated,
                    signed,
                    lossless_syntax: transfer_syntax == TransferSyntax::Jpeg2000Lossless,
                    ybr_full: photometric == PhotometricInterpretation::YbrFull,
                };
                validate_jpeg2000_frames(&info, bot, fragments)?;
            }
        }
    }
    let mut logical_rows = rows;
    let mut logical_cols = cols;
    let mut logical_number_of_frames = number_of_frames;
    let mut mosaic = None;
    let ignore_geometry = geometry == Geometry::Ignored;
    let may_lack_geometry = is_color || ignore_geometry;
    let has_geometry = !ignore_geometry
        && (!is_color
            || (fields.pixel_spacing.is_some()
                && fields.image_position.is_some()
                && fields.image_orientation.is_some()));
    let frame_metadata = if has_functional_groups {
        resolve_enhanced_frames(&fields, number_of_frames, may_lack_geometry)?
    } else {
        let template = frame_metadata_from_group(
            &top_level_functional_group(&fields),
            None,
            may_lack_geometry,
        )?;
        let detected_mosaic = if may_lack_geometry {
            None
        } else {
            detect_mosaic(&fields, rows, cols, number_of_frames, &template)?
        };
        if let Some(spec) = detected_mosaic {
            logical_rows = spec.tile_rows;
            logical_cols = spec.tile_cols;
            logical_number_of_frames = spec.slices;
            let mut frames_metadata = Vec::with_capacity(spec.slices);
            for index in 0..spec.slices {
                let mut metadata = template.clone();
                metadata.image_position = offset_position(
                    spec.first_tile_origin,
                    spec.slice_step,
                    index as f64 * spec.spacing_mm,
                );
                metadata.spacing_between_slices_mm = Some(spec.spacing_mm);
                frames_metadata.push(metadata);
            }
            mosaic = Some(spec);
            frames_metadata
        } else {
            vec![template; number_of_frames]
        }
    };
    let digest_params = [
        logical_rows as u64,
        logical_cols as u64,
        u64::from(bits_allocated),
        u64::from(bits_stored),
        u64::from(high_bit),
        u64::from(pixel_representation),
    ];
    let stored_pixel_digests: Vec<Option<u128>> =
        match (transfer_syntax, pixel_data_ref, number_of_frames) {
            (
                TransferSyntax::ExplicitVrLittleEndian
                | TransferSyntax::ImplicitVrLittleEndian
                | TransferSyntax::ExplicitVrBigEndian
                | TransferSyntax::DeflatedExplicitVrLittleEndian,
                PixelDataRaw::Defined { .. },
                frame_count,
            ) => {
                let bytes = defined_pixel_bytes(pixel_data_ref, data)?;
                let frame_bytes = expected_frame_bytes;
                (0..frame_count)
                    .map(|frame_index| {
                        let start = frame_index.checked_mul(frame_bytes)?;
                        let end = start.checked_add(frame_bytes)?;
                        let frame_bytes = bytes.get(start..end)?;
                        Some(bytes_digest(&[frame_bytes], &digest_params))
                    })
                    .collect()
            }
            (transfer_syntax, PixelDataRaw::Encapsulated { fragments, .. }, frame_count) => {
                if frame_count == 1 {
                    let mut hash = (
                        0xcbff_2c9f_8422_2325_u64 ^ u64::from(bits_allocated),
                        0x243f_6a88_85a3_08d3_u64 ^ u64::from(bits_stored),
                    );
                    for &param in &digest_params {
                        hash_digest_bytes(&mut hash, &param.to_le_bytes());
                    }
                    hash_digest_bytes(&mut hash, transfer_syntax.uid().as_bytes());
                    for fragment in fragments {
                        hash_digest_bytes(&mut hash, &fragment.data);
                    }
                    vec![Some((u128::from(hash.0) << 64) | u128::from(hash.1))]
                } else {
                    vec![None; frame_count]
                }
            }
            _ => vec![None; number_of_frames],
        };
    let pixel_digests = if let Some(spec) = &mosaic {
        match (transfer_syntax, pixel_data_ref) {
            (
                TransferSyntax::ExplicitVrLittleEndian
                | TransferSyntax::ImplicitVrLittleEndian
                | TransferSyntax::ExplicitVrBigEndian
                | TransferSyntax::DeflatedExplicitVrLittleEndian,
                PixelDataRaw::Defined { .. },
            ) => {
                let bytes = defined_pixel_bytes(pixel_data_ref, data)?;
                let bytes_per_sample = usize::from(bits_allocated / 8);
                let row_bytes = spec
                    .tile_cols
                    .checked_mul(bytes_per_sample)
                    .ok_or_else(|| parse_error("mosaic tile row byte count overflow"))?;
                let mut digests = Vec::with_capacity(spec.slices);
                for slice_index in 0..spec.slices {
                    let tile_row = slice_index / spec.grid;
                    let tile_col = slice_index % spec.grid;
                    let mut hash = (0xcbf2_9ce4_8422_2325_u64, 0x243f_6a88_85a3_08d3_u64);
                    for &param in &digest_params {
                        hash_digest_bytes(&mut hash, &param.to_le_bytes());
                    }
                    for row in 0..spec.tile_rows {
                        let stored_row = tile_row * spec.tile_rows + row;
                        let start = stored_row
                            .checked_mul(cols)
                            .and_then(|base| base.checked_add(tile_col * spec.tile_cols))
                            .and_then(|base| base.checked_mul(bytes_per_sample))
                            .ok_or_else(|| parse_error("mosaic tile byte offset overflow"))?;
                        let end = start
                            .checked_add(row_bytes)
                            .ok_or_else(|| parse_error("mosaic tile byte end overflow"))?;
                        let row_slice = bytes
                            .get(start..end)
                            .ok_or_else(|| parse_error("mosaic tile exceeds PixelData bounds"))?;
                        hash_digest_bytes(&mut hash, row_slice);
                    }
                    digests.push(Some((u128::from(hash.0) << 64) | u128::from(hash.1)));
                }
                digests
            }
            _ => stored_pixel_digests.first().copied().flatten().map_or_else(
                || vec![None; spec.slices],
                |digest| vec![Some(digest); spec.slices],
            ),
        }
    } else {
        stored_pixel_digests
    };
    if let Some(spec) = &mosaic {
        let logical_metadata_bytes = spec
            .slices
            .checked_mul(std::mem::size_of::<FrameMetadata>())
            .and_then(|bytes| bytes.checked_mul(2))
            .ok_or_else(|| parse_error("mosaic frame metadata memory requirement overflow"))?;
        let required = required_bytes
            .checked_add(logical_metadata_bytes)
            .ok_or_else(|| parse_error("mosaic memory requirement overflow"))?;
        if required > memory_budget_bytes {
            return Err(Error::over_limit(format!(
                "decoded memory requirement {required} bytes for the mosaic exceeds the configured memory budget limit of {memory_budget_bytes} bytes; set VOXEL_DECODE_MEMORY_MB to adjust the limit"
            )));
        }
    }
    let first_metadata = frame_metadata
        .first()
        .ok_or_else(|| parse_error("image has no frames"))?;
    let pixel_spacing_mm = first_metadata.pixel_spacing_mm;
    let image_position = first_metadata.image_position;
    let image_orientation = first_metadata.image_orientation;
    let rescale_slope = first_metadata.rescale_slope;
    let rescale_intercept = first_metadata.rescale_intercept;
    let spacing_between_slices_mm = first_metadata.spacing_between_slices_mm;
    let slice_thickness_mm = first_metadata.slice_thickness_mm;
    let window_center = first_metadata.window_center;
    let window_width = first_metadata.window_width;
    let mut dimension_indices = fields.dimension_indices.clone();
    let organization_uid = fields.dimension_organization_uids.first().cloned();
    for definition in &mut dimension_indices {
        if definition.organization_uid.is_none() {
            definition.organization_uid = organization_uid.clone();
        }
    }
    let series_description = fields.series_description.clone();
    let study_uid = fields.study_uid.clone();
    let study_description = fields.study_description.clone();
    let body_part = fields.body_part.clone();
    let image_type: Vec<String> = fields
        .top_descriptors
        .image_type
        .as_deref()
        .map(|values| values.to_vec())
        .filter(|values| !values.is_empty())
        .or_else(|| {
            let values = &first_metadata.image_type;
            (!values.is_empty()).then(|| values.to_vec())
        })
        .unwrap_or_default();
    let mut warnings = fields.warnings.clone();
    push_unique_warnings(&mut warnings, fields.top_descriptors.warnings.clone());
    if let Some(shared) = &fields.shared_functional_groups {
        push_unique_warnings(&mut warnings, shared.warnings.clone());
    }
    for frame in &fields.per_frame_functional_groups {
        push_unique_warnings(&mut warnings, frame.warnings.clone());
    }
    for definition in &fields.dimension_indices {
        push_unique_warnings(&mut warnings, definition.warnings.clone());
    }
    if let Some(spec) = &mosaic {
        push_unique_warnings(
            &mut warnings,
            vec![format!(
                "Siemens mosaic image unpacked into {} slices of {}x{} pixels from a {}x{} stored mosaic",
                spec.slices, spec.tile_rows, spec.tile_cols, rows, cols
            )],
        );
        push_unique_warnings(&mut warnings, spec.assumption_warnings.clone());
    }
    if is_color {
        push_unique_warnings(
            &mut warnings,
            vec![
                "colour image may contain burned-in patient text or annotations (ultrasound/secondary capture); burned-in text is not interpreted or redacted"
                    .to_string(),
            ],
        );
        if !has_geometry {
            push_unique_warnings(
                &mut warnings,
                vec![
                    "colour series has no DICOM geometry (PixelSpacing/ImagePositionPatient/ImageOrientationPatient); it is viewable slice by slice only and is not a measurable volume"
                        .to_string(),
                ],
            );
        }
    }
    let pixel_data = fields
        .pixel_data
        .ok_or_else(|| parse_error("missing PixelData (7FE0,0010)"))?;

    Ok(ValidatedImage {
        transfer_syntax,
        series_uid,
        modality,
        rows,
        cols,
        logical_rows,
        logical_cols,
        logical_number_of_frames,
        samples_per_pixel,
        photometric,
        planar_configuration,
        palette_color,
        has_geometry,
        expected_frame_bytes,
        decoded_samples_per_frame,
        bits_allocated,
        bits_stored,
        high_bit,
        pixel_representation,
        number_of_frames,
        pixel_spacing_mm,
        image_position,
        image_orientation,
        rescale_slope,
        rescale_intercept,
        spacing_between_slices_mm,
        slice_thickness_mm,
        window_center,
        window_width,
        frame_metadata,
        dimension_indices,
        enhanced_multiframe: has_functional_groups,
        series_description,
        study_uid,
        study_description,
        body_part,
        patient_name: fields.patient_name,
        patient_id: fields.patient_id,
        patient_birth_date: fields.patient_birth_date,
        accession_number: fields.accession_number,
        image_type,
        instance_number: fields.instance_number,
        monochrome1,
        lossy_image_compression,
        warnings,
        pixel_digests,
        mosaic,
        pixel_data,
        swap_8bit_ow,
        samples_per_frame,
    })
}
