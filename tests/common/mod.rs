#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub type Tag = (u16, u16);

pub const TS_IMPLICIT_LE: &str = "1.2.840.10008.1.2";
pub const TS_EXPLICIT_LE: &str = "1.2.840.10008.1.2.1";
pub const TS_RLE_LOSSLESS: &str = "1.2.840.10008.1.2.5";
pub const TS_JPEG_BASELINE: &str = "1.2.840.10008.1.2.4.50";
pub const TS_JPEG_EXTENDED: &str = "1.2.840.10008.1.2.4.51";
pub const TS_JPEG_LOSSLESS_P14: &str = "1.2.840.10008.1.2.4.57";
pub const TS_JPEG_LOSSLESS_SV1: &str = "1.2.840.10008.1.2.4.70";
pub const TS_JPEG_LS_LOSSLESS: &str = "1.2.840.10008.1.2.4.80";
pub const TS_JPEG_LS_NEAR: &str = "1.2.840.10008.1.2.4.81";
pub const TS_JPEG2000_LOSSLESS: &str = "1.2.840.10008.1.2.4.90";
pub const TS_JPEG2000_LOSSY: &str = "1.2.840.10008.1.2.4.91";

pub mod cli;
pub mod color;
pub mod doctor;
pub mod facts;
pub mod gunzip;
pub mod j2k;
pub mod jpeg;
pub mod jpeg_dct;
pub mod jpeg_ls;
pub mod mcp;
pub mod nifti;
pub mod pack;
pub mod pet;
pub mod viewer;

pub const TAG_SERIES_UID: Tag = (0x0020, 0x000E);
pub const TAG_MODALITY: Tag = (0x0008, 0x0060);
pub const TAG_INSTANCE_NUMBER: Tag = (0x0020, 0x0013);
pub const TAG_IPP: Tag = (0x0020, 0x0032);
pub const TAG_IOP: Tag = (0x0020, 0x0037);
pub const TAG_PIXEL_SPACING: Tag = (0x0028, 0x0030);
pub const TAG_ROWS: Tag = (0x0028, 0x0010);
pub const TAG_COLS: Tag = (0x0028, 0x0011);
pub const TAG_BITS_ALLOCATED: Tag = (0x0028, 0x0100);
pub const TAG_BITS_STORED: Tag = (0x0028, 0x0101);
pub const TAG_HIGH_BIT: Tag = (0x0028, 0x0102);
pub const TAG_PIXEL_REPRESENTATION: Tag = (0x0028, 0x0103);
pub const TAG_SAMPLES_PER_PIXEL: Tag = (0x0028, 0x0002);
pub const TAG_NUMBER_OF_FRAMES: Tag = (0x0028, 0x0008);
pub const TAG_RESCALE_INTERCEPT: Tag = (0x0028, 0x1052);
pub const TAG_RESCALE_SLOPE: Tag = (0x0028, 0x1053);
pub const TAG_SPACING_BETWEEN_SLICES: Tag = (0x0018, 0x0088);
pub const TAG_SLICE_THICKNESS: Tag = (0x0018, 0x0050);
pub const TAG_PIXEL_DATA: Tag = (0x7FE0, 0x0010);

pub const TAG_ITEM: Tag = (0xFFFE, 0xE000);
pub const TAG_ITEM_DELIM: Tag = (0xFFFE, 0xE00D);
pub const TAG_SEQ_DELIM: Tag = (0xFFFE, 0xE0DD);

pub const LONG_VRS: [&str; 13] = [
    "OB", "OD", "OF", "OL", "OV", "OW", "SQ", "SV", "UC", "UN", "UR", "UT", "UV",
];

fn is_long_vr(vr: &str) -> bool {
    LONG_VRS.contains(&vr)
}

fn pad_byte(vr: &str) -> u8 {
    match vr {
        "UI" => 0,
        "AE" | "AS" | "CS" | "DA" | "DS" | "DT" | "IS" | "LO" | "LT" | "PN" | "SH" | "ST"
        | "TM" | "UC" | "UR" | "UT" => b' ',
        _ => 0,
    }
}

pub fn tag_bytes(tag: Tag) -> [u8; 4] {
    let mut out = [0u8; 4];
    out[..2].copy_from_slice(&tag.0.to_le_bytes());
    out[2..].copy_from_slice(&tag.1.to_le_bytes());
    out
}

