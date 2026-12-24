use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::dicom::csa::{CsaInfo, parse_csa_info};
use crate::dicom::jpeg_dct::{
    JpegDctInfo, decode_jpeg_dct_frames, decode_jpeg_dct_frames_selected, validate_jpeg_dct_frames,
};
use crate::dicom::jpeg_lossless::{
    JpegLosslessInfo, decode_jpeg_lossless_frames, decode_jpeg_lossless_frames_selected,
    validate_jpeg_lossless_frames,
};
use crate::dicom::jpeg_ls::{
    JpegLsInfo, decode_jpeg_ls_frames, decode_jpeg_ls_frames_selected, validate_jpeg_ls_frames,
};
use crate::dicom::rle::{
    EncapsulatedFragment, decode_rle_frames, decode_rle_frames_selected, decode_sample,
};
use crate::error::Error;

/// Transfer syntaxes supported by this engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferSyntax {
    ExplicitVrLittleEndian,
    ImplicitVrLittleEndian,
    RleLossless,
    JpegBaseline,
    JpegExtended,
    JpegLsLossless,
    JpegLsNearLossless,
    JpegLosslessProcess14,
    JpegLosslessSv1,
}

impl TransferSyntax {
    pub const fn uid(self) -> &'static str {
        match self {
            TransferSyntax::ExplicitVrLittleEndian => "1.2.840.10008.1.2.1",
            TransferSyntax::ImplicitVrLittleEndian => "1.2.840.10008.1.2",
            TransferSyntax::RleLossless => "1.2.840.10008.1.2.5",
            TransferSyntax::JpegBaseline => "1.2.840.10008.1.2.4.50",
            TransferSyntax::JpegExtended => "1.2.840.10008.1.2.4.51",
            TransferSyntax::JpegLsLossless => "1.2.840.10008.1.2.4.80",
            TransferSyntax::JpegLsNearLossless => "1.2.840.10008.1.2.4.81",
            TransferSyntax::JpegLosslessProcess14 => "1.2.840.10008.1.2.4.57",
            TransferSyntax::JpegLosslessSv1 => "1.2.840.10008.1.2.4.70",
        }
    }

    pub const fn is_lossy(self) -> bool {
        matches!(
            self,
            TransferSyntax::JpegBaseline
                | TransferSyntax::JpegExtended
                | TransferSyntax::JpegLsNearLossless
        )
    }

    pub fn from_uid(uid: &str) -> Result<Self, Error> {
        match uid {
            "1.2.840.10008.1.2.1" => Ok(TransferSyntax::ExplicitVrLittleEndian),
            "1.2.840.10008.1.2" => Ok(TransferSyntax::ImplicitVrLittleEndian),
            "1.2.840.10008.1.2.5" => Ok(TransferSyntax::RleLossless),
            "1.2.840.10008.1.2.4.50" => Ok(TransferSyntax::JpegBaseline),
            "1.2.840.10008.1.2.4.51" => Ok(TransferSyntax::JpegExtended),
            "1.2.840.10008.1.2.4.80" => Ok(TransferSyntax::JpegLsLossless),
            "1.2.840.10008.1.2.4.81" => Ok(TransferSyntax::JpegLsNearLossless),
            "1.2.840.10008.1.2.4.57" => Ok(TransferSyntax::JpegLosslessProcess14),
            "1.2.840.10008.1.2.4.70" => Ok(TransferSyntax::JpegLosslessSv1),
            other => Err(Error::Unsupported(format!(
                "unsupported transfer syntax UID {other}; supported transfer syntaxes are \
                 Explicit VR Little Endian (1.2.840.10008.1.2.1), Implicit VR Little Endian \
                 (1.2.840.10008.1.2), RLE Lossless (1.2.840.10008.1.2.5), JPEG Baseline \
                 (1.2.840.10008.1.2.4.50), JPEG Extended Sequential \
                 (1.2.840.10008.1.2.4.51), JPEG-LS Lossless (1.2.840.10008.1.2.4.80), \
                 JPEG-LS Near-Lossless (1.2.840.10008.1.2.4.81), JPEG Lossless Process 14 \
                 (1.2.840.10008.1.2.4.57), and JPEG Lossless SV1 (1.2.840.10008.1.2.4.70)"
            ))),
        }
    }
}

/// One decoded frame of raw integer samples in row-major order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub samples: Vec<i32>,
}

/// Resolved per-frame geometry, rescale, window, and grouping metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameMetadata {
    pub image_position: [f64; 3],
    pub image_orientation: [f64; 6],
    pub pixel_spacing_mm: [f64; 2],
    pub slice_thickness_mm: Option<f64>,
    pub spacing_between_slices_mm: Option<f64>,
    pub rescale_slope: f64,
    pub rescale_intercept: f64,
    pub window_center: Option<f64>,
    pub window_width: Option<f64>,
    pub dimension_index_values: Vec<u32>,
    pub stack_id: Option<Arc<str>>,
    pub in_stack_position: Option<u32>,
    pub temporal_position_index: Option<u32>,
    pub temporal_position_identifier: Option<Arc<str>>,
    pub acquisition_number: Option<Arc<str>>,
    pub acquisition_time: Option<Arc<str>>,
    pub content_time: Option<Arc<str>>,
    pub effective_echo_time: Option<f64>,
    pub echo_time: Option<f64>,
    pub echo_numbers: Option<Arc<str>>,
    pub inversion_time: Option<f64>,
    pub diffusion_b_value: Option<f64>,
    pub diffusion_gradient_orientation: Option<[f64; 3]>,
    pub frame_reference_time: Option<f64>,
    pub trigger_time: Option<f64>,
    pub cardiac_cycle_position: Option<Arc<str>>,
    pub frame_type: Arc<[String]>,
    pub image_type: Arc<[String]>,
}

/// One entry of the Enhanced DICOM DimensionIndexSequence (0020,9222).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DimensionIndexDefinition {
    pub organization_uid: Option<String>,
    pub dimension_index_pointer: Option<(u16, u16)>,
    pub functional_group_pointer: Option<(u16, u16)>,
    pub label: Option<String>,
    pub(crate) warnings: Vec<String>,
}

/// Parsed DICOM image object with geometry, rescale, and decoded pixel frames.
#[derive(Debug, Clone)]
pub struct DicomImage {
    pub transfer_syntax: TransferSyntax,
    pub series_uid: String,
    pub modality: String,
    pub rows: usize,
    pub cols: usize,
    pub samples_per_pixel: usize,
    pub bits_allocated: u16,
    pub bits_stored: u16,
    pub high_bit: u16,
    pub pixel_representation: u16,
    pub number_of_frames: usize,
    pub pixel_spacing_mm: [f64; 2],
    pub image_position: [f64; 3],
    pub image_orientation: [f64; 6],
    pub rescale_slope: f64,
    pub rescale_intercept: f64,
    pub spacing_between_slices_mm: Option<f64>,
    pub slice_thickness_mm: Option<f64>,
    pub instance_number: Option<i32>,
    pub monochrome1: bool,
    pub lossy_image_compression: bool,
    pub window_center: Option<f64>,
    pub window_width: Option<f64>,
    pub frame_metadata: Vec<FrameMetadata>,
    pub dimension_indices: Vec<DimensionIndexDefinition>,
    pub enhanced_multiframe: bool,
    pub series_description: Option<String>,
    pub study_uid: Option<String>,
    pub study_description: Option<String>,
    pub body_part: Option<String>,
    pub(crate) patient_identifiers: PatientIdentifiers,
    /// Non-fatal warnings collected while parsing optional/display metadata.
    pub warnings: Vec<String>,
    pub(crate) pixel_digests: Vec<Option<u128>>,
    pub frames: Vec<Frame>,
}

type Tag = (u16, u16);

/// Patient-identifying values read only for redaction of untrusted free text.
#[derive(Debug, Clone, Default)]
pub(crate) struct PatientIdentifiers {
    pub patient_name: Option<String>,
    pub patient_id: Option<String>,
    pub accession_number: Option<String>,
    pub patient_birth_date: Option<String>,
}

const TAG_META_TS_UID: Tag = (0x0002, 0x0010);
const TAG_SOP_CLASS_UID: Tag = (0x0008, 0x0016);
const TAG_MODALITY: Tag = (0x0008, 0x0060);
const TAG_PATIENT_NAME: Tag = (0x0010, 0x0010);
const TAG_PATIENT_ID: Tag = (0x0010, 0x0020);
const TAG_PATIENT_BIRTH_DATE: Tag = (0x0010, 0x0030);
const TAG_ACCESSION_NUMBER: Tag = (0x0008, 0x0050);
const TAG_ACQUISITION_TIME: Tag = (0x0008, 0x0032);
const TAG_CONTENT_TIME: Tag = (0x0008, 0x0033);
const TAG_INSTANCE_NUMBER: Tag = (0x0020, 0x0013);
const TAG_IPP: Tag = (0x0020, 0x0032);
const TAG_IOP: Tag = (0x0020, 0x0037);
const TAG_SERIES_UID: Tag = (0x0020, 0x000E);
const TAG_SAMPLES_PER_PIXEL: Tag = (0x0028, 0x0002);
const TAG_NUMBER_OF_FRAMES: Tag = (0x0028, 0x0008);
const TAG_ROWS: Tag = (0x0028, 0x0010);
const TAG_COLS: Tag = (0x0028, 0x0011);
const TAG_PHOTOMETRIC_INTERPRETATION: Tag = (0x0028, 0x0004);
const TAG_PIXEL_SPACING: Tag = (0x0028, 0x0030);
const TAG_BITS_ALLOCATED: Tag = (0x0028, 0x0100);
const TAG_BITS_STORED: Tag = (0x0028, 0x0101);
const TAG_HIGH_BIT: Tag = (0x0028, 0x0102);
const TAG_PIXEL_REPRESENTATION: Tag = (0x0028, 0x0103);
const TAG_LOSSY_IMAGE_COMPRESSION: Tag = (0x0028, 0x2110);
const TAG_RESCALE_INTERCEPT: Tag = (0x0028, 0x1052);
const TAG_RESCALE_SLOPE: Tag = (0x0028, 0x1053);
const TAG_WINDOW_CENTER: Tag = (0x0028, 0x1050);
const TAG_WINDOW_WIDTH: Tag = (0x0028, 0x1051);
const TAG_SPACING_BETWEEN_SLICES: Tag = (0x0018, 0x0088);
const TAG_SLICE_THICKNESS: Tag = (0x0018, 0x0050);
const TAG_SERIES_DESCRIPTION: Tag = (0x0008, 0x103E);
const TAG_STUDY_UID: Tag = (0x0020, 0x000D);
const TAG_STUDY_DESCRIPTION: Tag = (0x0008, 0x1030);
const TAG_BODY_PART_EXAMINED: Tag = (0x0018, 0x0015);
const TAG_IMAGE_TYPE: Tag = (0x0008, 0x0008);
const TAG_FRAME_TYPE: Tag = (0x0008, 0x9007);
const TAG_ECHO_TIME: Tag = (0x0018, 0x0081);
const TAG_INVERSION_TIME: Tag = (0x0018, 0x0082);
const TAG_ECHO_NUMBERS: Tag = (0x0018, 0x0086);
const TAG_TRIGGER_TIME: Tag = (0x0018, 0x1060);
const TAG_EFFECTIVE_ECHO_TIME: Tag = (0x0018, 0x9082);
const TAG_DIFFUSION_B_VALUE: Tag = (0x0018, 0x9087);
const TAG_DIFFUSION_GRADIENT_ORIENTATION: Tag = (0x0018, 0x9089);
const TAG_CARDIAC_CYCLE_POSITION: Tag = (0x0018, 0x9236);
const TAG_ACQUISITION_NUMBER: Tag = (0x0020, 0x0012);
const TAG_TEMPORAL_POSITION_IDENTIFIER: Tag = (0x0020, 0x0100);
const TAG_STACK_ID: Tag = (0x0020, 0x9056);
const TAG_IN_STACK_POSITION_NUMBER: Tag = (0x0020, 0x9057);
const TAG_TEMPORAL_POSITION_INDEX: Tag = (0x0020, 0x9128);
const TAG_DIMENSION_INDEX_VALUES: Tag = (0x0020, 0x9157);
const TAG_DIMENSION_ORGANIZATION_UID: Tag = (0x0020, 0x9164);
const TAG_DIMENSION_INDEX_POINTER: Tag = (0x0020, 0x9165);
const TAG_FUNCTIONAL_GROUP_POINTER: Tag = (0x0020, 0x9167);
const TAG_DIMENSION_ORGANIZATION_SEQUENCE: Tag = (0x0020, 0x9221);
const TAG_DIMENSION_INDEX_SEQUENCE: Tag = (0x0020, 0x9222);
const TAG_DIMENSION_DESCRIPTION_LABEL: Tag = (0x0020, 0x9421);
const TAG_FRAME_REFERENCE_TIME: Tag = (0x0054, 0x1300);
const TAG_PIXEL_DATA: Tag = (0x7FE0, 0x0010);
const TAG_MODALITY_LUT_SEQUENCE: Tag = (0x0028, 0x3000);
const TAG_MOSAIC_COUNT: Tag = (0x0019, 0x100A);
const TAG_CSA_IMAGE_HEADER: Tag = (0x0029, 0x1010);
const TAG_CSA_SERIES_HEADER: Tag = (0x0029, 0x1020);
const TAG_SHARED_FUNCTIONAL_GROUPS_SEQUENCE: Tag = (0x5200, 0x9229);
const TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE: Tag = (0x5200, 0x9230);
const TAG_MR_ECHO_SEQUENCE: Tag = (0x0018, 0x9114);
const TAG_MR_DIFFUSION_SEQUENCE: Tag = (0x0018, 0x9117);
const TAG_MR_IMAGE_FRAME_TYPE_SEQUENCE: Tag = (0x0018, 0x9226);
const TAG_FRAME_CONTENT_SEQUENCE: Tag = (0x0020, 0x9111);
const TAG_PLANE_POSITION_SEQUENCE: Tag = (0x0020, 0x9113);
const TAG_PLANE_ORIENTATION_SEQUENCE: Tag = (0x0020, 0x9116);
const TAG_PIXEL_MEASURES_SEQUENCE: Tag = (0x0028, 0x9110);
const TAG_FRAME_VOI_LUT_SEQUENCE: Tag = (0x0028, 0x9132);
const TAG_PIXEL_VALUE_TRANSFORMATION_SEQUENCE: Tag = (0x0028, 0x9145);

