use std::fs;
use std::path::Path;

use crate::dicom::jpeg_lossless::{
    JpegLosslessInfo, decode_jpeg_lossless_frames, validate_jpeg_lossless_frames,
};
use crate::dicom::rle::{EncapsulatedFragment, decode_rle_frames, decode_sample};
use crate::error::Error;

/// Transfer syntaxes supported by this engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferSyntax {
    ExplicitVrLittleEndian,
    ImplicitVrLittleEndian,
    RleLossless,
    JpegLosslessProcess14,
    JpegLosslessSv1,
}

impl TransferSyntax {
    pub const fn uid(self) -> &'static str {
        match self {
            TransferSyntax::ExplicitVrLittleEndian => "1.2.840.10008.1.2.1",
            TransferSyntax::ImplicitVrLittleEndian => "1.2.840.10008.1.2",
            TransferSyntax::RleLossless => "1.2.840.10008.1.2.5",
            TransferSyntax::JpegLosslessProcess14 => "1.2.840.10008.1.2.4.57",
            TransferSyntax::JpegLosslessSv1 => "1.2.840.10008.1.2.4.70",
        }
    }

    pub fn from_uid(uid: &str) -> Result<Self, Error> {
        match uid {
            "1.2.840.10008.1.2.1" => Ok(TransferSyntax::ExplicitVrLittleEndian),
            "1.2.840.10008.1.2" => Ok(TransferSyntax::ImplicitVrLittleEndian),
            "1.2.840.10008.1.2.5" => Ok(TransferSyntax::RleLossless),
            "1.2.840.10008.1.2.4.57" => Ok(TransferSyntax::JpegLosslessProcess14),
            "1.2.840.10008.1.2.4.70" => Ok(TransferSyntax::JpegLosslessSv1),
            other => Err(Error::Unsupported(format!(
                "unsupported transfer syntax UID {other}; supported transfer syntaxes are \
                 Explicit VR Little Endian (1.2.840.10008.1.2.1), Implicit VR Little Endian \
                 (1.2.840.10008.1.2), RLE Lossless (1.2.840.10008.1.2.5), JPEG Lossless \
                 Process 14 (1.2.840.10008.1.2.4.57), and JPEG Lossless SV1 \
                 (1.2.840.10008.1.2.4.70)"
            ))),
        }
    }
}

/// One decoded frame of raw integer samples in row-major order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub samples: Vec<i32>,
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
    pub frames: Vec<Frame>,
}

type Tag = (u16, u16);

const TAG_META_TS_UID: Tag = (0x0002, 0x0010);
const TAG_MODALITY: Tag = (0x0008, 0x0060);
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
const TAG_RESCALE_INTERCEPT: Tag = (0x0028, 0x1052);
const TAG_RESCALE_SLOPE: Tag = (0x0028, 0x1053);
const TAG_SPACING_BETWEEN_SLICES: Tag = (0x0018, 0x0088);
const TAG_SLICE_THICKNESS: Tag = (0x0018, 0x0050);
const TAG_PIXEL_DATA: Tag = (0x7FE0, 0x0010);
const TAG_MODALITY_LUT_SEQUENCE: Tag = (0x0028, 0x3000);
const TAG_SHARED_FUNCTIONAL_GROUPS_SEQUENCE: Tag = (0x5200, 0x9229);
const TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE: Tag = (0x5200, 0x9230);

const UNDEFINED_LENGTH: u32 = 0xFFFF_FFFF;
const TAG_ITEM: Tag = (0xFFFE, 0xE000);
const TAG_ITEM_DELIM: Tag = (0xFFFE, 0xE00D);
const TAG_SEQ_DELIM: Tag = (0xFFFE, 0xE0DD);
const MAX_SEQUENCE_DEPTH: usize = 64;
const MAX_DECODED_SAMPLES: usize = 16 * 1024 * 1024;
const MAX_FRAMES: usize = 65_535;
const MAX_RLE_FRAGMENTS: usize = 65_536;

#[derive(Debug)]
struct Header {
    tag: Tag,
    vr: Option<[u8; 2]>,
    length: u32,
}