pub fn pad_even(mut value: Vec<u8>, pad: u8) -> Vec<u8> {
    if value.len() % 2 == 1 {
        value.push(pad);
    }
    value
}

/// Explicit-VR element with no padding applied by this helper.
pub fn explicit_elem_no_pad(tag: Tag, vr: &str, value: &[u8]) -> Vec<u8> {
    assert_eq!(vr.len(), 2, "VR must be two bytes");
    let mut out = Vec::new();
    out.extend_from_slice(&tag_bytes(tag));
    out.extend_from_slice(vr.as_bytes());
    if is_long_vr(vr) {
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&(value.len() as u32).to_le_bytes());
    } else {
        assert!(
            value.len() <= u16::MAX as usize,
            "short VR value too long for test helper"
        );
        out.extend_from_slice(&(value.len() as u16).to_le_bytes());
    }
    out.extend_from_slice(value);
    out
}

/// Explicit-VR element padded to even length according to its VR.
pub fn explicit_elem(tag: Tag, vr: &str, value: &[u8]) -> Vec<u8> {
    let padded = pad_even(value.to_vec(), pad_byte(vr));
    explicit_elem_no_pad(tag, vr, &padded)
}

/// Implicit-VR element with no padding applied by this helper.
pub fn implicit_elem_no_pad(tag: Tag, value: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&tag_bytes(tag));
    out.extend_from_slice(&(value.len() as u32).to_le_bytes());
    out.extend_from_slice(value);
    out
}

/// Implicit-VR element padded to even length with NUL.
pub fn implicit_elem(tag: Tag, value: &[u8]) -> Vec<u8> {
    let padded = pad_even(value.to_vec(), 0);
    implicit_elem_no_pad(tag, &padded)
}

pub fn item_defined(payload: &[u8]) -> Vec<u8> {
    let mut out = tag_bytes(TAG_ITEM).to_vec();
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

pub fn item_undefined(payload: &[u8]) -> Vec<u8> {
    let mut out = tag_bytes(TAG_ITEM).to_vec();
    out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    out.extend_from_slice(payload);
    out.extend_from_slice(&tag_bytes(TAG_ITEM_DELIM));
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}

pub fn sequence_explicit(tag: Tag, items: &[Vec<u8>], undefined: bool) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    let mut out = tag_bytes(tag).to_vec();
    out.extend_from_slice(b"SQ");
    out.extend_from_slice(&[0, 0]);
    if undefined {
        out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(&tag_bytes(TAG_SEQ_DELIM));
        out.extend_from_slice(&0u32.to_le_bytes());
    } else {
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
    }
    out
}

pub fn sequence_implicit(tag: Tag, items: &[Vec<u8>], undefined: bool) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&tag_bytes(tag));
    if undefined {
        out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(&tag_bytes(TAG_SEQ_DELIM));
        out.extend_from_slice(&0u32.to_le_bytes());
    } else {
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
    }
    out
}

pub fn preamble_dicm() -> Vec<u8> {
    let mut out = vec![0u8; 128];
    out.extend_from_slice(b"DICM");
    out
}

pub fn file_meta(ts_uid: &str) -> Vec<u8> {
    let mut out = preamble_dicm();
    out.extend_from_slice(&explicit_elem((0x0002, 0x0001), "OB", &[0, 1]));
    out.extend_from_slice(&explicit_elem((0x0002, 0x0010), "UI", ts_uid.as_bytes()));
    out
}

pub fn ds(v: f64) -> String {
    format!("{v}")
}

pub fn ds_multi(values: &[f64]) -> String {
    values.iter().map(|v| ds(*v)).collect::<Vec<_>>().join("\\")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestSyntax {
    Explicit,
    Implicit,
    Rle,
}

impl TestSyntax {
    pub fn transfer_syntax_uid(self) -> &'static str {
        match self {
            TestSyntax::Explicit => TS_EXPLICIT_LE,
            TestSyntax::Implicit => TS_IMPLICIT_LE,
            TestSyntax::Rle => TS_RLE_LOSSLESS,
        }
    }

    fn dataset_is_implicit(self) -> bool {
        matches!(self, TestSyntax::Implicit)
    }
}

