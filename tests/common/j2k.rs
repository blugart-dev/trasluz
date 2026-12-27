#![allow(dead_code)]

//! Independent synthetic ITU-T T.800 JPEG 2000 encoder helpers for tests.

use super::jpeg::jpeg_dicom_file;
use super::{ImageSpec, encapsulated_pixel_data, file_meta, metadata_dataset_bytes};

#[derive(Default)]
pub struct J2kBytes {
    pub data: Vec<u8>,
}

impl J2kBytes {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn byte(&mut self, value: u8) {
        self.data.push(value);
    }

    pub fn bytes(&mut self, values: &[u8]) {
        self.data.extend_from_slice(values);
    }

    pub fn u16_be(&mut self, value: u16) {
        self.bytes(&value.to_be_bytes());
    }

    pub fn u32_be(&mut self, value: u32) {
        self.bytes(&value.to_be_bytes());
    }

    pub fn marker(&mut self, marker: u8) {
        self.bytes(&[0xFF, marker]);
    }

    /// Emit a marker segment with a two-byte length that includes the length.
    pub fn segment(&mut self, marker: u8, payload: &[u8]) {
        self.marker(marker);
        self.u16_be((payload.len() + 2) as u16);
        self.bytes(payload);
    }
}

pub fn jp2_box(box_type: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&((payload.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(box_type);
    out.extend_from_slice(payload);
    out
}

/// Wrap a raw codestream in a minimal JP2 file (signature, ftyp, jp2h, jp2c).
pub fn jp2_wrap(
    codestream: &[u8],
    width: u32,
    height: u32,
    components: u16,
    bits_per_component_minus_one: u8,
    signed: bool,
    color_space: u32,
) -> Vec<u8> {
    let mut out = jp2_box(b"jP  ", &[0x0D, 0x0A, 0x87, 0x0A]);
    let mut ftyp = Vec::new();
    ftyp.extend_from_slice(b"jp2 ");
    ftyp.extend_from_slice(&0u32.to_be_bytes());
    ftyp.extend_from_slice(b"jp2 ");
    out.extend_from_slice(&jp2_box(b"ftyp", &ftyp));
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&components.to_be_bytes());
    ihdr.push((if signed { 0x80 } else { 0 }) | (bits_per_component_minus_one & 0x7F));
    ihdr.push(7); // compression type = JPEG 2000
    ihdr.push(0); // unknown color space
    ihdr.push(0); // IPR absent
    let mut colr = vec![1, 0, 0];
    colr.extend_from_slice(&color_space.to_be_bytes());
    let mut jp2h = Vec::new();
    jp2h.extend_from_slice(&jp2_box(b"ihdr", &ihdr));
    jp2h.extend_from_slice(&jp2_box(b"colr", &colr));
    out.extend_from_slice(&jp2_box(b"jp2h", &jp2h));
    out.extend_from_slice(&jp2_box(b"jp2c", codestream));
    out
}

/// Minimal lossless codestream with no DWT levels and one empty (zero
/// coefficient) code-block. After level shift an 8-bit unsigned constant 128
/// image decodes to all 128.
pub fn zero_coefficient_codestream(width: u16, height: u16, bits: u8) -> Vec<u8> {
    let coding = Coding {
        block: 2,
        ..Coding::default()
    };
    // One packet, with an empty header.
    one_tile_codestream(width, height, bits, &coding, &[0x00])
}

/// How a codestream of one tile and no DWT levels is divided.
pub struct Coding {
    pub progression: u8,
    pub layers: u16,
    /// Exponent of the side of a code-block, less two.
    pub block: u8,
    /// Exponents of the size of a precinct, if it is not the largest.
    pub precinct: Option<u8>,
}

impl Default for Coding {
    fn default() -> Self {
        Self {
            progression: 0,
            layers: 1,
            block: 0,
            precinct: None,
        }
    }
}

/// Lossless codestream of one component and one tile with these packets.
pub fn one_tile_codestream(
    width: u16,
    height: u16,
    bits: u8,
    coding: &Coding,
    packets: &[u8],
) -> Vec<u8> {
    assert!(width > 0 && height > 0);
    let mut out = J2kBytes::new();
    out.marker(0x4F); // SOC
    let mut siz = Vec::new();
    siz.extend_from_slice(&0u16.to_be_bytes()); // Rsiz
    siz.extend_from_slice(&u32::from(width).to_be_bytes());
    siz.extend_from_slice(&u32::from(height).to_be_bytes());
    siz.extend_from_slice(&0u32.to_be_bytes());
    siz.extend_from_slice(&0u32.to_be_bytes());
    siz.extend_from_slice(&u32::from(width).to_be_bytes());
    siz.extend_from_slice(&u32::from(height).to_be_bytes());
    siz.extend_from_slice(&0u32.to_be_bytes());
    siz.extend_from_slice(&0u32.to_be_bytes());
    siz.extend_from_slice(&1u16.to_be_bytes());
    siz.push(bits - 1);
    siz.push(1);
    siz.push(1);
    out.segment(0x51, &siz);
    let [high, low] = coding.layers.to_be_bytes();
    let precincts = u8::from(coding.precinct.is_some());
    let mut cod = vec![precincts, coding.progression, high, low, 0];
    cod.extend([0, coding.block, coding.block, 0, 1]);
    cod.extend(coding.precinct);
    out.segment(0x52, &cod);
    out.segment(0x5C, &[0x20, bits << 3]);
    let psot = 12 + 2 + packets.len() as u32;
    let mut sot = Vec::new();
    sot.extend_from_slice(&0u16.to_be_bytes());
    sot.extend_from_slice(&psot.to_be_bytes());
    sot.push(0);
    sot.push(1);
    out.segment(0x90, &sot);
    out.marker(0x93); // SOD
    out.bytes(packets);
    out.marker(0xD9); // EOC
    out.data
}

pub fn j2k_dicom_file(spec: &ImageSpec, transfer_syntax_uid: &str, raw_stream: &[u8]) -> Vec<u8> {
    jpeg_dicom_file(spec, transfer_syntax_uid, &[], &[raw_stream.to_vec()])
}

pub fn j2k_dicom_file_fragments(
    spec: &ImageSpec,
    transfer_syntax_uid: &str,
    bot: &[u32],
    fragments: &[Vec<u8>],
) -> Vec<u8> {
    let mut bytes = file_meta(transfer_syntax_uid);
    bytes.extend_from_slice(&metadata_dataset_bytes(spec));
    bytes.extend_from_slice(&encapsulated_pixel_data(bot, fragments));
    bytes
}