const UNDEFINED_LENGTH: u32 = 0xFFFF_FFFF;
const TAG_ITEM: Tag = (0xFFFE, 0xE000);
const TAG_ITEM_DELIM: Tag = (0xFFFE, 0xE00D);
const TAG_SEQ_DELIM: Tag = (0xFFFE, 0xE0DD);
const MAX_SEQUENCE_DEPTH: usize = 64;
const MAX_SAMPLES_PER_FRAME: usize = 16 * 1024 * 1024;
const MAX_FRAMES: usize = 65_535;
const MAX_RLE_FRAGMENTS: usize = 65_536;
const MAX_FG_ELEMENTS_PER_ITEM: usize = 2048;
const MAX_FG_SEQUENCES_PER_ITEM: usize = 256;
const MAX_DIMENSION_INDICES: usize = 256;
const BYTES_PER_COMPACT_SAMPLE: usize = 2;
const BYTES_PER_PUBLIC_SAMPLE: usize = 4;
/// Default per-decode memory budget for decoded raw samples (2 GiB).
pub const DEFAULT_DECODE_MEMORY_BUDGET_BYTES: usize = 2 * 1024 * 1024 * 1024;
const DECODE_MEMORY_ENV_VARS: [&str; 5] = [
    "VOXEL_DECODE_MEMORY_MB",
    "VOXEL_MAX_DECODE_MB",
    "VOXEL_DECODE_MEMORY_BUDGET_MB",
    "VOXEL_DECODE_BUDGET_MB",
    "VOXEL_MAX_MEMORY_MB",
];

#[derive(Debug)]
struct Header {
    tag: Tag,
    vr: Option<[u8; 2]>,
    length: u32,
}

fn parse_error(message: impl Into<String>) -> Error {
    Error::Parse(message.into())
}

pub(crate) fn configured_decode_memory_budget() -> Result<usize, Error> {
    for name in DECODE_MEMORY_ENV_VARS {
        let Ok(text) = std::env::var(name) else {
            continue;
        };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let megabytes: u64 = trimmed.parse().map_err(|_| {
            parse_error(format!(
                "invalid {name} value '{trimmed}'; expected a positive integer number of MiB"
            ))
        })?;
        if megabytes == 0 {
            return Err(parse_error(format!(
                "invalid {name} value '{trimmed}'; decode memory budget must be positive"
            )));
        }
        let bytes = megabytes
            .checked_mul(1024 * 1024)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| parse_error(format!("{name} value '{trimmed}' is too large")))?;
        return Ok(bytes);
    }
    Ok(DEFAULT_DECODE_MEMORY_BUDGET_BYTES)
}

fn ensure_decode_memory_budget(
    decoded_samples: usize,
    bytes_per_sample: usize,
    budget_bytes: usize,
    what: &str,
) -> Result<(), Error> {
    let required = decoded_samples
        .checked_mul(bytes_per_sample)
        .ok_or_else(|| parse_error("decoded pixel memory requirement overflow"))?;
    if required > budget_bytes {
        return Err(parse_error(format!(
            "decoded pixel memory requirement {required} bytes for {what} exceeds the configured memory budget limit of {budget_bytes} bytes; set VOXEL_DECODE_MEMORY_MB to adjust the limit"
        )));
    }
    Ok(())
}

#[inline]
pub(crate) fn pack_raw_sample(value: i32, signed: bool) -> u16 {
    if signed {
        (value as i16) as u16
    } else {
        value as u16
    }
}

fn is_long_vr(vr: &[u8; 2]) -> bool {
    matches!(
        vr,
        b"OB"
            | b"OD"
            | b"OF"
            | b"OL"
            | b"OV"
            | b"OW"
            | b"SQ"
            | b"SV"
            | b"UC"
            | b"UN"
            | b"UR"
            | b"UT"
            | b"UV"
    )
}

fn is_valid_vr(vr: &[u8; 2]) -> bool {
    matches!(
        vr,
        b"AE"
            | b"AS"
            | b"AT"
            | b"CS"
            | b"DA"
            | b"DS"
            | b"DT"
            | b"FD"
            | b"FL"
            | b"IS"
            | b"LO"
            | b"LT"
            | b"OB"
            | b"OD"
            | b"OF"
            | b"OL"
            | b"OV"
            | b"OW"
            | b"PN"
            | b"SH"
            | b"SL"
            | b"SQ"
            | b"SS"
            | b"ST"
            | b"SV"
            | b"TM"
            | b"UC"
            | b"UI"
            | b"UL"
            | b"UN"
            | b"UR"
            | b"US"
            | b"UT"
            | b"UV"
    )
}

fn read_bytes<'a>(
    data: &'a [u8],
    pos: &mut usize,
    len: usize,
    bound: usize,
) -> Result<&'a [u8], Error> {
    let end = pos
        .checked_add(len)
        .ok_or_else(|| parse_error("length overflow"))?;
    if end > bound || end > data.len() {
        return Err(parse_error(
            "unexpected end of DICOM data (truncated element)",
        ));
    }
    let value = data
        .get(*pos..end)
        .ok_or_else(|| parse_error("unexpected end of DICOM data (truncated element)"))?;
    *pos = end;
    Ok(value)
}

fn read_tag(data: &[u8], pos: &mut usize, bound: usize) -> Result<Tag, Error> {
    let bytes = read_bytes(data, pos, 4, bound)?;
    let group = u16::from_le_bytes([bytes[0], bytes[1]]);
    let element = u16::from_le_bytes([bytes[2], bytes[3]]);
    Ok((group, element))
}

fn read_header(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    explicit: bool,
) -> Result<Header, Error> {
    let tag = read_tag(data, pos, bound)?;
    if !explicit {
        let len_bytes = read_bytes(data, pos, 4, bound)?;
        let length = u32::from_le_bytes([len_bytes[0], len_bytes[1], len_bytes[2], len_bytes[3]]);
        return Ok(Header {
            tag,
            vr: None,
            length,
        });
    }
    let vr_bytes = read_bytes(data, pos, 2, bound)?;
    let vr = [vr_bytes[0], vr_bytes[1]];
    if !is_valid_vr(&vr) {
        return Err(parse_error(format!(
            "invalid explicit VR bytes {:?} for tag ({:04X},{:04X})",
            vr, tag.0, tag.1
        )));
    }
    let length = if is_long_vr(&vr) {
        let _reserved = read_bytes(data, pos, 2, bound)?;
        let len_bytes = read_bytes(data, pos, 4, bound)?;
        u32::from_le_bytes([len_bytes[0], len_bytes[1], len_bytes[2], len_bytes[3]])
    } else {
        let len_bytes = read_bytes(data, pos, 2, bound)?;
        u32::from_le_bytes([len_bytes[0], len_bytes[1], 0, 0])
    };
    Ok(Header {
        tag,
        vr: Some(vr),
        length,
    })
}

fn decode_text(value: &[u8]) -> Result<String, Error> {
    let text = std::str::from_utf8(value)
        .map_err(|_| parse_error("text value is not valid UTF-8/ASCII"))?;
    Ok(text
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace())
        .to_string())
}

fn decode_ds_list(value: &[u8], expected_len: usize, name: &str) -> Result<Vec<f64>, Error> {
    let text =
        std::str::from_utf8(value).map_err(|_| parse_error(format!("{name} is not valid text")))?;
    let trimmed = text.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if trimmed.is_empty() {
        return Err(parse_error(format!("{name} is empty")));
    }
    let mut values = Vec::with_capacity(expected_len);
    for part in trimmed.split('\\') {
        let part = part.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
        let value: f64 = part
            .parse()
            .map_err(|_| parse_error(format!("{name} contains invalid decimal string '{part}'")))?;
        if !value.is_finite() {
            return Err(parse_error(format!("{name} contains a non-finite number")));
        }
        values.push(value);
    }
    if values.len() != expected_len {
        return Err(parse_error(format!(
            "{name} must contain {expected_len} value(s), found {}",
            values.len()
        )));
    }
    Ok(values)
}

fn decode_optional_ds(value: &[u8], name: &str) -> Result<Option<f64>, Error> {
    let text =
        std::str::from_utf8(value).map_err(|_| parse_error(format!("{name} is not valid text")))?;
    if text
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace())
        .is_empty()
    {
        return Ok(None);
    }
    let values = decode_ds_list(value, 1, name)?;
    Ok(Some(values[0]))
}

/// Decode a DS element with VM 1-n, taking only the first value (DICOM allows
/// multiple window center/width pairs; the first pair is used).
fn decode_optional_ds_first(value: &[u8], name: &str) -> Result<Option<f64>, Error> {
    let text =
        std::str::from_utf8(value).map_err(|_| parse_error(format!("{name} is not valid text")))?;
    let trimmed = text.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if trimmed.is_empty() {
        return Ok(None);
    }
    let first = trimmed
        .split('\\')
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    let number: f64 = first
        .parse()
        .map_err(|_| parse_error(format!("{name} contains invalid decimal string '{first}'")))?;
    if !number.is_finite() {
        return Err(parse_error(format!("{name} contains a non-finite number")));
    }
    Ok(Some(number))
}

fn optional_warning(name: &str, err: &Error) -> String {
    format!("ignoring malformed optional {name}: {err}")
}

fn decode_optional_text(value: &[u8], _name: &str) -> Result<Option<String>, Error> {
    let text = decode_text(value)?;
    if text.is_empty() {
        return Ok(None);
    }
    Ok(Some(text))
}

fn decode_multi_text(value: &[u8], name: &str) -> Result<Vec<String>, Error> {
    let text = decode_text(value)?;
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let mut values = Vec::new();
    for part in text.split('\\') {
        let part = part.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
        if part.is_empty() {
            return Err(parse_error(format!("{name} contains an empty value")));
        }
        values.push(part.to_string());
    }
    Ok(values)
}

fn decode_at(value: &[u8], name: &str) -> Result<(u16, u16), Error> {
    if value.len() != 4 {
        return Err(parse_error(format!(
            "{name} must have length 4 bytes, found {}",
            value.len()
        )));
    }
    Ok((
        u16::from_le_bytes([value[0], value[1]]),
        u16::from_le_bytes([value[2], value[3]]),
    ))
}

fn decode_u32_list(value: &[u8], name: &str) -> Result<Vec<u32>, Error> {
    if !value.len().is_multiple_of(4) {
        return Err(parse_error(format!(
            "{name} length {} is not a multiple of 4",
            value.len()
        )));
    }
    let mut values = Vec::with_capacity(value.len() / 4);
    let (chunks, _) = value.as_chunks::<4>();
    for chunk in chunks {
        values.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    Ok(values)
}

fn decode_single_u32(value: &[u8], name: &str) -> Result<u32, Error> {
    if value.len() != 4 {
        return Err(parse_error(format!(
            "{name} has VR UL and must contain 4 bytes, found {}",
            value.len()
        )));
    }
    Ok(u32::from_le_bytes([value[0], value[1], value[2], value[3]]))
}

fn decode_optional_fd(value: &[u8], name: &str) -> Result<Option<f64>, Error> {
    if value.is_empty() {
        return Ok(None);
    }
    if value.len() != 8 {
        return Err(parse_error(format!(
            "{name} has VR FD and must contain 8 bytes, found {}",
            value.len()
        )));
    }
    let number = f64::from_le_bytes([
        value[0], value[1], value[2], value[3], value[4], value[5], value[6], value[7],
    ]);
    if !number.is_finite() {
        return Err(parse_error(format!("{name} contains a non-finite number")));
    }
    Ok(Some(number))
}

fn decode_optional_fd_vec3(value: &[u8], name: &str) -> Result<Option<[f64; 3]>, Error> {
    if value.is_empty() {
        return Ok(None);
    }
    if value.len() != 24 {
        return Err(parse_error(format!(
            "{name} has VR FD (VM 3) and must contain 24 bytes, found {}",
            value.len()
        )));
    }
    let mut out = [0.0_f64; 3];
    let (chunks, _) = value.as_chunks::<8>();
    for (index, chunk) in chunks.iter().enumerate() {
        let number = f64::from_le_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
        ]);
        if !number.is_finite() {
            return Err(parse_error(format!("{name} contains a non-finite number")));
        }
        out[index] = number;
    }
    Ok(Some(out))
}

fn decode_us(value: &[u8], name: &str) -> Result<u16, Error> {
    if value.len() != 2 {
        return Err(parse_error(format!(
            "{name} must have length 2 bytes, found {}",
            value.len()
        )));
    }
    Ok(u16::from_le_bytes([value[0], value[1]]))
}

fn decode_mosaic_count(header: &Header, value: &[u8]) -> Result<Option<usize>, Error> {
    if value.is_empty() {
        return Ok(None);
    }
    if header.vr == Some(*b"US") {
        if value.len() != 2 {
            return Err(parse_error(format!(
                "NumberOfImagesInMosaic has VR US and must contain 2 bytes, found {}",
                value.len()
            )));
        }
        let count = usize::from(u16::from_le_bytes([value[0], value[1]]));
        return Ok((count > 0).then_some(count));
    }
    let textual_vr = matches!(
        header.vr,
        Some([b'I', b'S'])
            | Some([b'D', b'S'])
            | Some([b'L', b'O'])
            | Some([b'S', b'H'])
            | Some([b'C', b'S'])
            | Some([b'U', b'T'])
            | Some([b'S', b'T'])
            | Some([b'L', b'T'])
    );
    let text = std::str::from_utf8(value)
        .ok()
        .map(|text| {
            text.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace())
                .to_string()
        })
        .unwrap_or_default();
    if !text.is_empty() {
        if text.chars().all(|c| c.is_ascii_digit()) {
            let count: usize = text
                .parse()
                .map_err(|_| parse_error(format!("invalid NumberOfImagesInMosaic '{text}'")))?;
            return Ok((count > 0).then_some(count));
        }
        if textual_vr {
            return Err(parse_error(format!(
                "invalid NumberOfImagesInMosaic '{text}'"
            )));
        }
    }
    match value.len() {
        2 => {
            let count = usize::from(u16::from_le_bytes([value[0], value[1]]));
            Ok((count > 0).then_some(count))
        }
        4 => {
            let count = u32::from_le_bytes([value[0], value[1], value[2], value[3]]) as usize;
            Ok((count > 0).then_some(count))
        }
        _ => Err(parse_error(format!(
            "NumberOfImagesInMosaic has unsupported value length {}",
            value.len()
        ))),
    }
}

fn expect_vr(header: &Header, allowed: &[[u8; 2]]) -> Result<(), Error> {
    if let Some(vr) = header.vr
        && !allowed.contains(&vr)
        && vr != *b"UN"
    {
        return Err(parse_error(format!(
            "unexpected VR {} for tag ({:04X},{:04X})",
            String::from_utf8_lossy(&vr),
            header.tag.0,
            header.tag.1
        )));
    }
    Ok(())
}