#[derive(Clone, Debug)]
pub struct ImageSpec {
    pub series_uid: String,
    pub modality: String,
    pub rows: u16,
    pub cols: u16,
    pub bits_allocated: u16,
    pub bits_stored: Option<u16>,
    pub high_bit: Option<u16>,
    pub pixel_representation: u16,
    pub samples_per_pixel: u16,
    pub samples: Vec<i32>,
    pub spacing: [f64; 2],
    pub ipp: [f64; 3],
    pub iop: [f64; 6],
    pub slope: f64,
    pub intercept: f64,
    pub instance_number: i32,
    pub number_of_frames: Option<u32>,
    pub slice_spacing_hint: Option<f64>,
    pub slice_thickness: Option<f64>,
    pub syntax: TestSyntax,
    /// Pre-encoded elements inserted after the standard metadata and before
    /// Pixel Data. They must use the same encoding as the dataset syntax.
    pub extra_elements: Vec<Vec<u8>>,
    pub rle_empty_bot: bool,
}

impl ImageSpec {
    pub fn new(series_uid: &str, rows: u16, cols: u16, samples: Vec<i32>) -> Self {
        Self {
            series_uid: series_uid.to_string(),
            modality: "CT".to_string(),
            rows,
            cols,
            bits_allocated: 16,
            bits_stored: None,
            high_bit: None,
            pixel_representation: 0,
            samples_per_pixel: 1,
            samples,
            spacing: [1.0, 1.0],
            ipp: [0.0, 0.0, 0.0],
            iop: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            slope: 1.0,
            intercept: 0.0,
            instance_number: 1,
            number_of_frames: None,
            slice_spacing_hint: None,
            slice_thickness: None,
            syntax: TestSyntax::Explicit,
            extra_elements: Vec::new(),
            rle_empty_bot: false,
        }
    }
}

fn elem_for(syntax: TestSyntax, tag: Tag, vr: &str, value: &[u8]) -> Vec<u8> {
    if syntax.dataset_is_implicit() {
        implicit_elem(tag, value)
    } else {
        explicit_elem(tag, vr, value)
    }
}

fn text_elem(syntax: TestSyntax, tag: Tag, vr: &str, text: &str) -> Vec<u8> {
    elem_for(syntax, tag, vr, text.as_bytes())
}

fn us_elem(syntax: TestSyntax, tag: Tag, value: u16) -> Vec<u8> {
    elem_for(syntax, tag, "US", &value.to_le_bytes())
}

pub fn packbits_encode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut literals: Vec<u8> = Vec::new();
    let mut i = 0usize;
    while i < input.len() {
        let mut run = 1usize;
        while i + run < input.len() && run < 128 && input[i + run] == input[i] {
            run += 1;
        }
        if run >= 3 {
            flush_literals(&mut out, &mut literals);
            // A run was capped at 128, so the control byte is always 129..=254.
            out.push((257 - run) as u8);
            out.push(input[i]);
            i += run;
        } else {
            literals.push(input[i]);
            i += 1;
            if literals.len() == 128 {
                flush_literals(&mut out, &mut literals);
            }
        }
    }
    flush_literals(&mut out, &mut literals);
    out
}

fn flush_literals(out: &mut Vec<u8>, literals: &mut Vec<u8>) {
    let mut start = 0usize;
    while start < literals.len() {
        let chunk = (literals.len() - start).min(128);
        out.push((chunk - 1) as u8);
        out.extend_from_slice(&literals[start..start + chunk]);
        start += chunk;
    }
    literals.clear();
}

fn rle_frame(segments: &[Vec<u8>]) -> Vec<u8> {
    let encoded: Vec<Vec<u8>> = segments.iter().map(|s| packbits_encode(s)).collect();
    rle_frame_with_encoded_segments(&encoded)
}

/// Build an RLE frame header + already PackBits-encoded segment payloads.
pub fn rle_frame_with_encoded_segments(encoded: &[Vec<u8>]) -> Vec<u8> {
    let mut header = [0u32; 16];
    header[0] = encoded.len() as u32;
    let mut offset = 64usize;
    for (i, segment) in encoded.iter().enumerate() {
        header[i + 1] = offset as u32;
        offset += segment.len();
    }
    let mut out = Vec::with_capacity(offset);
    for word in header {
        out.extend_from_slice(&word.to_le_bytes());
    }
    for segment in encoded {
        out.extend_from_slice(segment);
    }
    out
}