fn parse_error(message: impl Into<String>) -> Error {
    Error::Parse(message.into())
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

fn decode_us(value: &[u8], name: &str) -> Result<u16, Error> {
    if value.len() != 2 {
        return Err(parse_error(format!(
            "{name} must have length 2 bytes, found {}",
            value.len()
        )));
    }
    Ok(u16::from_le_bytes([value[0], value[1]]))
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
    has_modality_lut_sequence: bool,
    has_enhanced_functional_groups: bool,
    pixel_data: Option<PixelDataRaw>,
}

#[derive(Debug, Clone)]
enum PixelDataRaw {
    Defined(Vec<u8>),
    Encapsulated {
        bot: Vec<u8>,
        fragments: Vec<EncapsulatedFragment>,
    },
}

impl RawFields {
    fn new() -> Self {
        Self {
            series_uid: None,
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
            has_modality_lut_sequence: false,
            has_enhanced_functional_groups: false,
            pixel_data: None,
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
            expect_vr(header, &[*b"DS"])?;
            if let Some(value) = decode_optional_ds(value, "SpacingBetweenSlices")? {
                RawFields::set(
                    &mut fields.spacing_between_slices,
                    value,
                    header.tag,
                    "SpacingBetweenSlices",
                )?;
            }
        }
        TAG_SLICE_THICKNESS => {
            expect_vr(header, &[*b"DS"])?;
            if let Some(value) = decode_optional_ds(value, "SliceThickness")? {
                RawFields::set(
                    &mut fields.slice_thickness,
                    value,
                    header.tag,
                    "SliceThickness",
                )?;
            }
        }
        TAG_INSTANCE_NUMBER => {
            expect_vr(header, &[*b"IS"])?;
            let text = decode_text(value)?;
            if text.is_empty() {
                return Ok(());
            }
            let number: i32 = text
                .parse()
                .map_err(|_| parse_error(format!("invalid InstanceNumber '{text}'")))?;
            RawFields::set(
                &mut fields.instance_number,
                number,
                header.tag,
                "InstanceNumber",
            )?;
        }
        TAG_PIXEL_DATA => {
            expect_vr(header, &[*b"OB", *b"OW"])?;
            RawFields::set(
                &mut fields.pixel_data,
                PixelDataRaw::Defined(value.to_vec()),
                header.tag,
                "PixelData",
            )?;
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
    } else if implicit && header.length == UNDEFINED_LENGTH {
        skip_sequence(data, pos, bound, true, depth + 1, true)
    } else if !implicit && header.vr == Some(*b"UN") && header.length == UNDEFINED_LENGTH {
        // Legal private UN element with undefined length: contents are an
        // Implicit VR Little Endian sequence.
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
            let value = read_bytes(data, &mut pos, len, data.len())?;
            RawFields::set(
                &mut fields.pixel_data,
                PixelDataRaw::Defined(value.to_vec()),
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

struct ValidatedImage {
    transfer_syntax: TransferSyntax,
    series_uid: String,
    modality: String,
    rows: usize,
    cols: usize,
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
    instance_number: Option<i32>,
    monochrome1: bool,
    pixel_data: PixelDataRaw,
    samples_per_frame: usize,
}

impl ValidatedImage {
    fn metadata_image(&self) -> DicomImage {
        DicomImage {
            transfer_syntax: self.transfer_syntax,
            series_uid: self.series_uid.clone(),
            modality: self.modality.clone(),
            rows: self.rows,
            cols: self.cols,
            samples_per_pixel: self.samples_per_pixel,
            bits_allocated: self.bits_allocated,
            bits_stored: self.bits_stored,
            high_bit: self.high_bit,
            pixel_representation: self.pixel_representation,
            number_of_frames: self.number_of_frames,
            pixel_spacing_mm: self.pixel_spacing_mm,
            image_position: self.image_position,
            image_orientation: self.image_orientation,
            rescale_slope: self.rescale_slope,
            rescale_intercept: self.rescale_intercept,
            spacing_between_slices_mm: self.spacing_between_slices_mm,
            slice_thickness_mm: self.slice_thickness_mm,
            instance_number: self.instance_number,
            monochrome1: self.monochrome1,
            frames: Vec::new(),
        }
    }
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

fn validate_image_fields(
    transfer_syntax: TransferSyntax,
    fields: RawFields,
    validate_payload_structure: bool,
) -> Result<ValidatedImage, Error> {
    if fields.has_modality_lut_sequence {
        return Err(Error::Unsupported(
            "Modality LUT Sequence (0028,3000) is not supported; refusing to report un-LUTed values"
                .to_string(),
        ));
    }
    let number_of_frames = fields.number_of_frames.unwrap_or(1);
    if fields.has_enhanced_functional_groups
        || (number_of_frames > 1
            && (fields.pixel_spacing.is_none()
                || fields.image_position.is_none()
                || fields.image_orientation.is_none()))
    {
        return Err(Error::Unsupported(format!(
            "enhanced multi-frame DICOM (NumberOfFrames={number_of_frames} with per-frame/shared functional groups or missing top-level geometry) is not supported; only single-frame image series are supported"
        )));
    }
    if fields.pixel_data.is_none() {
        return Err(parse_error(
            "missing PixelData (7FE0,0010); file is not a supported image object",
        ));
    }
    let series_uid = fields
        .series_uid
        .ok_or_else(|| parse_error("missing SeriesInstanceUID (0020,000E)"))?;
    if series_uid.is_empty() {
        return Err(parse_error("SeriesInstanceUID (0020,000E) is empty"));
    }
    let modality = fields
        .modality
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
    let pixel_data = fields
        .pixel_data
        .ok_or_else(|| parse_error("missing PixelData (7FE0,0010)"))?;
    let pixel_spacing_values = fields
        .pixel_spacing
        .ok_or_else(|| parse_error("missing PixelSpacing (0028,0030)"))?;
    if pixel_spacing_values[0] <= 0.0 || pixel_spacing_values[1] <= 0.0 {
        return Err(parse_error("PixelSpacing values must be positive"));
    }
    let image_position = fields
        .image_position
        .ok_or_else(|| parse_error("missing ImagePositionPatient (0020,0032)"))?;
    let image_orientation = fields
        .image_orientation
        .ok_or_else(|| parse_error("missing ImageOrientationPatient (0020,0037)"))?;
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
    let total_samples = samples_per_frame
        .checked_mul(number_of_frames)
        .ok_or_else(|| parse_error("pixel sample count overflow"))?;
    if total_samples > MAX_DECODED_SAMPLES {
        return Err(parse_error(format!(
            "decoded pixel count {total_samples} exceeds the safety limit of {MAX_DECODED_SAMPLES} samples"
        )));
    }
    let signed = pixel_representation == 1;

    match (transfer_syntax, &pixel_data) {
        (TransferSyntax::RleLossless, PixelDataRaw::Defined(_)) => {
            return Err(parse_error(
                "RLE Lossless requires encapsulated Pixel Data with undefined length",
            ));
        }
        (
            TransferSyntax::JpegLosslessProcess14 | TransferSyntax::JpegLosslessSv1,
            PixelDataRaw::Defined(_),
        ) => {
            return Err(parse_error(
                "JPEG Lossless requires encapsulated Pixel Data with undefined length",
            ));
        }
        (
            TransferSyntax::ExplicitVrLittleEndian | TransferSyntax::ImplicitVrLittleEndian,
            PixelDataRaw::Encapsulated { .. },
        ) => {
            return Err(Error::Unsupported(
                "encapsulated Pixel Data requires RLE Lossless or JPEG Lossless transfer syntax"
                    .to_string(),
            ));
        }
        (
            TransferSyntax::ExplicitVrLittleEndian | TransferSyntax::ImplicitVrLittleEndian,
            PixelDataRaw::Defined(bytes),
        ) => {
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
    }

    Ok(ValidatedImage {
        transfer_syntax,
        series_uid,
        modality,
        rows,
        cols,
        samples_per_pixel,
        bits_allocated,
        bits_stored,
        high_bit,
        pixel_representation,
        number_of_frames,
        pixel_spacing_mm: pixel_spacing_values,
        image_position,
        image_orientation,
        rescale_slope: fields.rescale_slope.unwrap_or(1.0),
        rescale_intercept: fields.rescale_intercept.unwrap_or(0.0),
        spacing_between_slices_mm: fields.spacing_between_slices,
        slice_thickness_mm: fields.slice_thickness,
        instance_number: fields.instance_number,
        monochrome1,
        pixel_data,
        samples_per_frame,
    })
}

fn decode_frames(validated: &ValidatedImage) -> Result<Vec<Frame>, Error> {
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
            PixelDataRaw::Defined(bytes),
        ) => {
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

/// Parse a DICOM Part 10 file from memory.
pub fn parse_dicom(data: &[u8]) -> Result<DicomImage, Error> {
    let (transfer_syntax, fields) = parse_part10_fields(data)?;
    let validated = validate_image_fields(transfer_syntax, fields, false)?;
    let mut image = validated.metadata_image();
    image.frames = decode_frames(&validated)?;
    Ok(image)
}

/// Parse and validate DICOM metadata and pixel-payload structure without
/// decoding pixel samples. The returned image has an empty `frames` vector.
pub(crate) fn parse_dicom_metadata(data: &[u8]) -> Result<DicomImage, Error> {
    let (transfer_syntax, fields) = parse_part10_fields(data)?;
    let validated = validate_image_fields(transfer_syntax, fields, true)?;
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

/// Read and parse a DICOM Part 10 file from disk.
pub fn read_dicom(path: &Path) -> Result<DicomImage, Error> {
    let bytes = fs::read(path).map_err(|err| Error::Io(err).with_path(path))?;
    parse_dicom(&bytes).map_err(|err| err.with_path(path))
}