fn parse_transfer_syntax_uid(data: &[u8], pos: &mut usize) -> Result<String, Error> {
    let mut found: Option<String> = None;
    while *pos < data.len() {
        let remaining = data.len().saturating_sub(*pos);
        if remaining < 4 {
            return Err(parse_error(
                "truncated File Meta Information: trailing bytes without a complete tag",
            ));
        }
        let group = u16::from_le_bytes([data[*pos], data[*pos + 1]]);
        if group != 0x0002 {
            break;
        }
        let header = read_header(data, pos, data.len(), true)?;
        if header.length == UNDEFINED_LENGTH {
            return Err(parse_error(
                "undefined length is not allowed in File Meta Information",
            ));
        }
        let value_len = usize::try_from(header.length)
            .map_err(|_| parse_error("File Meta element length does not fit in memory"))?;
        let value = read_bytes(data, pos, value_len, data.len())?;
        if header.tag == TAG_META_TS_UID {
            if found.is_some() {
                return Err(parse_error("duplicate Transfer Syntax UID (0002,0010)"));
            }
            expect_vr(&header, &[*b"UI"])?;
            let uid = decode_text(value)?;
            if uid.is_empty() {
                return Err(parse_error("empty Transfer Syntax UID (0002,0010)"));
            }
            found = Some(uid);
        }
    }
    found.ok_or_else(|| {
        parse_error("missing Transfer Syntax UID (0002,0010) in File Meta Information")
    })
}

struct RawFields {
    series_uid: Option<String>,
    sop_class_uid: Option<String>,
    modality: Option<String>,
    rows: Option<usize>,
    cols: Option<usize>,
    samples_per_pixel: Option<usize>,
    bits_allocated: Option<u16>,
    bits_stored: Option<u16>,
    high_bit: Option<u16>,
    pixel_representation: Option<u16>,
    number_of_frames: Option<usize>,
    pixel_spacing: Option<[f64; 2]>,
    image_position: Option<[f64; 3]>,
    image_orientation: Option<[f64; 6]>,
    rescale_slope: Option<f64>,
    rescale_intercept: Option<f64>,
    spacing_between_slices: Option<f64>,
    slice_thickness: Option<f64>,
    instance_number: Option<i32>,
    photometric_interpretation: Option<String>,
    lossy_image_compression: Option<bool>,
    series_description: Option<String>,
    study_uid: Option<String>,
    study_description: Option<String>,
    body_part: Option<String>,
    patient_identifiers: PatientIdentifiers,
    shared_functional_groups: Option<FunctionalGroup>,
    per_frame_functional_groups: Vec<FunctionalGroup>,
    dimension_indices: Vec<DimensionIndexDefinition>,
    dimension_organization_uids: Vec<String>,
    top_descriptors: FunctionalGroup,
    has_modality_lut_sequence: bool,
    has_enhanced_functional_groups: bool,
    seen_per_frame_functional_groups: bool,
    pixel_data: Option<PixelDataRaw>,
    csa_image_info: Option<CsaInfo>,
    csa_series_info: Option<CsaInfo>,
    mosaic_count: Option<usize>,
    warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
struct FunctionalGroup {
    pixel_spacing: Option<[f64; 2]>,
    image_position: Option<[f64; 3]>,
    image_orientation: Option<[f64; 6]>,
    rescale_slope: Option<f64>,
    rescale_intercept: Option<f64>,
    spacing_between_slices: Option<f64>,
    slice_thickness: Option<f64>,
    window_center: Option<f64>,
    window_width: Option<f64>,
    dimension_index_values: Option<Vec<u32>>,
    stack_id: Option<Arc<str>>,
    in_stack_position: Option<u32>,
    temporal_position_index: Option<u32>,
    temporal_position_identifier: Option<Arc<str>>,
    acquisition_number: Option<Arc<str>>,
    acquisition_time: Option<Arc<str>>,
    content_time: Option<Arc<str>>,
    effective_echo_time: Option<f64>,
    echo_time: Option<f64>,
    echo_numbers: Option<Arc<str>>,
    inversion_time: Option<f64>,
    diffusion_b_value: Option<f64>,
    diffusion_gradient_orientation: Option<[f64; 3]>,
    frame_reference_time: Option<f64>,
    trigger_time: Option<f64>,
    cardiac_cycle_position: Option<Arc<str>>,
    frame_type: Option<Arc<[String]>>,
    image_type: Option<Arc<[String]>>,
    warnings: Vec<String>,
}

impl FunctionalGroup {
    fn overlay_from(&mut self, other: FunctionalGroup) {
        macro_rules! overlay {
            ($($field:ident),* $(,)?) => {
                $(if other.$field.is_some() { self.$field = other.$field; })*
            };
        }
        overlay!(
            pixel_spacing,
            image_position,
            image_orientation,
            rescale_slope,
            rescale_intercept,
            spacing_between_slices,
            slice_thickness,
            window_center,
            window_width,
            dimension_index_values,
            stack_id,
            in_stack_position,
            temporal_position_index,
            temporal_position_identifier,
            acquisition_number,
            acquisition_time,
            content_time,
            effective_echo_time,
            echo_time,
            echo_numbers,
            inversion_time,
            diffusion_b_value,
            diffusion_gradient_orientation,
            frame_reference_time,
            trigger_time,
            cardiac_cycle_position,
            frame_type,
            image_type,
        );
    }
}

#[derive(Debug, Clone)]
enum PixelDataRaw {
    Defined {
        offset: usize,
        len: usize,
    },
    Encapsulated {
        bot: Vec<u8>,
        fragments: Vec<EncapsulatedFragment>,
    },
}

fn defined_pixel_bytes<'a>(pixel_data: &PixelDataRaw, data: &'a [u8]) -> Result<&'a [u8], Error> {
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
    fn new() -> Self {
        Self {
            series_uid: None,
            sop_class_uid: None,
            modality: None,
            rows: None,
            cols: None,
            samples_per_pixel: None,
            bits_allocated: None,
            bits_stored: None,
            high_bit: None,
            pixel_representation: None,
            number_of_frames: None,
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
            patient_identifiers: PatientIdentifiers::default(),
            shared_functional_groups: None,
            per_frame_functional_groups: Vec::new(),
            dimension_indices: Vec::new(),
            dimension_organization_uids: Vec::new(),
            top_descriptors: FunctionalGroup::default(),
            has_modality_lut_sequence: false,
            has_enhanced_functional_groups: false,
            seen_per_frame_functional_groups: false,
            pixel_data: None,
            csa_image_info: None,
            csa_series_info: None,
            mosaic_count: None,
            warnings: Vec::new(),
        }
    }

    fn set<T>(slot: &mut Option<T>, value: T, tag: Tag, name: &str) -> Result<(), Error> {
        if slot.is_some() {
            return Err(parse_error(format!(
                "duplicate {name} tag ({:04X},{:04X})",
                tag.0, tag.1
            )));
        }
        *slot = Some(value);
        Ok(())
    }
}