fn rle_segments(spec: &ImageSpec, frame_samples: &[i32]) -> Vec<Vec<u8>> {
    match spec.bits_allocated {
        8 => {
            let seg = frame_samples
                .iter()
                .map(|&s| (s as u32 & 0xFF) as u8)
                .collect();
            vec![seg]
        }
        16 => {
            let mut high = Vec::with_capacity(frame_samples.len());
            let mut low = Vec::with_capacity(frame_samples.len());
            for &s in frame_samples {
                let word = (s as u32 & 0xFFFF) as u16;
                high.push((word >> 8) as u8);
                low.push((word & 0xFF) as u8);
            }
            vec![high, low]
        }
        other => panic!("unsupported bits_allocated in test helper: {other}"),
    }
}

fn encapsulated_rle_bytes(spec: &ImageSpec, frames: usize) -> Vec<u8> {
    let fragments: Vec<Vec<u8>> = (0..frames).map(|f| rle_frame_for_spec(spec, f)).collect();
    let mut bot_offsets: Vec<u32> = Vec::new();
    if !(spec.rle_empty_bot || frames == 1) {
        let mut offset = 0usize;
        for fragment in &fragments {
            bot_offsets.push(offset as u32);
            offset += 8 + fragment.len();
        }
    }
    encapsulated_pixel_data(&bot_offsets, &fragments)
}

/// Build one padded RLE frame for `spec` using the synthetic test encoder.
pub fn rle_frame_for_spec(spec: &ImageSpec, frame_index: usize) -> Vec<u8> {
    let frame_len = spec.rows as usize * spec.cols as usize;
    let start = frame_index * frame_len;
    let segs = rle_segments(spec, &spec.samples[start..start + frame_len]);
    let mut frame = rle_frame(&segs);
    if frame.len() % 2 == 1 {
        frame.push(0);
    }
    frame
}

/// Encode a complete explicit-VR encapsulated Pixel Data element.
pub fn encapsulated_pixel_data(bot_offsets: &[u32], fragments: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&tag_bytes(TAG_PIXEL_DATA));
    out.extend_from_slice(b"OB");
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());

    out.extend_from_slice(&tag_bytes(TAG_ITEM));
    out.extend_from_slice(&((bot_offsets.len() * 4) as u32).to_le_bytes());
    for &offset in bot_offsets {
        out.extend_from_slice(&offset.to_le_bytes());
    }

    for fragment in fragments {
        out.extend_from_slice(&tag_bytes(TAG_ITEM));
        out.extend_from_slice(&(fragment.len() as u32).to_le_bytes());
        out.extend_from_slice(fragment);
    }

    out.extend_from_slice(&tag_bytes(TAG_SEQ_DELIM));
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}

fn uncompressed_pixel_bytes(spec: &ImageSpec, frames: usize) -> (&'static str, Vec<u8>) {
    let expected = spec.rows as usize * spec.cols as usize * frames;
    assert_eq!(
        spec.samples.len(),
        expected,
        "test sample count must equal rows*cols*frames"
    );
    let mut data = Vec::new();
    match spec.bits_allocated {
        8 => {
            for &s in &spec.samples {
                data.push((s as u32 & 0xFF) as u8);
            }
            ("OB", pad_even(data, 0))
        }
        16 => {
            for &s in &spec.samples {
                let word = (s as u32 & 0xFFFF) as u16;
                data.extend_from_slice(&word.to_le_bytes());
            }
            ("OW", pad_even(data, 0))
        }
        other => panic!("unsupported bits_allocated in test helper: {other}"),
    }
}