fn parse_defined_element(
    fields: &mut RawFields,
    header: &Header,
    value: &[u8],
) -> Result<(), Error> {
    match header.tag {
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
            let rows = usize::from(decode_us(value, "Rows")?);
            if rows == 0 {
                return Err(parse_error("Rows must be at least 1"));
            }
            RawFields::set(&mut fields.rows, rows, header.tag, "Rows")?;
        }
        TAG_COLS => {
            expect_vr(header, &[*b"US"])?;
            let cols = usize::from(decode_us(value, "Columns")?);
            if cols == 0 {
                return Err(parse_error("Columns must be at least 1"));
            }
            RawFields::set(&mut fields.cols, cols, header.tag, "Columns")?;
        }
        TAG_SAMPLES_PER_PIXEL => {
            expect_vr(header, &[*b"US"])?;
            let samples = usize::from(decode_us(value, "SamplesPerPixel")?);
            RawFields::set(
                &mut fields.samples_per_pixel,
                samples,
                header.tag,
                "SamplesPerPixel",
            )?;
        }
        TAG_BITS_ALLOCATED => {
            expect_vr(header, &[*b"US"])?;
            let bits = decode_us(value, "BitsAllocated")?;
            RawFields::set(
                &mut fields.bits_allocated,
                bits,
                header.tag,
                "BitsAllocated",
            )?;
        }
        TAG_BITS_STORED => {
            expect_vr(header, &[*b"US"])?;
            let bits = decode_us(value, "BitsStored")?;
            RawFields::set(&mut fields.bits_stored, bits, header.tag, "BitsStored")?;
        }
        TAG_HIGH_BIT => {
            expect_vr(header, &[*b"US"])?;
            let bit = decode_us(value, "HighBit")?;
            RawFields::set(&mut fields.high_bit, bit, header.tag, "HighBit")?;
        }
        TAG_PIXEL_REPRESENTATION => {
            expect_vr(header, &[*b"US"])?;
            let representation = decode_us(value, "PixelRepresentation")?;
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
            let values = decode_ds_list(value, 2, "PixelSpacing")?;
            RawFields::set(
                &mut fields.pixel_spacing,
                [values[0], values[1]],
                header.tag,
                "PixelSpacing",
            )?;
        }
        TAG_IPP => {
            expect_vr(header, &[*b"DS"])?;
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
            match expect_vr(header, &[*b"LO"]).and_then(|()| decode_text(value)) {
                Ok(text) if !text.is_empty() => fields.series_description = Some(text),
                Ok(_) => {}
                Err(err) => fields
                    .warnings
                    .push(optional_warning("SeriesDescription", &err)),
            }
        }
        TAG_PATIENT_NAME => match expect_vr(header, &[*b"PN"]).and_then(|()| decode_text(value)) {
            Ok(text) if !text.is_empty() => fields.patient_identifiers.patient_name = Some(text),
            Ok(_) => {}
            Err(err) => fields.warnings.push(optional_warning("PatientName", &err)),
        },
        TAG_PATIENT_ID => match expect_vr(header, &[*b"LO"]).and_then(|()| decode_text(value)) {
            Ok(text) if !text.is_empty() => fields.patient_identifiers.patient_id = Some(text),
            Ok(_) => {}
            Err(err) => fields.warnings.push(optional_warning("PatientID", &err)),
        },
        TAG_PATIENT_BIRTH_DATE => {
            match expect_vr(header, &[*b"DA"]).and_then(|()| decode_text(value)) {
                Ok(text) if !text.is_empty() => {
                    fields.patient_identifiers.patient_birth_date = Some(text)
                }
                Ok(_) => {}
                Err(err) => fields
                    .warnings
                    .push(optional_warning("PatientBirthDate", &err)),
            }
        }
        TAG_ACCESSION_NUMBER => {
            match expect_vr(header, &[*b"SH"]).and_then(|()| decode_text(value)) {
                Ok(text) if !text.is_empty() => {
                    fields.patient_identifiers.accession_number = Some(text)
                }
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
            match expect_vr(header, &[*b"LO"]).and_then(|()| decode_text(value)) {
                Ok(text) if !text.is_empty() => fields.study_description = Some(text),
                Ok(_) => {}
                Err(err) => fields
                    .warnings
                    .push(optional_warning("StudyDescription", &err)),
            }
        }
        TAG_BODY_PART_EXAMINED => {
            match expect_vr(header, &[*b"CS"]).and_then(|()| decode_text(value)) {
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
                .and_then(|()| decode_optional_fd(value, "EffectiveEchoTime"))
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
                .and_then(|()| decode_optional_fd(value, "DiffusionBValue"))
            {
                Ok(value) => fields.top_descriptors.diffusion_b_value = value,
                Err(err) => fields
                    .warnings
                    .push(optional_warning("DiffusionBValue", &err)),
            }
        }
        TAG_DIFFUSION_GRADIENT_ORIENTATION => {
            match expect_vr(header, &[*b"FD"])
                .and_then(|()| decode_optional_fd_vec3(value, "DiffusionGradientOrientation"))
            {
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
                .and_then(|()| decode_single_u32(value, "TemporalPositionIndex"))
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
                .and_then(|()| decode_single_u32(value, "InStackPositionNumber"))
            {
                Ok(value) => fields.top_descriptors.in_stack_position = Some(value),
                Err(err) => fields
                    .warnings
                    .push(optional_warning("InStackPositionNumber", &err)),
            }
        }
        TAG_DIMENSION_INDEX_VALUES => {
            match expect_vr(header, &[*b"UL"])
                .and_then(|()| decode_u32_list(value, "DimensionIndexValues"))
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
        _ => {}
    }
    Ok(())
}

fn peek_tag(data: &[u8], pos: usize, bound: usize) -> Result<Tag, Error> {
    let end = pos
        .checked_add(4)
        .ok_or_else(|| parse_error("tag offset overflow"))?;
    if end > bound || end > data.len() {
        return Err(parse_error("unexpected end of DICOM data (truncated tag)"));
    }
    let bytes = data
        .get(pos..end)
        .ok_or_else(|| parse_error("unexpected end of DICOM data (truncated tag)"))?;
    Ok((
        u16::from_le_bytes([bytes[0], bytes[1]]),
        u16::from_le_bytes([bytes[2], bytes[3]]),
    ))
}

fn read_u32(data: &[u8], pos: &mut usize, bound: usize) -> Result<u32, Error> {
    let bytes = read_bytes(data, pos, 4, bound)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn checked_item_len(length: u32, what: &str) -> Result<usize, Error> {
    usize::try_from(length)
        .map_err(|_| parse_error(format!("{what} length does not fit in memory")))
}

fn skip_dataset_elements(
    data: &[u8],
    pos: &mut usize,
    end: usize,
    implicit: bool,
    depth: usize,
) -> Result<(), Error> {
    while *pos < end {
        let tag = peek_tag(data, *pos, end)?;
        if tag.0 == 0xFFFE {
            return Err(parse_error(format!(
                "unexpected delimiter/item tag ({:04X},{:04X}) inside a sequence item dataset",
                tag.0, tag.1
            )));
        }
        skip_element(data, pos, end, implicit, depth)?;
    }
    Ok(())
}

fn skip_undefined_item(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    implicit: bool,
    depth: usize,
) -> Result<(), Error> {
    loop {
        if *pos >= bound {
            return Err(parse_error(
                "unterminated undefined-length sequence item: missing item delimitation item (FFFE,E00D)",
            ));
        }
        if bound.saturating_sub(*pos) < 8 {
            return Err(parse_error(
                "truncated undefined-length sequence item: incomplete header",
            ));
        }
        let tag = peek_tag(data, *pos, bound)?;
        if tag == TAG_ITEM_DELIM {
            let _ = read_tag(data, pos, bound)?;
            let length = read_u32(data, pos, bound)?;
            if length != 0 {
                return Err(parse_error(
                    "item delimitation item (FFFE,E00D) must have length 0",
                ));
            }
            return Ok(());
        }
        if tag == TAG_SEQ_DELIM {
            return Err(parse_error(
                "unexpected sequence delimitation item (FFFE,E0DD) inside an undefined-length item",
            ));
        }
        if tag == TAG_ITEM {
            return Err(parse_error(
                "unexpected item tag (FFFE,E000) inside an undefined-length item",
            ));
        }
        skip_element(data, pos, bound, implicit, depth)?;
    }
}

fn skip_element(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    implicit: bool,
    depth: usize,
) -> Result<(), Error> {
    let header = read_header(data, pos, bound, !implicit)?;
    if header.tag.0 == 0xFFFE {
        return Err(parse_error(format!(
            "unexpected delimiter/item tag ({:04X},{:04X}) inside a dataset",
            header.tag.0, header.tag.1
        )));
    }
    skip_value_after_header(data, pos, bound, implicit, depth, &header)
}

fn skip_value_after_header(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    implicit: bool,
    depth: usize,
    header: &Header,
) -> Result<(), Error> {
    let explicit_sq = !implicit && header.vr == Some(*b"SQ");
    if explicit_sq {
        if header.length == UNDEFINED_LENGTH {
            skip_sequence(data, pos, bound, false, depth + 1, true)
        } else {
            let value_len = checked_item_len(header.length, "sequence value")?;
            let value_end = pos
                .checked_add(value_len)
                .ok_or_else(|| parse_error("sequence value length overflow"))?;
            if value_end > bound {
                return Err(parse_error(
                    "sequence value length exceeds enclosing element bounds",
                ));
            }
            skip_sequence(data, pos, value_end, false, depth + 1, false)?;
            if *pos != value_end {
                return Err(parse_error(
                    "sequence items do not fill the declared sequence length",
                ));
            }
            Ok(())
        }
    } else if (implicit || header.vr == Some(*b"UN")) && header.length == UNDEFINED_LENGTH {
        skip_sequence(data, pos, bound, true, depth + 1, true)
    } else if header.length == UNDEFINED_LENGTH {
        Err(parse_error(format!(
            "undefined length is not allowed for non-sequence element ({:04X},{:04X})",
            header.tag.0, header.tag.1
        )))
    } else {
        let value_len = checked_item_len(header.length, "element value")?;
        let value_end = pos
            .checked_add(value_len)
            .ok_or_else(|| parse_error("element value length overflow"))?;
        if value_end > bound {
            return Err(parse_error("element value length exceeds enclosing bounds"));
        }
        *pos = value_end;
        Ok(())
    }
}

fn skip_sequence(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    implicit: bool,
    depth: usize,
    undefined: bool,
) -> Result<(), Error> {
    if depth > MAX_SEQUENCE_DEPTH {
        return Err(parse_error(format!(
            "sequence nesting depth exceeds maximum of {MAX_SEQUENCE_DEPTH}"
        )));
    }
    loop {
        if *pos == bound {
            if undefined {
                return Err(parse_error(
                    "unterminated undefined-length sequence: missing sequence delimitation item (FFFE,E0DD)",
                ));
            }
            return Ok(());
        }
        if *pos > bound || bound.saturating_sub(*pos) < 8 {
            return Err(parse_error("truncated sequence: incomplete item header"));
        }
        let tag = peek_tag(data, *pos, bound)?;
        if tag == TAG_SEQ_DELIM {
            let _ = read_tag(data, pos, bound)?;
            let length = read_u32(data, pos, bound)?;
            if !undefined {
                return Err(parse_error(
                    "sequence delimitation item (FFFE,E0DD) is not allowed inside a defined-length sequence",
                ));
            }
            if length != 0 {
                return Err(parse_error(
                    "sequence delimitation item (FFFE,E0DD) must have length 0",
                ));
            }
            return Ok(());
        }
        if tag != TAG_ITEM {
            return Err(parse_error(format!(
                "expected sequence item tag (FFFE,E000), found ({:04X},{:04X})",
                tag.0, tag.1
            )));
        }
        let _ = read_tag(data, pos, bound)?;
        let length = read_u32(data, pos, bound)?;
        if length == UNDEFINED_LENGTH {
            skip_undefined_item(data, pos, bound, implicit, depth)?;
        } else {
            let item_len = checked_item_len(length, "sequence item")?;
            let item_end = pos
                .checked_add(item_len)
                .ok_or_else(|| parse_error("sequence item length overflow"))?;
            if item_end > bound {
                return Err(parse_error(
                    "sequence item length exceeds enclosing sequence bounds",
                ));
            }
            skip_dataset_elements(data, pos, item_end, implicit, depth)?;
            if *pos != item_end {
                return Err(parse_error(
                    "item elements do not fill the declared item length",
                ));
            }
        }
    }
}

const MAX_NESTED_FG_ITEMS: usize = 16;

#[derive(Debug, Clone, Copy)]
struct SequenceContext {
    bound: usize,
    depth: usize,
    implicit: bool,
    max_items: usize,
}

fn is_functional_group_field_sequence(tag: Tag) -> bool {
    matches!(
        tag,
        TAG_PIXEL_MEASURES_SEQUENCE
            | TAG_PLANE_POSITION_SEQUENCE
            | TAG_PLANE_ORIENTATION_SEQUENCE
            | TAG_PIXEL_VALUE_TRANSFORMATION_SEQUENCE
            | TAG_FRAME_VOI_LUT_SEQUENCE
            | TAG_FRAME_CONTENT_SEQUENCE
            | TAG_MR_ECHO_SEQUENCE
            | TAG_MR_DIFFUSION_SEQUENCE
            | TAG_MR_IMAGE_FRAME_TYPE_SEQUENCE
    )
}

fn is_top_level_sequence_tag(tag: Tag) -> bool {
    matches!(
        tag,
        TAG_SHARED_FUNCTIONAL_GROUPS_SEQUENCE
            | TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE
            | TAG_DIMENSION_INDEX_SEQUENCE
            | TAG_DIMENSION_ORGANIZATION_SEQUENCE
    )
}

fn parse_sequence_items<T>(
    data: &[u8],
    pos: &mut usize,
    ctx: SequenceContext,
    undefined: bool,
    mut parse_item: impl FnMut(&[u8], &mut usize, Option<usize>, SequenceContext) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    if ctx.depth > MAX_SEQUENCE_DEPTH {
        return Err(parse_error(format!(
            "sequence nesting depth exceeds maximum of {MAX_SEQUENCE_DEPTH}"
        )));
    }
    let mut items = Vec::new();
    loop {
        if *pos == ctx.bound {
            if undefined {
                return Err(parse_error(
                    "unterminated undefined-length sequence: missing sequence delimitation item (FFFE,E0DD)",
                ));
            }
            return Ok(items);
        }
        if *pos > ctx.bound || ctx.bound.saturating_sub(*pos) < 8 {
            return Err(parse_error("truncated sequence: incomplete item header"));
        }
        let tag = peek_tag(data, *pos, ctx.bound)?;
        if tag == TAG_SEQ_DELIM {
            let _ = read_tag(data, pos, ctx.bound)?;
            let length = read_u32(data, pos, ctx.bound)?;
            if !undefined {
                return Err(parse_error(
                    "sequence delimitation item (FFFE,E0DD) is not allowed inside a defined-length sequence",
                ));
            }
            if length != 0 {
                return Err(parse_error(
                    "sequence delimitation item (FFFE,E0DD) must have length 0",
                ));
            }
            return Ok(items);
        }
        if tag != TAG_ITEM {
            return Err(parse_error(format!(
                "expected sequence item tag (FFFE,E000), found ({:04X},{:04X})",
                tag.0, tag.1
            )));
        }
        let _ = read_tag(data, pos, ctx.bound)?;
        let length = read_u32(data, pos, ctx.bound)?;
        if items.len() >= ctx.max_items {
            return Err(parse_error(format!(
                "sequence item count exceeds the limit of {}",
                ctx.max_items
            )));
        }
        if length == UNDEFINED_LENGTH {
            let item = parse_item(data, pos, None, ctx)?;
            items.push(item);
        } else {
            let item_len = checked_item_len(length, "sequence item")?;
            let item_end = pos
                .checked_add(item_len)
                .ok_or_else(|| parse_error("sequence item length overflow"))?;
            if item_end > ctx.bound || item_end > data.len() {
                return Err(parse_error(
                    "sequence item length exceeds enclosing sequence bounds",
                ));
            }
            let mut item_pos = *pos;
            let item = parse_item(data, &mut item_pos, Some(item_end), ctx)?;
            if item_pos != item_end {
                return Err(parse_error(
                    "item elements do not fill the declared item length",
                ));
            }
            *pos = item_end;
            items.push(item);
        }
    }
}

fn parse_sequence_from_header<T>(
    data: &[u8],
    pos: &mut usize,
    header: &Header,
    ctx: SequenceContext,
    parse_item: impl FnMut(&[u8], &mut usize, Option<usize>, SequenceContext) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    let seq_implicit = if ctx.implicit {
        true
    } else {
        match header.vr {
            Some(vr) if vr == *b"SQ" => false,
            Some(vr) if vr == *b"UN" => true,
            Some(vr) => {
                return Err(parse_error(format!(
                    "unexpected VR {} for sequence tag ({:04X},{:04X})",
                    String::from_utf8_lossy(&vr),
                    header.tag.0,
                    header.tag.1
                )));
            }
            None => true,
        }
    };
    let seq_ctx = SequenceContext {
        bound: ctx.bound,
        depth: ctx.depth,
        implicit: seq_implicit,
        max_items: ctx.max_items,
    };
    if header.length == UNDEFINED_LENGTH {
        parse_sequence_items(data, pos, seq_ctx, true, parse_item)
    } else {
        let len = checked_item_len(header.length, "sequence value")?;
        let value_end = pos
            .checked_add(len)
            .ok_or_else(|| parse_error("sequence value length overflow"))?;
        if value_end > ctx.bound || value_end > data.len() {
            return Err(parse_error(
                "sequence value length exceeds enclosing element bounds",
            ));
        }
        let bounded = SequenceContext {
            bound: value_end,
            ..seq_ctx
        };
        let items = parse_sequence_items(data, pos, bounded, false, parse_item)?;
        if *pos != value_end {
            return Err(parse_error(
                "sequence items do not fill the declared sequence length",
            ));
        }
        Ok(items)
    }
}

fn next_item_header(
    data: &[u8],
    pos: &mut usize,
    item_end: Option<usize>,
    ctx: SequenceContext,
    what: &str,
) -> Result<Option<Header>, Error> {
    if let Some(end) = item_end {
        if *pos == end {
            return Ok(None);
        }
        if *pos > end {
            return Err(parse_error(format!(
                "{what} item overran its declared length"
            )));
        }
        if end.saturating_sub(*pos) < 4 {
            return Err(parse_error(format!(
                "truncated element tag inside {what} item"
            )));
        }
        let tag = peek_tag(data, *pos, end)?;
        if tag.0 == 0xFFFE {
            return Err(parse_error(format!(
                "unexpected delimiter/item tag ({:04X},{:04X}) inside {what} item",
                tag.0, tag.1
            )));
        }
        let header = read_header(data, pos, end, !ctx.implicit)?;
        return Ok(Some(header));
    }
    if *pos >= ctx.bound {
        return Err(parse_error(
            "unterminated undefined-length sequence item: missing item delimitation item (FFFE,E00D)",
        ));
    }
    if ctx.bound.saturating_sub(*pos) < 8 {
        return Err(parse_error(
            "truncated undefined-length sequence item: incomplete header",
        ));
    }
    let tag = peek_tag(data, *pos, ctx.bound)?;
    if tag == TAG_ITEM_DELIM {
        let _ = read_tag(data, pos, ctx.bound)?;
        let length = read_u32(data, pos, ctx.bound)?;
        if length != 0 {
            return Err(parse_error(
                "item delimitation item (FFFE,E00D) must have length 0",
            ));
        }
        return Ok(None);
    }
    if tag == TAG_SEQ_DELIM {
        return Err(parse_error(
            "unexpected sequence delimitation item (FFFE,E0DD) inside an undefined-length item",
        ));
    }
    if tag == TAG_ITEM {
        return Err(parse_error(
            "unexpected item tag (FFFE,E000) inside an undefined-length item",
        ));
    }
    let header = read_header(data, pos, ctx.bound, !ctx.implicit)?;
    Ok(Some(header))
}

fn apply_fg_element(fg: &mut FunctionalGroup, header: &Header, value: &[u8]) -> Result<(), Error> {
    match header.tag {
        TAG_PIXEL_SPACING => {
            expect_vr(header, &[*b"DS"])?;
            let values = decode_ds_list(value, 2, "Frame PixelSpacing")?;
            fg.pixel_spacing = Some([values[0], values[1]]);
        }
        TAG_IPP => {
            expect_vr(header, &[*b"DS"])?;
            let values = decode_ds_list(value, 3, "Frame ImagePositionPatient")?;
            fg.image_position = Some([values[0], values[1], values[2]]);
        }
        TAG_IOP => {
            expect_vr(header, &[*b"DS"])?;
            let values = decode_ds_list(value, 6, "Frame ImageOrientationPatient")?;
            fg.image_orientation = Some([
                values[0], values[1], values[2], values[3], values[4], values[5],
            ]);
        }
        TAG_RESCALE_SLOPE => {
            expect_vr(header, &[*b"DS"])?;
            fg.rescale_slope = decode_optional_ds(value, "Frame RescaleSlope")?;
        }
        TAG_RESCALE_INTERCEPT => {
            expect_vr(header, &[*b"DS"])?;
            fg.rescale_intercept = decode_optional_ds(value, "Frame RescaleIntercept")?;
        }
        TAG_SPACING_BETWEEN_SLICES => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "Frame SpacingBetweenSlices"))
            {
                Ok(value) => fg.spacing_between_slices = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame SpacingBetweenSlices", &err)),
            }
        }
        TAG_SLICE_THICKNESS => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "Frame SliceThickness"))
            {
                Ok(value) => fg.slice_thickness = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame SliceThickness", &err)),
            }
        }
        TAG_WINDOW_CENTER => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds_first(value, "Frame WindowCenter"))
            {
                Ok(value) => fg.window_center = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame WindowCenter", &err)),
            }
        }
        TAG_WINDOW_WIDTH => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds_first(value, "Frame WindowWidth"))
            {
                Ok(value) => fg.window_width = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame WindowWidth", &err)),
            }
        }
        TAG_DIMENSION_INDEX_VALUES => {
            match expect_vr(header, &[*b"UL"])
                .and_then(|()| decode_u32_list(value, "DimensionIndexValues"))
            {
                Ok(value) => fg.dimension_index_values = Some(value),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame DimensionIndexValues", &err)),
            }
        }
        TAG_STACK_ID => {
            match expect_vr(header, &[*b"SH"]).and_then(|()| decode_optional_text(value, "StackID"))
            {
                Ok(value) => fg.stack_id = value.map(Arc::from),
                Err(err) => fg.warnings.push(optional_warning("Frame StackID", &err)),
            }
        }
        TAG_IN_STACK_POSITION_NUMBER => {
            match expect_vr(header, &[*b"UL"])
                .and_then(|()| decode_single_u32(value, "InStackPositionNumber"))
            {
                Ok(position) => fg.in_stack_position = Some(position),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame InStackPositionNumber", &err)),
            }
        }
        TAG_TEMPORAL_POSITION_INDEX => {
            match expect_vr(header, &[*b"UL"])
                .and_then(|()| decode_single_u32(value, "TemporalPositionIndex"))
            {
                Ok(index) => fg.temporal_position_index = Some(index),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame TemporalPositionIndex", &err)),
            }
        }
        TAG_TEMPORAL_POSITION_IDENTIFIER => {
            match expect_vr(header, &[*b"IS"])
                .and_then(|()| decode_optional_text(value, "TemporalPositionIdentifier"))
            {
                Ok(value) => fg.temporal_position_identifier = value.map(Arc::from),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame TemporalPositionIdentifier", &err)),
            }
        }
        TAG_ACQUISITION_NUMBER => {
            match expect_vr(header, &[*b"IS"])
                .and_then(|()| decode_optional_text(value, "AcquisitionNumber"))
            {
                Ok(value) => fg.acquisition_number = value.map(Arc::from),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame AcquisitionNumber", &err)),
            }
        }
        TAG_ACQUISITION_TIME => {
            match expect_vr(header, &[*b"TM"])
                .and_then(|()| decode_optional_text(value, "AcquisitionTime"))
            {
                Ok(value) => fg.acquisition_time = value.map(Arc::from),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame AcquisitionTime", &err)),
            }
        }
        TAG_CONTENT_TIME => {
            match expect_vr(header, &[*b"TM"])
                .and_then(|()| decode_optional_text(value, "ContentTime"))
            {
                Ok(value) => fg.content_time = value.map(Arc::from),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame ContentTime", &err)),
            }
        }
        TAG_EFFECTIVE_ECHO_TIME => {
            match expect_vr(header, &[*b"FD"])
                .and_then(|()| decode_optional_fd(value, "EffectiveEchoTime"))
            {
                Ok(value) => fg.effective_echo_time = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame EffectiveEchoTime", &err)),
            }
        }
        TAG_ECHO_TIME => {
            match expect_vr(header, &[*b"DS"]).and_then(|()| decode_optional_ds(value, "EchoTime"))
            {
                Ok(value) => fg.echo_time = value,
                Err(err) => fg.warnings.push(optional_warning("Frame EchoTime", &err)),
            }
        }
        TAG_ECHO_NUMBERS => {
            match expect_vr(header, &[*b"IS"])
                .and_then(|()| decode_optional_text(value, "EchoNumbers"))
            {
                Ok(value) => fg.echo_numbers = value.map(Arc::from),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame EchoNumbers", &err)),
            }
        }
        TAG_INVERSION_TIME => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "InversionTime"))
            {
                Ok(value) => fg.inversion_time = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame InversionTime", &err)),
            }
        }
        TAG_DIFFUSION_B_VALUE => {
            match expect_vr(header, &[*b"FD"])
                .and_then(|()| decode_optional_fd(value, "DiffusionBValue"))
            {
                Ok(value) => fg.diffusion_b_value = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame DiffusionBValue", &err)),
            }
        }
        TAG_DIFFUSION_GRADIENT_ORIENTATION => {
            match expect_vr(header, &[*b"FD"])
                .and_then(|()| decode_optional_fd_vec3(value, "DiffusionGradientOrientation"))
            {
                Ok(value) => fg.diffusion_gradient_orientation = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame DiffusionGradientOrientation", &err)),
            }
        }
        TAG_FRAME_REFERENCE_TIME => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "FrameReferenceTime"))
            {
                Ok(value) => fg.frame_reference_time = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame FrameReferenceTime", &err)),
            }
        }
        TAG_TRIGGER_TIME => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "TriggerTime"))
            {
                Ok(value) => fg.trigger_time = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame TriggerTime", &err)),
            }
        }
        TAG_CARDIAC_CYCLE_POSITION => {
            match expect_vr(header, &[*b"CS"])
                .and_then(|()| decode_optional_text(value, "CardiacCyclePosition"))
            {
                Ok(value) => fg.cardiac_cycle_position = value.map(Arc::from),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame CardiacCyclePosition", &err)),
            }
        }
        TAG_FRAME_TYPE => {
            match expect_vr(header, &[*b"CS"]).and_then(|()| decode_multi_text(value, "FrameType"))
            {
                Ok(items) => fg.frame_type = Some(Arc::from(items)),
                Err(err) => fg.warnings.push(optional_warning("Frame FrameType", &err)),
            }
        }
        TAG_IMAGE_TYPE => {
            match expect_vr(header, &[*b"CS"]).and_then(|()| decode_multi_text(value, "ImageType"))
            {
                Ok(items) => fg.image_type = Some(Arc::from(items)),
                Err(err) => fg.warnings.push(optional_warning("Frame ImageType", &err)),
            }
        }
        _ => {}
    }
    Ok(())
}

fn parse_fg_item(
    data: &[u8],
    pos: &mut usize,
    item_end: Option<usize>,
    ctx: SequenceContext,
) -> Result<FunctionalGroup, Error> {
    let mut fg = FunctionalGroup::default();
    let mut element_count = 0usize;
    let mut sequence_count = 0usize;
    while let Some(header) = next_item_header(data, pos, item_end, ctx, "functional group")? {
        element_count += 1;
        if element_count > MAX_FG_ELEMENTS_PER_ITEM {
            return Err(parse_error(format!(
                "functional group item exceeds the limit of {MAX_FG_ELEMENTS_PER_ITEM} elements"
            )));
        }
        if is_functional_group_field_sequence(header.tag) {
            sequence_count += 1;
            if sequence_count > MAX_FG_SEQUENCES_PER_ITEM {
                return Err(parse_error(format!(
                    "functional group item exceeds the limit of {MAX_FG_SEQUENCES_PER_ITEM} sequences"
                )));
            }
            let nested_ctx = SequenceContext {
                depth: ctx.depth + 1,
                max_items: MAX_NESTED_FG_ITEMS,
                ..ctx
            };
            let items = parse_sequence_from_header(data, pos, &header, nested_ctx, parse_fg_item)?;
            for item in items {
                fg.overlay_from(item);
            }
            continue;
        }
        if header.length == UNDEFINED_LENGTH || (!ctx.implicit && header.vr == Some(*b"SQ")) {
            skip_value_after_header(data, pos, ctx.bound, ctx.implicit, ctx.depth, &header)?;
            continue;
        }
        let len = checked_item_len(header.length, "functional group element")?;
        let value = read_bytes(data, pos, len, ctx.bound)?;
        apply_fg_element(&mut fg, &header, value)?;
    }
    Ok(fg)
}

fn parse_dimension_index_item(
    data: &[u8],
    pos: &mut usize,
    item_end: Option<usize>,
    ctx: SequenceContext,
) -> Result<DimensionIndexDefinition, Error> {
    let mut definition = DimensionIndexDefinition::default();
    while let Some(header) = next_item_header(data, pos, item_end, ctx, "DimensionIndexSequence")? {
        if header.length == UNDEFINED_LENGTH || (!ctx.implicit && header.vr == Some(*b"SQ")) {
            skip_value_after_header(data, pos, ctx.bound, ctx.implicit, ctx.depth, &header)?;
            continue;
        }
        let len = checked_item_len(header.length, "dimension index element")?;
        let value = read_bytes(data, pos, len, ctx.bound)?;
        match header.tag {
            TAG_DIMENSION_DESCRIPTION_LABEL => {
                match expect_vr(&header, &[*b"LO"])
                    .and_then(|()| decode_optional_text(value, "DimensionDescriptionLabel"))
                {
                    Ok(label) => definition.label = label,
                    Err(err) => definition
                        .warnings
                        .push(optional_warning("DimensionDescriptionLabel", &err)),
                }
            }
            TAG_DIMENSION_INDEX_POINTER => {
                match expect_vr(&header, &[*b"AT"])
                    .and_then(|()| decode_at(value, "DimensionIndexPointer"))
                {
                    Ok(pointer) => definition.dimension_index_pointer = Some(pointer),
                    Err(err) => definition
                        .warnings
                        .push(optional_warning("DimensionIndexPointer", &err)),
                }
            }
            TAG_FUNCTIONAL_GROUP_POINTER => {
                match expect_vr(&header, &[*b"AT"])
                    .and_then(|()| decode_at(value, "FunctionalGroupPointer"))
                {
                    Ok(pointer) => definition.functional_group_pointer = Some(pointer),
                    Err(err) => definition
                        .warnings
                        .push(optional_warning("FunctionalGroupPointer", &err)),
                }
            }
            _ => {}
        }
    }
    Ok(definition)
}

fn parse_dimension_organization_item(
    data: &[u8],
    pos: &mut usize,
    item_end: Option<usize>,
    ctx: SequenceContext,
) -> Result<String, Error> {
    let mut organization_uid = String::new();
    while let Some(header) =
        next_item_header(data, pos, item_end, ctx, "DimensionOrganizationSequence")?
    {
        if header.length == UNDEFINED_LENGTH || (!ctx.implicit && header.vr == Some(*b"SQ")) {
            skip_value_after_header(data, pos, ctx.bound, ctx.implicit, ctx.depth, &header)?;
            continue;
        }
        let len = checked_item_len(header.length, "dimension organization element")?;
        let value = read_bytes(data, pos, len, ctx.bound)?;
        if header.tag == TAG_DIMENSION_ORGANIZATION_UID {
            expect_vr(&header, &[*b"UI"])?;
            organization_uid = decode_text(value)?;
        }
    }
    Ok(organization_uid)
}

fn parse_encapsulated_pixel_data(
    data: &[u8],
    pos: &mut usize,
) -> Result<(Vec<u8>, Vec<EncapsulatedFragment>), Error> {
    let bound = data.len();
    let mut bot: Option<Vec<u8>> = None;
    let mut fragments: Vec<EncapsulatedFragment> = Vec::new();
    let mut fragment_region_start: Option<usize> = None;

    loop {
        if *pos >= bound {
            return Err(parse_error(
                "unterminated encapsulated Pixel Data: missing sequence delimitation item (FFFE,E0DD)",
            ));
        }
        if bound.saturating_sub(*pos) < 8 {
            return Err(parse_error(
                "truncated encapsulated Pixel Data: incomplete item header",
            ));
        }
        let item_start = *pos;
        let tag = read_tag(data, pos, bound)?;
        let length = read_u32(data, pos, bound)?;
        if tag == TAG_SEQ_DELIM {
            if length != 0 {
                return Err(parse_error(
                    "encapsulated Pixel Data sequence delimitation item must have length 0",
                ));
            }
            break;
        }
        if tag != TAG_ITEM {
            return Err(parse_error(format!(
                "expected item tag (FFFE,E000) in encapsulated Pixel Data, found ({:04X},{:04X})",
                tag.0, tag.1
            )));
        }
        if length == UNDEFINED_LENGTH {
            return Err(parse_error(
                "encapsulated Pixel Data items must have defined length",
            ));
        }
        let item_len = checked_item_len(length, "encapsulated Pixel Data item")?;
        let value = read_bytes(data, pos, item_len, bound)?;
        if bot.is_none() {
            if !item_len.is_multiple_of(4) {
                return Err(parse_error(format!(
                    "RLE Basic Offset Table length {item_len} is not a multiple of 4"
                )));
            }
            bot = Some(value.to_vec());
        } else {
            if fragments.len() >= MAX_RLE_FRAGMENTS {
                return Err(parse_error(format!(
                    "encapsulated RLE Pixel Data fragment count exceeds the limit of {MAX_RLE_FRAGMENTS} fragments"
                )));
            }
            let region_start = *fragment_region_start.get_or_insert(item_start);
            let offset = item_start
                .checked_sub(region_start)
                .ok_or_else(|| parse_error("fragment offset underflow"))?;
            fragments.push(EncapsulatedFragment {
                offset,
                data: value.to_vec(),
            });
        }
    }

    let bot = bot.ok_or_else(|| {
        parse_error("encapsulated Pixel Data is missing the Basic Offset Table item")
    })?;
    Ok((bot, fragments))
}

fn parse_dataset(data: &[u8], start: usize, implicit: bool) -> Result<RawFields, Error> {
    let mut pos = start;
    let mut fields = RawFields::new();
    while pos < data.len() {
        let header = read_header(data, &mut pos, data.len(), !implicit)?;
        if header.tag.0 == 0xFFFE {
            return Err(parse_error(format!(
                "unexpected delimiter/item tag ({:04X},{:04X}) at top level of dataset",
                header.tag.0, header.tag.1
            )));
        }
        if header.tag == TAG_PIXEL_DATA {
            if header.vr.is_some() {
                expect_vr(&header, &[*b"OB", *b"OW"])?;
            }
            if header.length == UNDEFINED_LENGTH {
                let (bot, fragments) = parse_encapsulated_pixel_data(data, &mut pos)?;
                RawFields::set(
                    &mut fields.pixel_data,
                    PixelDataRaw::Encapsulated { bot, fragments },
                    header.tag,
                    "PixelData",
                )?;
                continue;
            }
            let len = checked_item_len(header.length, "PixelData")?;
            let offset = pos;
            let _ = read_bytes(data, &mut pos, len, data.len())?;
            RawFields::set(
                &mut fields.pixel_data,
                PixelDataRaw::Defined { offset, len },
                header.tag,
                "PixelData",
            )?;
            continue;
        }
        if header.tag == TAG_MODALITY_LUT_SEQUENCE {
            fields.has_modality_lut_sequence = true;
        }
        if header.tag == TAG_SHARED_FUNCTIONAL_GROUPS_SEQUENCE
            || header.tag == TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE
        {
            fields.has_enhanced_functional_groups = true;
        }
        if header.tag == TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE {
            fields.seen_per_frame_functional_groups = true;
        }
        if is_top_level_sequence_tag(header.tag) {
            let (max_items, what) = match header.tag {
                TAG_SHARED_FUNCTIONAL_GROUPS_SEQUENCE => (1, "SharedFunctionalGroupsSequence"),
                TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE => {
                    (MAX_FRAMES, "PerFrameFunctionalGroupsSequence")
                }
                TAG_DIMENSION_INDEX_SEQUENCE => (MAX_DIMENSION_INDICES, "DimensionIndexSequence"),
                _ => (MAX_DIMENSION_INDICES, "DimensionOrganizationSequence"),
            };
            let ctx = SequenceContext {
                bound: data.len(),
                depth: 1,
                implicit,
                max_items,
            };
            match header.tag {
                TAG_SHARED_FUNCTIONAL_GROUPS_SEQUENCE => {
                    if fields.shared_functional_groups.is_some() {
                        return Err(parse_error(
                            "duplicate SharedFunctionalGroupsSequence (5200,9229)",
                        ));
                    }
                    let mut items =
                        parse_sequence_from_header(data, &mut pos, &header, ctx, parse_fg_item)?;
                    fields.shared_functional_groups = items.pop();
                }
                TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE => {
                    if !fields.per_frame_functional_groups.is_empty() {
                        return Err(parse_error(
                            "duplicate PerFrameFunctionalGroupsSequence (5200,9230)",
                        ));
                    }
                    fields.per_frame_functional_groups =
                        parse_sequence_from_header(data, &mut pos, &header, ctx, parse_fg_item)?;
                }
                TAG_DIMENSION_INDEX_SEQUENCE => {
                    if !fields.dimension_indices.is_empty() {
                        return Err(parse_error("duplicate DimensionIndexSequence (0020,9222)"));
                    }
                    fields.dimension_indices = parse_sequence_from_header(
                        data,
                        &mut pos,
                        &header,
                        ctx,
                        parse_dimension_index_item,
                    )?;
                }
                TAG_DIMENSION_ORGANIZATION_SEQUENCE => {
                    if !fields.dimension_organization_uids.is_empty() {
                        return Err(parse_error(
                            "duplicate DimensionOrganizationSequence (0020,9221)",
                        ));
                    }
                    fields.dimension_organization_uids = parse_sequence_from_header(
                        data,
                        &mut pos,
                        &header,
                        ctx,
                        parse_dimension_organization_item,
                    )?;
                }
                _ => {
                    return Err(parse_error(format!(
                        "internal error: unhandled known sequence {what}"
                    )));
                }
            }
            continue;
        }
        let explicit_sq = !implicit && header.vr == Some(*b"SQ");
        if explicit_sq {
            if header.length == UNDEFINED_LENGTH {
                skip_sequence(data, &mut pos, data.len(), false, 1, true)?;
            } else {
                let len = checked_item_len(header.length, "sequence value")?;
                let value_end = pos
                    .checked_add(len)
                    .ok_or_else(|| parse_error("sequence value length overflow"))?;
                if value_end > data.len() {
                    return Err(parse_error("sequence value length exceeds end of file"));
                }
                skip_sequence(data, &mut pos, value_end, false, 1, false)?;
                if pos != value_end {
                    return Err(parse_error(
                        "sequence items do not fill the declared sequence length",
                    ));
                }
            }
            continue;
        }
        if implicit && header.length == UNDEFINED_LENGTH {
            skip_sequence(data, &mut pos, data.len(), true, 1, true)?;
            continue;
        }
        if !implicit && header.vr == Some(*b"UN") && header.length == UNDEFINED_LENGTH {
            skip_sequence(data, &mut pos, data.len(), true, 1, true)?;
            continue;
        }
        if header.length == UNDEFINED_LENGTH {
            return Err(parse_error(format!(
                "undefined length is not allowed for non-sequence element ({:04X},{:04X})",
                header.tag.0, header.tag.1
            )));
        }
        let len = checked_item_len(header.length, "element")?;
        let value = read_bytes(data, &mut pos, len, data.len())?;
        parse_defined_element(&mut fields, &header, value)?;
    }
    Ok(fields)
}