/// Standard metadata plus any extra elements, encoded for the dataset syntax,
/// without the Pixel Data element.
pub fn metadata_dataset_bytes(spec: &ImageSpec) -> Vec<u8> {
    let syntax = if spec.syntax == TestSyntax::Implicit {
        TestSyntax::Implicit
    } else {
        TestSyntax::Explicit
    };
    let bits_allocated = spec.bits_allocated;
    let bits_stored = spec.bits_stored.unwrap_or(bits_allocated);
    let high_bit = spec.high_bit.unwrap_or(bits_stored.saturating_sub(1));

    let mut out = Vec::new();
    out.extend_from_slice(&text_elem(syntax, TAG_SERIES_UID, "UI", &spec.series_uid));
    out.extend_from_slice(&text_elem(syntax, TAG_MODALITY, "CS", &spec.modality));
    out.extend_from_slice(&text_elem(
        syntax,
        TAG_INSTANCE_NUMBER,
        "IS",
        &spec.instance_number.to_string(),
    ));
    out.extend_from_slice(&text_elem(syntax, TAG_IPP, "DS", &ds_multi(&spec.ipp)));
    out.extend_from_slice(&text_elem(syntax, TAG_IOP, "DS", &ds_multi(&spec.iop)));
    out.extend_from_slice(&text_elem(
        syntax,
        TAG_PIXEL_SPACING,
        "DS",
        &ds_multi(&spec.spacing),
    ));
    out.extend_from_slice(&us_elem(syntax, TAG_ROWS, spec.rows));
    out.extend_from_slice(&us_elem(syntax, TAG_COLS, spec.cols));
    out.extend_from_slice(&us_elem(syntax, TAG_BITS_ALLOCATED, bits_allocated));
    if spec.bits_stored.is_some() {
        out.extend_from_slice(&us_elem(syntax, TAG_BITS_STORED, bits_stored));
    }
    if spec.high_bit.is_some() {
        out.extend_from_slice(&us_elem(syntax, TAG_HIGH_BIT, high_bit));
    }
    out.extend_from_slice(&us_elem(
        syntax,
        TAG_PIXEL_REPRESENTATION,
        spec.pixel_representation,
    ));
    out.extend_from_slice(&us_elem(
        syntax,
        TAG_SAMPLES_PER_PIXEL,
        spec.samples_per_pixel,
    ));
    if let Some(number_of_frames) = spec.number_of_frames {
        out.extend_from_slice(&text_elem(
            syntax,
            TAG_NUMBER_OF_FRAMES,
            "IS",
            &number_of_frames.to_string(),
        ));
    }
    out.extend_from_slice(&text_elem(
        syntax,
        TAG_RESCALE_INTERCEPT,
        "DS",
        &ds(spec.intercept),
    ));
    out.extend_from_slice(&text_elem(syntax, TAG_RESCALE_SLOPE, "DS", &ds(spec.slope)));
    if let Some(hint) = spec.slice_spacing_hint {
        out.extend_from_slice(&text_elem(
            syntax,
            TAG_SPACING_BETWEEN_SLICES,
            "DS",
            &ds(hint),
        ));
    }
    if let Some(thickness) = spec.slice_thickness {
        out.extend_from_slice(&text_elem(
            syntax,
            TAG_SLICE_THICKNESS,
            "DS",
            &ds(thickness),
        ));
    }
    for extra in &spec.extra_elements {
        out.extend_from_slice(extra);
    }
    out
}

pub fn image_dataset_bytes(spec: &ImageSpec) -> Vec<u8> {
    let syntax = if spec.syntax == TestSyntax::Implicit {
        TestSyntax::Implicit
    } else {
        TestSyntax::Explicit
    };
    let frames = spec.number_of_frames.unwrap_or(1) as usize;
    let mut out = metadata_dataset_bytes(spec);
    if spec.syntax == TestSyntax::Rle {
        out.extend_from_slice(&encapsulated_rle_bytes(spec, frames));
    } else {
        let (vr, data) = uncompressed_pixel_bytes(spec, frames);
        out.extend_from_slice(&elem_for(syntax, TAG_PIXEL_DATA, vr, &data));
    }
    out
}

pub fn image_bytes(spec: &ImageSpec) -> Vec<u8> {
    let mut out = file_meta(spec.syntax.transfer_syntax_uid());
    out.extend_from_slice(&image_dataset_bytes(spec));
    out
}