#[derive(Debug, Clone)]
struct MosaicSpec {
    grid: usize,
    tile_rows: usize,
    tile_cols: usize,
    slices: usize,
    spacing_mm: f64,
    slice_step: [f64; 3],
    first_tile_origin: [f64; 3],
    assumption_warnings: Vec<String>,
}

fn ceil_sqrt(value: usize) -> usize {
    let mut root = 0usize;
    while root.saturating_mul(root) < value {
        root += 1;
    }
    root
}

fn vector_cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn vector_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize_vector(value: [f64; 3]) -> Option<[f64; 3]> {
    if !value.iter().all(|component| component.is_finite()) {
        return None;
    }
    let norm = vector_dot(value, value).sqrt();
    if !norm.is_finite() || norm <= 1e-12 {
        return None;
    }
    Some([value[0] / norm, value[1] / norm, value[2] / norm])
}

fn offset_position(origin: [f64; 3], direction: [f64; 3], distance: f64) -> [f64; 3] {
    [
        origin[0] + direction[0] * distance,
        origin[1] + direction[1] * distance,
        origin[2] + direction[2] * distance,
    ]
}

fn detect_mosaic(
    fields: &RawFields,
    stored_rows: usize,
    stored_cols: usize,
    stored_frames: usize,
    template: &FrameMetadata,
) -> Result<Option<MosaicSpec>, Error> {
    let image_type_mosaic = fields
        .top_descriptors
        .image_type
        .as_deref()
        .is_some_and(|types| {
            types
                .iter()
                .any(|value| value.trim().to_ascii_uppercase().contains("MOSAIC"))
        });
    let csa_n = fields
        .csa_image_info
        .as_ref()
        .and_then(|info| info.number_of_images_in_mosaic)
        .or_else(|| {
            fields
                .csa_series_info
                .as_ref()
                .and_then(|info| info.number_of_images_in_mosaic)
        });
    let tag_n = fields.mosaic_count;
    let csa_malformed = fields
        .csa_image_info
        .as_ref()
        .and_then(|info| info.malformed.clone())
        .or_else(|| {
            fields
                .csa_series_info
                .as_ref()
                .and_then(|info| info.malformed.clone())
        });
    let count = match (csa_n, tag_n) {
        (Some(left), Some(right)) if left != right => {
            return Err(Error::Unsupported(format!(
                "Siemens mosaic NumberOfImagesInMosaic disagrees between the CSA header ({left}) and private tag (0019,100A) ({right}); refusing to guess mosaic geometry"
            )));
        }
        (Some(value), _) | (None, Some(value)) => Some(value),
        (None, None) => None,
    };
    let indicated = image_type_mosaic || count.is_some_and(|value| value != 1);
    if !indicated {
        return Ok(None);
    }
    let count = match count {
        Some(0) => {
            return Err(Error::Unsupported(
                "Siemens mosaic has NumberOfImagesInMosaic=0; refusing to treat it as a 2D image"
                    .to_string(),
            ));
        }
        Some(value) => value,
        None => {
            let detail = csa_malformed
                .map(|reason| format!(" (CSA header parse failed: {reason})"))
                .unwrap_or_default();
            return Err(Error::Unsupported(format!(
                "Siemens mosaic image detected but no usable NumberOfImagesInMosaic was found in the Siemens CSA header or private tag (0019,100A){detail}; refusing to show the tiled mosaic as a 2D image"
            )));
        }
    };
    if stored_frames != 1 {
        return Err(Error::Unsupported(format!(
            "Siemens mosaic with stored NumberOfFrames={stored_frames} is not supported; refusing to unpack an ambiguous multi-frame mosaic"
        )));
    }
    if count > MAX_FRAMES {
        return Err(parse_error(format!(
            "Siemens mosaic NumberOfImagesInMosaic={count} exceeds the maximum supported frame count of {MAX_FRAMES}"
        )));
    }
    let grid = ceil_sqrt(count);
    if grid == 0
        || stored_rows == 0
        || stored_cols == 0
        || !stored_rows.is_multiple_of(grid)
        || !stored_cols.is_multiple_of(grid)
    {
        return Err(Error::Unsupported(format!(
            "Siemens mosaic with {count} images does not divide cleanly into a {grid}x{grid} tile grid for stored dimensions {stored_rows}x{stored_cols}; refusing to guess tile geometry"
        )));
    }
    let tile_rows = stored_rows / grid;
    let tile_cols = stored_cols / grid;
    if tile_rows == 0 || tile_cols == 0 {
        return Err(Error::Unsupported(
            "Siemens mosaic tile dimensions are zero; refusing to unpack".to_string(),
        ));
    }
    let csa_spacing = fields
        .csa_image_info
        .as_ref()
        .and_then(|info| info.slice_spacing_mm)
        .or_else(|| {
            fields
                .csa_series_info
                .as_ref()
                .and_then(|info| info.slice_spacing_mm)
        });
    let csa_thickness = fields
        .csa_image_info
        .as_ref()
        .and_then(|info| info.slice_thickness_mm)
        .or_else(|| {
            fields
                .csa_series_info
                .as_ref()
                .and_then(|info| info.slice_thickness_mm)
        });
    let explicit_spacing = [fields.spacing_between_slices, csa_spacing]
        .into_iter()
        .flatten()
        .find(|value| value.is_finite() && *value > 0.0);
    let thickness_spacing = [fields.slice_thickness, csa_thickness]
        .into_iter()
        .flatten()
        .find(|value| value.is_finite() && *value > 0.0);
    let mut assumption_warnings = Vec::new();
    let spacing_mm = match explicit_spacing {
        Some(value) => value,
        None => match thickness_spacing {
            Some(value) => {
                assumption_warnings.push(
                    "Siemens mosaic slice spacing was assumed from SliceThickness because SpacingBetweenSlices and CSA slice spacing are missing"
                        .to_string(),
                );
                value
            }
            None => {
                return Err(Error::Unsupported(
                    "Siemens mosaic image detected but slice spacing is unavailable from DICOM/CSA geometry; refusing to guess slice positions"
                        .to_string(),
                ));
            }
        },
    };
    let row = [
        template.image_orientation[0],
        template.image_orientation[1],
        template.image_orientation[2],
    ];
    let col = [
        template.image_orientation[3],
        template.image_orientation[4],
        template.image_orientation[5],
    ];
    let dicom_normal = normalize_vector(vector_cross(row, col)).ok_or_else(|| {
        Error::Unsupported(
            "Siemens mosaic has an invalid ImageOrientationPatient and cannot determine slice positions"
                .to_string(),
        )
    })?;
    let csa_normal = fields
        .csa_image_info
        .as_ref()
        .and_then(|info| info.slice_normal)
        .or_else(|| {
            fields
                .csa_series_info
                .as_ref()
                .and_then(|info| info.slice_normal)
        })
        .and_then(normalize_vector);
    let slice_step = match csa_normal {
        Some(normal) => {
            let alignment = vector_dot(normal, dicom_normal);
            if alignment.abs() < 0.9 {
                return Err(Error::Unsupported(format!(
                    "Siemens mosaic CSA SliceNormalVector is not aligned with the ImageOrientationPatient slice normal (dot product {alignment:.6}); refusing to guess slice order or geometry"
                )));
            }
            if alignment < 0.0 {
                [-dicom_normal[0], -dicom_normal[1], -dicom_normal[2]]
            } else {
                dicom_normal
            }
        }
        None => {
            assumption_warnings.push(
                "Siemens mosaic slice order was assumed along the ImageOrientationPatient slice normal because CSA SliceNormalVector is missing"
                    .to_string(),
            );
            dicom_normal
        }
    };
    let row_shift_px = (stored_cols - tile_cols) as f64 / 2.0;
    let col_shift_px = (stored_rows - tile_rows) as f64 / 2.0;
    let shifted_row = offset_position(
        template.image_position,
        row,
        row_shift_px * template.pixel_spacing_mm[1],
    );
    let first_tile_origin = offset_position(
        shifted_row,
        col,
        col_shift_px * template.pixel_spacing_mm[0],
    );
    Ok(Some(MosaicSpec {
        grid,
        tile_rows,
        tile_cols,
        slices: count,
        spacing_mm,
        slice_step,
        first_tile_origin,
        assumption_warnings,
    }))
}

struct ValidatedImage {
    transfer_syntax: TransferSyntax,
    series_uid: String,
    modality: String,
    rows: usize,
    cols: usize,
    logical_rows: usize,
    logical_cols: usize,
    logical_number_of_frames: usize,
    samples_per_pixel: usize,
    bits_allocated: u16,
    bits_stored: u16,
    high_bit: u16,
    pixel_representation: u16,
    number_of_frames: usize,
    pixel_spacing_mm: [f64; 2],
    image_position: [f64; 3],
    image_orientation: [f64; 6],
    rescale_slope: f64,
    rescale_intercept: f64,
    spacing_between_slices_mm: Option<f64>,
    slice_thickness_mm: Option<f64>,
    window_center: Option<f64>,
    window_width: Option<f64>,
    frame_metadata: Vec<FrameMetadata>,
    dimension_indices: Vec<DimensionIndexDefinition>,
    enhanced_multiframe: bool,
    series_description: Option<String>,
    study_uid: Option<String>,
    study_description: Option<String>,
    body_part: Option<String>,
    patient_identifiers: PatientIdentifiers,
    instance_number: Option<i32>,
    monochrome1: bool,
    lossy_image_compression: bool,
    warnings: Vec<String>,
    pixel_digests: Vec<Option<u128>>,
    mosaic: Option<MosaicSpec>,
    pixel_data: PixelDataRaw,
    samples_per_frame: usize,
}

impl ValidatedImage {
    fn metadata_image(&self) -> DicomImage {
        DicomImage {
            transfer_syntax: self.transfer_syntax,
            series_uid: self.series_uid.clone(),
            modality: self.modality.clone(),
            rows: self.logical_rows,
            cols: self.logical_cols,
            samples_per_pixel: self.samples_per_pixel,
            bits_allocated: self.bits_allocated,
            bits_stored: self.bits_stored,
            high_bit: self.high_bit,
            pixel_representation: self.pixel_representation,
            number_of_frames: self.logical_number_of_frames,
            pixel_spacing_mm: self.pixel_spacing_mm,
            image_position: self.image_position,
            image_orientation: self.image_orientation,
            rescale_slope: self.rescale_slope,
            rescale_intercept: self.rescale_intercept,
            spacing_between_slices_mm: self.spacing_between_slices_mm,
            slice_thickness_mm: self.slice_thickness_mm,
            instance_number: self.instance_number,
            monochrome1: self.monochrome1,
            lossy_image_compression: self.lossy_image_compression,
            window_center: self.window_center,
            window_width: self.window_width,
            frame_metadata: self.frame_metadata.clone(),
            dimension_indices: self.dimension_indices.clone(),
            enhanced_multiframe: self.enhanced_multiframe || self.mosaic.is_some(),
            series_description: self.series_description.clone(),
            study_uid: self.study_uid.clone(),
            study_description: self.study_description.clone(),
            body_part: self.body_part.clone(),
            patient_identifiers: self.patient_identifiers.clone(),
            warnings: self.warnings.clone(),
            pixel_digests: self.pixel_digests.clone(),
            frames: Vec::new(),
        }
    }
}

fn is_known_non_image_sop_class(uid: &str) -> bool {
    uid.starts_with("1.2.840.10008.5.1.4.1.1.11.")
        || uid == "1.2.840.10008.5.1.4.1.1.66"
        || uid.starts_with("1.2.840.10008.5.1.4.1.1.66.")
        || uid.starts_with("1.2.840.10008.5.1.4.1.1.88.")
        || uid.starts_with("1.2.840.10008.5.1.4.1.1.9.")
        || uid.starts_with("1.2.840.10008.5.1.4.1.1.481.")
        || uid == "1.2.840.10008.1.3.10"
}

fn is_standard_image_sop_class(uid: &str) -> bool {
    uid.starts_with("1.2.840.10008.5.1.4.1.1.") && !is_known_non_image_sop_class(uid)
}

fn is_non_image_object(fields: &RawFields) -> bool {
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
    !(fields.rows.is_some()
        || fields.cols.is_some()
        || fields.pixel_spacing.is_some()
        || fields.image_position.is_some()
        || fields.image_orientation.is_some()
        || fields.bits_allocated.is_some()
        || fields.samples_per_pixel.is_some())
}

fn push_unique_warnings(target: &mut Vec<String>, extra: impl IntoIterator<Item = String>) {
    for warning in extra {
        if !target.contains(&warning) {
            target.push(warning);
        }
    }
}

fn hash_digest_bytes(hash: &mut (u64, u64), bytes: &[u8]) {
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

fn bytes_digest(parts: &[&[u8]], params: &[u64]) -> u128 {
    let mut hash = (0xcbf2_9ce4_8422_2325_u64, 0x243f_6a88_85a3_08d3_u64);
    for &param in params {
        hash_digest_bytes(&mut hash, &param.to_le_bytes());
    }
    for part in parts {
        hash_digest_bytes(&mut hash, part);
    }
    (u128::from(hash.0) << 64) | u128::from(hash.1)
}

fn validate_uncompressed_pixel_data(
    bytes: &[u8],
    bits_allocated: u16,
    rows: usize,
    cols: usize,
    number_of_frames: usize,
    total_samples: usize,
) -> Result<(), Error> {
    if bytes.is_empty() {
        return Err(parse_error("PixelData (7FE0,0010) is empty"));
    }
    let bytes_per_sample = usize::from(bits_allocated / 8);
    let expected_bytes = total_samples
        .checked_mul(bytes_per_sample)
        .ok_or_else(|| parse_error("pixel byte count overflow"))?;
    let actual_bytes = bytes.len();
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

fn top_level_functional_group(fields: &RawFields) -> FunctionalGroup {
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
    fg
}

fn frame_metadata_from_group(
    fg: &FunctionalGroup,
    frame_index: Option<usize>,
) -> Result<FrameMetadata, Error> {
    let location = match frame_index {
        Some(index) => format!(" for frame {index} in shared/per-frame functional groups"),
        None => String::new(),
    };
    let pixel_spacing_mm = fg
        .pixel_spacing
        .ok_or_else(|| parse_error(format!("missing PixelSpacing (0028,0030){location}")))?;
    if pixel_spacing_mm[0] <= 0.0 || pixel_spacing_mm[1] <= 0.0 {
        return Err(parse_error(format!(
            "PixelSpacing values must be positive{location}"
        )));
    }
    let image_position = fg.image_position.ok_or_else(|| {
        parse_error(format!(
            "missing ImagePositionPatient (0020,0032){location}"
        ))
    })?;
    if !image_position.iter().all(|value| value.is_finite()) {
        return Err(parse_error(format!(
            "ImagePositionPatient contains non-finite values{location}"
        )));
    }
    let image_orientation = fg.image_orientation.ok_or_else(|| {
        parse_error(format!(
            "missing ImageOrientationPatient (0020,0037){location}"
        ))
    })?;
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
    })
}

fn shared_text_bytes(text: &Option<Arc<str>>) -> usize {
    text.as_deref().map_or(0, |value| value.len() + 32)
}

fn multi_text_bytes(values: &Option<Arc<[String]>>) -> usize {
    values.as_deref().map_or(0, |items| {
        32 + items.iter().map(|item| item.len() + 32).sum::<usize>()
    })
}