/// Replace existing top-level elements of a standard synthetic image dataset
/// with raw encoded elements (used to test empty optional values, UN-encoded
/// known tags, etc.).
pub fn image_bytes_with_tag_replacements(
    spec: &ImageSpec,
    replacements: &[(Tag, Vec<u8>)],
) -> Vec<u8> {
    let implicit = spec.syntax == TestSyntax::Implicit;
    let dataset = image_dataset_bytes(spec);
    let mut rebuilt = Vec::new();
    let mut pos = 0usize;
    let mut used = vec![false; replacements.len()];
    while pos < dataset.len() {
        let start = pos;
        let tag: Tag = (
            u16::from_le_bytes([dataset[pos], dataset[pos + 1]]),
            u16::from_le_bytes([dataset[pos + 2], dataset[pos + 3]]),
        );
        pos += 4;
        let value_len: usize = if implicit {
            let len = u32::from_le_bytes([
                dataset[pos],
                dataset[pos + 1],
                dataset[pos + 2],
                dataset[pos + 3],
            ]);
            assert_ne!(
                len, 0xFFFF_FFFF,
                "test replacement helper expects defined lengths"
            );
            pos += 4;
            len as usize
        } else {
            let vr = [dataset[pos], dataset[pos + 1]];
            pos += 2;
            if is_long_vr(&String::from_utf8_lossy(&vr)) {
                pos += 2;
                let len = u32::from_le_bytes([
                    dataset[pos],
                    dataset[pos + 1],
                    dataset[pos + 2],
                    dataset[pos + 3],
                ]);
                pos += 4;
                len as usize
            } else {
                let len = u16::from_le_bytes([dataset[pos], dataset[pos + 1]]);
                pos += 2;
                len as usize
            }
        };
        let end = pos + value_len;
        assert!(end <= dataset.len(), "synthetic element bounds");
        if let Some((index, (_, raw))) = replacements
            .iter()
            .enumerate()
            .find(|(_, (target, _))| *target == tag)
        {
            if !used[index] {
                rebuilt.extend_from_slice(raw);
                used[index] = true;
            }
        } else {
            rebuilt.extend_from_slice(&dataset[start..end]);
        }
        pos = end;
    }
    for (index, (tag, _)) in replacements.iter().enumerate() {
        assert!(
            used[index],
            "replacement tag {tag:?} was not in the dataset"
        );
    }
    let mut out = file_meta(spec.syntax.transfer_syntax_uid());
    out.extend_from_slice(&rebuilt);
    out
}

pub fn slice_spec(uid: &str, rows: u16, cols: u16, samples: Vec<i32>, ipp: [f64; 3]) -> ImageSpec {
    let mut spec = ImageSpec::new(uid, rows, cols, samples);
    spec.spacing = [1.0, 1.0];
    spec.ipp = ipp;
    spec
}

pub fn extra_text(spec: &mut ImageSpec, tag: Tag, vr: &str, text: &str) {
    spec.extra_elements
        .push(explicit_elem(tag, vr, text.as_bytes()));
}

pub fn csa2_header(tags: &[(&str, &str, &[u8])]) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend_from_slice(b"SV10");
    data.extend_from_slice(&[4, 3, 2, 1]);
    data.extend_from_slice(&(tags.len() as u32).to_le_bytes());
    data.extend_from_slice(&0x77u32.to_le_bytes());
    for (name_text, vr_text, payload) in tags {
        let mut name = [0u8; 64];
        let name_len = name_text.len().min(64);
        name[..name_len].copy_from_slice(&name_text.as_bytes()[..name_len]);
        data.extend_from_slice(&name);
        data.extend_from_slice(&1i32.to_le_bytes());
        let mut vr = [0u8; 4];
        let vr_len = vr_text.len().min(4);
        vr[..vr_len].copy_from_slice(&vr_text.as_bytes()[..vr_len]);
        data.extend_from_slice(&vr);
        data.extend_from_slice(&0i32.to_le_bytes());
        data.extend_from_slice(&1i32.to_le_bytes());
        data.extend_from_slice(&0i32.to_le_bytes());
        let mut item = payload.to_vec();
        while item.len() % 4 != 0 {
            item.push(0);
        }
        data.extend_from_slice(&(item.len() as u32).to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&item);
    }
    data
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(label: &str) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "trasluz-tests-{}-{}-{}",
            std::process::id(),
            id,
            label
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.path.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent for test file");
        }
        fs::write(&path, bytes).expect("write test file");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