fn functional_group_heap_bytes(fg: &FunctionalGroup) -> usize {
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

fn raw_metadata_heap_bytes(fields: &RawFields, number_of_frames: usize) -> usize {
    let mut bytes = std::mem::size_of::<FunctionalGroup>()
        .saturating_mul(fields.per_frame_functional_groups.len() + 2)
        .saturating_add(functional_group_heap_bytes(&fields.top_descriptors));
    if let Some(shared) = &fields.shared_functional_groups {
        bytes = bytes.saturating_add(functional_group_heap_bytes(shared));
    }
    let shared_dimension_values = fields
        .shared_functional_groups
        .as_ref()
        .and_then(|fg| fg.dimension_index_values.as_ref())
        .map_or(0, Vec::len);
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
    // Resolved per-frame metadata clones dimension values into each frame, and
    // the shared sequence values are cloned into each frame before resolution.
    let cloned_dimension_values = fields
        .per_frame_functional_groups
        .iter()
        .map(|frame| {
            frame
                .dimension_index_values
                .as_ref()
                .map_or(shared_dimension_values, Vec::len)
        })
        .sum::<usize>()
        .max(shared_dimension_values.saturating_mul(number_of_frames));
    bytes = bytes.saturating_add(cloned_dimension_values.saturating_mul(4 * 2));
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

fn resolve_enhanced_frames(
    fields: &RawFields,
    number_of_frames: usize,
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
        frames.push(frame_metadata_from_group(&fg, Some(frame_index))?);
    }
    Ok(frames)
}

fn validate_image_fields(
    transfer_syntax: TransferSyntax,
    fields: RawFields,
    validate_payload_structure: bool,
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
    if !has_functional_groups
        && number_of_frames > 1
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
    if samples_per_pixel != 1 {
        return Err(Error::Unsupported(format!(
            "SamplesPerPixel={samples_per_pixel} is not supported; only grayscale single-sample data is supported (color/multi-sample pixel data is not supported)"
        )));
    }
    let photometric = fields
        .photometric_interpretation
        .as_deref()
        .unwrap_or("MONOCHROME2")
        .trim()
        .to_ascii_uppercase();
    let monochrome1 = match photometric.as_str() {
        "" | "MONOCHROME2" => false,
        "MONOCHROME1" => true,
        other => {
            return Err(Error::Unsupported(format!(
                "PhotometricInterpretation '{other}' is not supported; only MONOCHROME1 and MONOCHROME2 grayscale images are supported (PALETTE COLOR, RGB, YBR and other colour formats are not supported)"
            )));
        }
    };
    let pixel_representation = fields.pixel_representation.unwrap_or(0);
    if pixel_representation > 1 {
        return Err(parse_error(format!(
            "PixelRepresentation must be 0 or 1, found {pixel_representation}"
        )));
    }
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
        return Err(parse_error(format!(
            "NumberOfFrames={number_of_frames} exceeds the maximum supported frame count of {MAX_FRAMES}"
        )));
    }
    let samples_per_frame = rows
        .checked_mul(cols)
        .ok_or_else(|| parse_error("Rows*Columns overflow"))?;
    if samples_per_frame > MAX_SAMPLES_PER_FRAME {
        return Err(parse_error(format!(
            "frame sample count {samples_per_frame} exceeds the per-frame safety limit of {MAX_SAMPLES_PER_FRAME} samples"
        )));
    }
    let total_samples = samples_per_frame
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
        return Err(parse_error(format!(
            "decoded pixel memory requirement {required_bytes} bytes for the declared frames exceeds the configured memory budget limit of {memory_budget_bytes} bytes; set VOXEL_DECODE_MEMORY_MB to adjust the limit"
        )));
    }
    let signed = pixel_representation == 1;
    let lossy_image_compression = fields.lossy_image_compression.unwrap_or(false);
    let pixel_data_ref = fields
        .pixel_data
        .as_ref()
        .ok_or_else(|| parse_error("missing PixelData (7FE0,0010)"))?;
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
            TransferSyntax::ExplicitVrLittleEndian | TransferSyntax::ImplicitVrLittleEndian,
            PixelDataRaw::Encapsulated { .. },
        ) => {
            return Err(Error::Unsupported(
                "encapsulated Pixel Data requires a compressed transfer syntax (RLE Lossless or JPEG)"
                    .to_string(),
            ));
        }
        (
            TransferSyntax::ExplicitVrLittleEndian | TransferSyntax::ImplicitVrLittleEndian,
            PixelDataRaw::Defined { .. },
        ) => {
            let bytes = defined_pixel_bytes(pixel_data_ref, data)?;
            validate_uncompressed_pixel_data(
                bytes,
                bits_allocated,
                rows,
                cols,
                number_of_frames,
                total_samples,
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
    }
    let mut logical_rows = rows;
    let mut logical_cols = cols;
    let mut logical_number_of_frames = number_of_frames;
    let mut mosaic = None;
    let frame_metadata = if has_functional_groups {
        resolve_enhanced_frames(&fields, number_of_frames)?
    } else {
        let template = frame_metadata_from_group(&top_level_functional_group(&fields), None)?;
        if let Some(spec) = detect_mosaic(&fields, rows, cols, number_of_frames, &template)? {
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
                TransferSyntax::ExplicitVrLittleEndian | TransferSyntax::ImplicitVrLittleEndian,
                PixelDataRaw::Defined { .. },
                frame_count,
            ) => {
                let bytes = defined_pixel_bytes(pixel_data_ref, data)?;
                let bytes_per_sample = usize::from(bits_allocated / 8);
                let frame_bytes = samples_per_frame
                    .checked_mul(bytes_per_sample)
                    .ok_or_else(|| parse_error("frame byte count overflow"))?;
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
                TransferSyntax::ExplicitVrLittleEndian | TransferSyntax::ImplicitVrLittleEndian,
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
            return Err(parse_error(format!(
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
    let patient_identifiers = fields.patient_identifiers.clone();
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
        patient_identifiers,
        instance_number: fields.instance_number,
        monochrome1,
        lossy_image_compression,
        warnings,
        pixel_digests,
        mosaic,
        pixel_data,
        samples_per_frame,
    })
}

fn decode_frames(validated: &ValidatedImage, data: &[u8]) -> Result<Vec<Frame>, Error> {
    let signed = validated.pixel_representation == 1;
    let frames: Vec<Frame> = match (validated.transfer_syntax, &validated.pixel_data) {
        (TransferSyntax::RleLossless, PixelDataRaw::Encapsulated { bot, fragments }) => {
            let decoded = decode_rle_frames(
                validated.number_of_frames,
                validated.samples_per_frame,
                validated.bits_allocated,
                validated.bits_stored,
                signed,
                bot,
                fragments,
            )?;
            decoded
                .into_iter()
                .map(|samples| Frame { samples })
                .collect()
        }
        (
            TransferSyntax::JpegBaseline | TransferSyntax::JpegExtended,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = JpegDctInfo {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                bits_allocated: validated.bits_allocated,
                bits_stored: validated.bits_stored,
                signed,
                extended: validated.transfer_syntax == TransferSyntax::JpegExtended,
            };
            let decoded = decode_jpeg_dct_frames(&info, bot, fragments)?;
            decoded
                .into_iter()
                .map(|samples| Frame { samples })
                .collect()
        }
        (
            TransferSyntax::JpegLsLossless | TransferSyntax::JpegLsNearLossless,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = JpegLsInfo {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                bits_allocated: validated.bits_allocated,
                bits_stored: validated.bits_stored,
                signed,
                near_allowed: validated.transfer_syntax == TransferSyntax::JpegLsNearLossless,
            };
            let decoded = decode_jpeg_ls_frames(&info, bot, fragments)?;
            decoded
                .into_iter()
                .map(|samples| Frame { samples })
                .collect()
        }
        (
            TransferSyntax::JpegLosslessProcess14 | TransferSyntax::JpegLosslessSv1,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = JpegLosslessInfo {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                bits_allocated: validated.bits_allocated,
                bits_stored: validated.bits_stored,
                signed,
            };
            let decoded = decode_jpeg_lossless_frames(&info, bot, fragments)?;
            decoded
                .into_iter()
                .map(|samples| Frame { samples })
                .collect()
        }
        (
            TransferSyntax::ExplicitVrLittleEndian | TransferSyntax::ImplicitVrLittleEndian,
            PixelDataRaw::Defined { .. },
        ) => {
            let bytes = defined_pixel_bytes(&validated.pixel_data, data)?;
            let bytes_per_sample = usize::from(validated.bits_allocated / 8);
            let mut frames = Vec::with_capacity(validated.number_of_frames);
            for frame_index in 0..validated.number_of_frames {
                let mut samples = Vec::with_capacity(validated.samples_per_frame);
                let base = frame_index * validated.samples_per_frame * bytes_per_sample;
                for sample_index in 0..validated.samples_per_frame {
                    let offset = base + sample_index * bytes_per_sample;
                    let raw = match validated.bits_allocated {
                        8 => u32::from(bytes[offset]),
                        16 => {
                            let word = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
                            u32::from(word)
                        }
                        _ => return Err(parse_error("BitsAllocated must be 8 or 16")),
                    };
                    samples.push(decode_sample(raw, validated.bits_stored, signed));
                }
                frames.push(Frame { samples });
            }
            frames
        }
        _ => {
            return Err(parse_error(
                "invalid PixelData / transfer syntax combination",
            ));
        }
    };
    Ok(frames)
}

fn decode_uncompressed_frame_compact(
    validated: &ValidatedImage,
    data: &[u8],
    frame_index: usize,
) -> Result<Vec<u16>, Error> {
    let bytes = defined_pixel_bytes(&validated.pixel_data, data)?;
    let bytes_per_sample = usize::from(validated.bits_allocated / 8);
    let frame_bytes = validated
        .samples_per_frame
        .checked_mul(bytes_per_sample)
        .ok_or_else(|| parse_error("frame byte count overflow"))?;
    let base = frame_index
        .checked_mul(frame_bytes)
        .ok_or_else(|| parse_error("frame byte offset overflow"))?;
    let end = base
        .checked_add(frame_bytes)
        .ok_or_else(|| parse_error("frame byte end overflow"))?;
    let frame = bytes.get(base..end).ok_or_else(|| {
        parse_error(format!(
            "uncompressed frame {frame_index} is outside PixelData bounds"
        ))
    })?;
    let signed = validated.pixel_representation == 1;
    let mut samples = Vec::with_capacity(validated.samples_per_frame);
    match validated.bits_allocated {
        8 => {
            for &byte in frame {
                let value = decode_sample(u32::from(byte), validated.bits_stored, signed);
                samples.push(pack_raw_sample(value, signed));
            }
        }
        16 => {
            let (words, _) = frame.as_chunks::<2>();
            for word in words {
                let raw = u32::from(u16::from_le_bytes(*word));
                let value = decode_sample(raw, validated.bits_stored, signed);
                samples.push(pack_raw_sample(value, signed));
            }
        }
        _ => return Err(parse_error("BitsAllocated must be 8 or 16")),
    }
    Ok(samples)
}

fn decode_selected_compact_frames(
    validated: &ValidatedImage,
    data: &[u8],
    requested: &[usize],
) -> Result<CompactDecodedFrames, Error> {
    let signed = validated.pixel_representation == 1;
    let mut results: Vec<Option<Vec<u16>>> = vec![None; requested.len()];
    match (validated.transfer_syntax, &validated.pixel_data) {
        (TransferSyntax::RleLossless, PixelDataRaw::Encapsulated { bot, fragments }) => {
            decode_rle_frames_selected(
                validated.number_of_frames,
                validated.samples_per_frame,
                validated.bits_allocated,
                validated.bits_stored,
                signed,
                bot,
                fragments,
                requested,
                |frame_index, samples| {
                    let position = requested.binary_search(&frame_index).map_err(|_| {
                        parse_error("internal error: decoded RLE frame was not requested")
                    })?;
                    results[position] = Some(
                        samples
                            .into_iter()
                            .map(|value| pack_raw_sample(value, signed))
                            .collect(),
                    );
                    Ok(())
                },
            )?;
        }
        (
            TransferSyntax::JpegBaseline | TransferSyntax::JpegExtended,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = JpegDctInfo {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                bits_allocated: validated.bits_allocated,
                bits_stored: validated.bits_stored,
                signed,
                extended: validated.transfer_syntax == TransferSyntax::JpegExtended,
            };
            decode_jpeg_dct_frames_selected(
                &info,
                bot,
                fragments,
                requested,
                |frame_index, samples| {
                    let position = requested.binary_search(&frame_index).map_err(|_| {
                        parse_error("internal error: decoded JPEG DCT frame was not requested")
                    })?;
                    results[position] = Some(
                        samples
                            .into_iter()
                            .map(|value| pack_raw_sample(value, signed))
                            .collect(),
                    );
                    Ok(())
                },
            )?;
        }
        (
            TransferSyntax::JpegLsLossless | TransferSyntax::JpegLsNearLossless,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = JpegLsInfo {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                bits_allocated: validated.bits_allocated,
                bits_stored: validated.bits_stored,
                signed,
                near_allowed: validated.transfer_syntax == TransferSyntax::JpegLsNearLossless,
            };
            decode_jpeg_ls_frames_selected(
                &info,
                bot,
                fragments,
                requested,
                |frame_index, samples| {
                    let position = requested.binary_search(&frame_index).map_err(|_| {
                        parse_error("internal error: decoded JPEG-LS frame was not requested")
                    })?;
                    results[position] = Some(
                        samples
                            .into_iter()
                            .map(|value| pack_raw_sample(value, signed))
                            .collect(),
                    );
                    Ok(())
                },
            )?;
        }
        (
            TransferSyntax::JpegLosslessProcess14 | TransferSyntax::JpegLosslessSv1,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = JpegLosslessInfo {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                bits_allocated: validated.bits_allocated,
                bits_stored: validated.bits_stored,
                signed,
            };
            decode_jpeg_lossless_frames_selected(
                &info,
                bot,
                fragments,
                requested,
                |frame_index, samples| {
                    let position = requested.binary_search(&frame_index).map_err(|_| {
                        parse_error("internal error: decoded JPEG frame was not requested")
                    })?;
                    results[position] = Some(
                        samples
                            .into_iter()
                            .map(|value| pack_raw_sample(value, signed))
                            .collect(),
                    );
                    Ok(())
                },
            )?;
        }
        (
            TransferSyntax::ExplicitVrLittleEndian | TransferSyntax::ImplicitVrLittleEndian,
            PixelDataRaw::Defined { .. },
        ) => {
            for (position, &frame_index) in requested.iter().enumerate() {
                results[position] = Some(decode_uncompressed_frame_compact(
                    validated,
                    data,
                    frame_index,
                )?);
            }
        }
        _ => {
            return Err(parse_error(
                "invalid PixelData / transfer syntax combination",
            ));
        }
    }
    requested
        .iter()
        .enumerate()
        .map(|(position, &frame_index)| {
            let samples = results[position].take().ok_or_else(|| {
                parse_error(format!(
                    "internal error: requested frame {frame_index} was not decoded"
                ))
            })?;
            Ok((frame_index, samples))
        })
        .collect()
}

fn parse_part10_fields(data: &[u8]) -> Result<(TransferSyntax, RawFields), Error> {
    if data.len() < 132 {
        return Err(parse_error(
            "not a DICOM Part 10 file: truncated before the 128-byte preamble and DICM magic",
        ));
    }
    let magic = data
        .get(128..132)
        .ok_or_else(|| parse_error("not a DICOM Part 10 file: missing DICM magic"))?;
    if magic != b"DICM" {
        return Err(parse_error(
            "not a DICOM Part 10 file: missing DICM magic at byte offset 128",
        ));
    }
    let mut pos = 132usize;
    let transfer_syntax_uid = parse_transfer_syntax_uid(data, &mut pos)?;
    let transfer_syntax = TransferSyntax::from_uid(&transfer_syntax_uid)?;
    let implicit = transfer_syntax == TransferSyntax::ImplicitVrLittleEndian;
    let fields = parse_dataset(data, pos, implicit)?;
    Ok((transfer_syntax, fields))
}

fn extract_mosaic_tile<T: Copy>(
    samples: &[T],
    stored_cols: usize,
    spec: &MosaicSpec,
    slice_index: usize,
) -> Result<Vec<T>, Error> {
    let tile_row = slice_index / spec.grid;
    let tile_col = slice_index % spec.grid;
    let mut out = Vec::with_capacity(spec.tile_rows.saturating_mul(spec.tile_cols));
    for row in 0..spec.tile_rows {
        let stored_row = tile_row
            .checked_mul(spec.tile_rows)
            .and_then(|base| base.checked_add(row))
            .ok_or_else(|| parse_error("mosaic tile row overflow"))?;
        let start = stored_row
            .checked_mul(stored_cols)
            .and_then(|base| base.checked_add(tile_col.checked_mul(spec.tile_cols)?))
            .ok_or_else(|| parse_error("mosaic tile offset overflow"))?;
        let end = start
            .checked_add(spec.tile_cols)
            .ok_or_else(|| parse_error("mosaic tile end overflow"))?;
        let row_samples = samples
            .get(start..end)
            .ok_or_else(|| parse_error("mosaic tile exceeds decoded frame bounds"))?;
        out.extend_from_slice(row_samples);
    }
    Ok(out)
}

fn expand_mosaic_frames(
    validated: &ValidatedImage,
    stored_frames: Vec<Frame>,
) -> Result<Vec<Frame>, Error> {
    let Some(spec) = &validated.mosaic else {
        return Ok(stored_frames);
    };
    if stored_frames.len() != 1 {
        return Err(parse_error(
            "internal error: mosaic decoding did not produce one stored frame",
        ));
    }
    let source = &stored_frames[0].samples;
    let mut frames = Vec::with_capacity(spec.slices);
    for slice_index in 0..spec.slices {
        frames.push(Frame {
            samples: extract_mosaic_tile(source, validated.cols, spec, slice_index)?,
        });
    }
    Ok(frames)
}

/// Parse a DICOM Part 10 file from memory using an explicit decoded-sample
/// memory budget in bytes.
pub fn parse_dicom_with_memory_limit(
    data: &[u8],
    memory_budget_bytes: usize,
) -> Result<DicomImage, Error> {
    let (transfer_syntax, fields) = parse_part10_fields(data)?;
    let validated =
        validate_image_fields(transfer_syntax, fields, false, memory_budget_bytes, data)?;
    let total_samples = validated
        .samples_per_frame
        .checked_mul(validated.number_of_frames)
        .ok_or_else(|| parse_error("pixel sample count overflow"))?;
    ensure_decode_memory_budget(
        total_samples,
        BYTES_PER_PUBLIC_SAMPLE,
        memory_budget_bytes,
        "the fully decoded image",
    )?;
    let mut image = validated.metadata_image();
    let decoded = decode_frames(&validated, data)?;
    image.frames = expand_mosaic_frames(&validated, decoded)?;
    Ok(image)
}

/// Parse a DICOM Part 10 file from memory.
pub fn parse_dicom(data: &[u8]) -> Result<DicomImage, Error> {
    parse_dicom_with_memory_limit(data, configured_decode_memory_budget()?)
}

/// Decode only the selected frames from a DICOM file into compact 16-bit raw
/// sample storage. Metadata and frame geometry are returned with an empty
/// public `frames` vector; decoded compact frames are keyed by frame index.
pub(crate) type CompactDecodedFrames = Vec<(usize, Vec<u16>)>;

pub(crate) fn parse_dicom_selected_frames(
    data: &[u8],
    requested: &[usize],
) -> Result<(DicomImage, CompactDecodedFrames), Error> {
    let memory_budget_bytes = configured_decode_memory_budget()?;
    let (transfer_syntax, fields) = parse_part10_fields(data)?;
    let validated =
        validate_image_fields(transfer_syntax, fields, false, memory_budget_bytes, data)?;
    let mut sorted = requested.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    for &frame_index in &sorted {
        if frame_index >= validated.logical_number_of_frames {
            return Err(parse_error(format!(
                "frame index {frame_index} is out of range 0..{}",
                validated.logical_number_of_frames
            )));
        }
    }
    let logical_samples_per_frame = validated
        .logical_rows
        .checked_mul(validated.logical_cols)
        .ok_or_else(|| parse_error("logical frame sample count overflow"))?;
    let decode_samples = logical_samples_per_frame
        .checked_mul(sorted.len())
        .ok_or_else(|| parse_error("selected frame sample count overflow"))?;
    ensure_decode_memory_budget(
        decode_samples,
        BYTES_PER_COMPACT_SAMPLE,
        memory_budget_bytes,
        "selected frames",
    )?;
    let image = validated.metadata_image();
    let frames = if let Some(spec) = &validated.mosaic {
        let stored = decode_selected_compact_frames(&validated, data, &[0])?;
        let source = stored
            .first()
            .map(|(_, samples)| samples.as_slice())
            .ok_or_else(|| parse_error("mosaic stored frame was not decoded"))?;
        let mut frames = Vec::with_capacity(sorted.len());
        for &slice_index in &sorted {
            frames.push((
                slice_index,
                extract_mosaic_tile(source, validated.cols, spec, slice_index)?,
            ));
        }
        frames
    } else {
        decode_selected_compact_frames(&validated, data, &sorted)?
    };
    Ok((image, frames))
}

/// Parse and validate DICOM metadata and pixel-payload structure without
/// decoding pixel samples. The returned image has an empty `frames` vector.
pub(crate) fn parse_dicom_metadata(data: &[u8]) -> Result<DicomImage, Error> {
    let memory_budget_bytes = configured_decode_memory_budget()?;
    let (transfer_syntax, fields) = parse_part10_fields(data)?;
    let validated =
        validate_image_fields(transfer_syntax, fields, true, memory_budget_bytes, data)?;
    Ok(validated.metadata_image())
}

/// Best-effort extraction of SeriesInstanceUID for reporting *why* a file was
/// skipped when full image parsing fails. Only safe, bounds-checked reads are
/// used; malformed input simply yields `None`.
pub(crate) fn extract_series_uid(data: &[u8]) -> Option<String> {
    if data.len() < 132 {
        return None;
    }
    let magic = data.get(128..132)?;
    if magic != b"DICM" {
        return None;
    }
    let mut pos = 132usize;
    let transfer_syntax_uid = parse_transfer_syntax_uid(data, &mut pos).ok()?;
    let implicit = match TransferSyntax::from_uid(&transfer_syntax_uid) {
        Ok(TransferSyntax::ImplicitVrLittleEndian) => true,
        Ok(_) => false,
        Err(_) => {
            // Standard compressed transfer syntaxes use Explicit VR Little
            // Endian datasets; Big Endian and Deflated need different byte
            // handling and are left unmapped.
            if transfer_syntax_uid == "1.2.840.10008.1.2.2"
                || transfer_syntax_uid == "1.2.840.10008.1.2.1.99"
            {
                return None;
            }
            false
        }
    };
    while pos < data.len() {
        let header = read_header(data, &mut pos, data.len(), !implicit).ok()?;
        if header.tag.0 == 0xFFFE {
            return None;
        }
        if header.tag == TAG_SERIES_UID {
            if header.length == UNDEFINED_LENGTH {
                return None;
            }
            let len = checked_item_len(header.length, "SeriesInstanceUID").ok()?;
            let value = read_bytes(data, &mut pos, len, data.len()).ok()?;
            let uid = decode_text(value).ok()?;
            return if uid.is_empty() { None } else { Some(uid) };
        }
        if header.length == UNDEFINED_LENGTH {
            if header.tag == TAG_PIXEL_DATA {
                return None;
            }
            let explicit_sq = !implicit && header.vr == Some(*b"SQ");
            if !explicit_sq && !implicit {
                return None;
            }
            skip_sequence(data, &mut pos, data.len(), implicit, 1, true).ok()?;
            continue;
        }
        let explicit_sq = !implicit && header.vr == Some(*b"SQ");
        if explicit_sq {
            let len = checked_item_len(header.length, "sequence value").ok()?;
            let value_end = pos.checked_add(len)?;
            if value_end > data.len() {
                return None;
            }
            skip_sequence(data, &mut pos, value_end, false, 1, false).ok()?;
            if pos != value_end {
                return None;
            }
            continue;
        }
        let len = checked_item_len(header.length, "element").ok()?;
        let _ = read_bytes(data, &mut pos, len, data.len()).ok()?;
    }
    None
}

/// Best-effort extraction of patient identifiers for redacting untrusted
/// free text from skipped or malformed files. Bounds-checked and never panics.
pub(crate) fn extract_patient_identifiers(data: &[u8]) -> PatientIdentifiers {
    let mut ids = PatientIdentifiers::default();
    if data.len() < 132 || data.get(128..132) != Some(b"DICM") {
        return ids;
    }
    let mut pos = 132usize;
    let Ok(transfer_syntax_uid) = parse_transfer_syntax_uid(data, &mut pos) else {
        return ids;
    };
    let implicit = match TransferSyntax::from_uid(&transfer_syntax_uid) {
        Ok(TransferSyntax::ImplicitVrLittleEndian) => true,
        Ok(_) => false,
        Err(_) => {
            if transfer_syntax_uid == "1.2.840.10008.1.2.2"
                || transfer_syntax_uid == "1.2.840.10008.1.2.1.99"
            {
                return ids;
            }
            false
        }
    };
    while pos < data.len() {
        let Ok(header) = read_header(data, &mut pos, data.len(), !implicit) else {
            break;
        };
        if header.tag.0 == 0xFFFE || header.tag == TAG_PIXEL_DATA {
            break;
        }
        if header.length == UNDEFINED_LENGTH {
            let explicit_sq = !implicit && header.vr == Some(*b"SQ");
            let legal_sequence =
                explicit_sq || implicit || (!implicit && header.vr == Some(*b"UN"));
            if !legal_sequence {
                break;
            }
            if skip_sequence(data, &mut pos, data.len(), implicit, 1, true).is_err() {
                break;
            }
            continue;
        }
        if !implicit && header.vr == Some(*b"SQ") {
            let Ok(len) = checked_item_len(header.length, "sequence value") else {
                break;
            };
            let Some(end) = pos.checked_add(len) else {
                break;
            };
            if end > data.len() {
                break;
            }
            pos = end;
            continue;
        }
        let Ok(len) = checked_item_len(header.length, "element") else {
            break;
        };
        let Ok(value) = read_bytes(data, &mut pos, len, data.len()) else {
            break;
        };
        let Ok(text) = decode_text(value) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        match header.tag {
            TAG_PATIENT_NAME => ids.patient_name = Some(text),
            TAG_PATIENT_ID => ids.patient_id = Some(text),
            TAG_ACCESSION_NUMBER => ids.accession_number = Some(text),
            TAG_PATIENT_BIRTH_DATE => ids.patient_birth_date = Some(text),
            _ => {}
        }
    }
    ids
}

/// Read and parse a DICOM Part 10 file from disk.
pub fn read_dicom(path: &Path) -> Result<DicomImage, Error> {
    let bytes = fs::read(path).map_err(|err| Error::Io(err).with_path(path))?;
    parse_dicom(&bytes).map_err(|err| err.with_path(path))
}
