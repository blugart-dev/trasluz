#![allow(dead_code)]

//! Independent synthetic ITU-T T.81 lossless Huffman JPEG encoder for tests.
//! It intentionally uses a simple valid Huffman table (categories 0..=16)
//! and does not share code with the production decoder.

use super::{ImageSpec, encapsulated_pixel_data, file_meta, metadata_dataset_bytes};

pub struct LosslessJpegSpec<'a> {
    pub width: usize,
    pub height: usize,
    pub precision: u8,
    pub predictor: u8,
    pub point_transform: u8,
    /// Restart interval in samples (MCUs). Must be 0 or a multiple of width.
    pub restart_interval: usize,
    pub samples: &'a [u16],
}

/// Build a JPEG marker segment (marker code without the leading 0xFF).
pub fn jpeg_segment(marker: u8, payload: &[u8]) -> Vec<u8> {
    let length = payload.len() + 2;
    assert!(length <= u16::MAX as usize, "segment too large");
    let mut out = Vec::with_capacity(length + 2);
    out.push(0xFF);
    out.push(marker);
    out.extend_from_slice(&(length as u16).to_be_bytes());
    out.extend_from_slice(payload);
    out
}

pub fn sof3_payload(
    width: usize,
    height: usize,
    precision: u8,
    components: &[(u8, u8)],
) -> Vec<u8> {
    assert!(width <= u16::MAX as usize && height <= u16::MAX as usize);
    let mut payload = Vec::with_capacity(6 + 3 * components.len());
    payload.push(precision);
    payload.extend_from_slice(&(height as u16).to_be_bytes());
    payload.extend_from_slice(&(width as u16).to_be_bytes());
    payload.push(components.len() as u8);
    for &(id, sampling) in components {
        payload.push(id);
        payload.push(sampling);
        payload.push(0);
    }
    payload
}

pub fn sos_payload(component_id: u8, table_id: u8, predictor: u8, point_transform: u8) -> Vec<u8> {
    vec![
        1,
        component_id,
        table_id << 4,
        predictor,
        0,
        point_transform,
    ]
}

pub fn dht_segment(counts: &[u8; 16], symbols: &[u8], class: u8, id: u8) -> Vec<u8> {
    let mut payload = Vec::with_capacity(17 + symbols.len());
    payload.push((class << 4) | (id & 0x0F));
    payload.extend_from_slice(counts);
    payload.extend_from_slice(symbols);
    jpeg_segment(0xC4, &payload)
}

pub fn jpeg_dicom_file(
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

fn standard_table() -> ([u8; 16], Vec<u8>) {
    // 16 symbols (0..=15) at 5 bits, symbol 16 at 6 bits. Valid canonical
    // prefix code, leaves unused code space, no all-ones code word.
    let mut counts = [0u8; 16];
    counts[4] = 16;
    counts[5] = 1;
    (counts, (0u8..=16).collect())
}

fn canonical_codes(counts: &[u8; 16], symbols: &[u8]) -> Vec<(u32, u8)> {
    let mut by_symbol = vec![(0u32, 0u8); 256];
    let mut code = 0u32;
    let mut index = 0usize;
    for len in 1..=16u8 {
        for _ in 0..counts[usize::from(len) - 1] {
            let symbol = usize::from(symbols[index]);
            by_symbol[symbol] = (code, len);
            code += 1;
            index += 1;
        }
        code <<= 1;
    }
    by_symbol
}

struct BitWriter {
    out: Vec<u8>,
    current: u8,
    bits: u8,
}

impl BitWriter {
    fn new(out: Vec<u8>) -> Self {
        Self {
            out,
            current: 0,
            bits: 0,
        }
    }

    fn shift_bit(&mut self, bit: u8) {
        self.current = (self.current << 1) | (bit & 1);
        self.bits += 1;
        if self.bits == 8 {
            let byte = self.current;
            self.current = 0;
            self.bits = 0;
            self.emit_entropy_byte(byte);
        }
    }

    fn write_bits(&mut self, value: u32, count: u8) {
        for shift in (0..count).rev() {
            self.shift_bit(((value >> shift) & 1) as u8);
        }
    }

    fn emit_entropy_byte(&mut self, byte: u8) {
        self.out.push(byte);
        if byte == 0xFF {
            self.out.push(0x00);
        }
    }

    fn pad_ones(&mut self) {
        if self.bits > 0 {
            let pad = 8 - self.bits;
            let byte = (self.current << pad) | ((1u8 << pad) - 1);
            self.current = 0;
            self.bits = 0;
            self.emit_entropy_byte(byte);
        }
    }

    fn push_marker(&mut self, code: u8) {
        debug_assert_eq!(self.bits, 0, "marker must start at a byte boundary");
        self.out.push(0xFF);
        self.out.push(code);
    }
}

fn predictor_value(selection: u8, ra: i32, rb: i32, rc: i32) -> i32 {
    match selection {
        1 => ra,
        2 => rb,
        3 => rc,
        4 => ra + rb - rc,
        5 => ra + ((rb - rc) >> 1),
        6 => rb + ((ra - rc) >> 1),
        7 => (ra + rb) >> 1,
        other => panic!("unsupported predictor {other}"),
    }
}

fn category_and_bits(diff_mod_65536: u32) -> (u8, u32) {
    if diff_mod_65536 == 0 {
        return (0, 0);
    }
    if diff_mod_65536 == 32_768 {
        // Category 16: no extra bits are appended.
        return (16, 0);
    }
    let diff = if diff_mod_65536 < 32_768 {
        diff_mod_65536 as i32
    } else {
        diff_mod_65536 as i32 - 65_536
    };
    let magnitude = diff.unsigned_abs();
    let category = (32 - magnitude.leading_zeros()) as u8;
    debug_assert!((1..=15).contains(&category));
    let extra = if diff > 0 {
        diff as u32
    } else {
        (diff + ((1i32 << category) - 1)) as u32
    };
    (category, extra)
}

pub fn encode_lossless_jpeg(spec: &LosslessJpegSpec<'_>) -> Vec<u8> {
    assert!(spec.width > 0 && spec.height > 0);
    assert!(spec.samples.len() == spec.width * spec.height);
    assert!((2..=16).contains(&spec.precision));
    assert!((1..=7).contains(&spec.predictor));
    assert!(spec.point_transform < spec.precision);
    assert!(
        spec.restart_interval == 0 || spec.restart_interval.is_multiple_of(spec.width),
        "restart interval must be a multiple of width"
    );
    let max_sample = (1u32 << spec.precision) - 1;
    let transform_mask = if spec.point_transform == 0 {
        0
    } else {
        (1u32 << spec.point_transform) - 1
    };
    let mut transformed = Vec::with_capacity(spec.samples.len());
    for &sample in spec.samples {
        assert!(u32::from(sample) <= max_sample, "sample exceeds precision");
        assert!(
            u32::from(sample) & transform_mask == 0,
            "sample must be a multiple of 2^point_transform"
        );
        transformed.push(sample >> spec.point_transform);
    }

    let (counts, symbols) = standard_table();
    let codes = canonical_codes(&counts, &symbols);

    let mut out = Vec::new();
    out.push(0xFF);
    out.push(0xD8); // SOI
    out.extend_from_slice(&jpeg_segment(
        0xC3,
        &sof3_payload(spec.width, spec.height, spec.precision, &[(1, 0x11)]),
    ));
    out.extend_from_slice(&dht_segment(&counts, &symbols, 0, 0));
    if spec.restart_interval > 0 {
        out.extend_from_slice(&jpeg_segment(
            0xDD,
            &(spec.restart_interval as u16).to_be_bytes(),
        ));
    }
    out.extend_from_slice(&jpeg_segment(
        0xDA,
        &sos_payload(1, 0, spec.predictor, spec.point_transform),
    ));

    let mut writer = BitWriter::new(out);
    let mut previous_row = vec![0u16; spec.width];
    let mut current_row = vec![0u16; spec.width];
    let initial_predictor =
        1i32 << (usize::from(spec.precision) - usize::from(spec.point_transform) - 1);
    let rows_per_interval = if spec.restart_interval > 0 {
        spec.restart_interval / spec.width
    } else {
        spec.height
    };
    let mut restart_index = 0usize;

    for y in 0..spec.height {
        if spec.restart_interval > 0 && y > 0 && y % rows_per_interval == 0 {
            writer.pad_ones();
            writer.push_marker(0xD0 + (restart_index % 8) as u8);
            restart_index += 1;
        }
        let row_in_interval = if spec.restart_interval > 0 {
            y % rows_per_interval
        } else {
            y
        };
        for x in 0..spec.width {
            let predictor = if row_in_interval == 0 {
                if x == 0 {
                    initial_predictor
                } else {
                    i32::from(current_row[x - 1])
                }
            } else if x == 0 {
                i32::from(previous_row[0])
            } else {
                predictor_value(
                    spec.predictor,
                    i32::from(current_row[x - 1]),
                    i32::from(previous_row[x]),
                    i32::from(previous_row[x - 1]),
                )
            };
            let sample = i32::from(transformed[y * spec.width + x]);
            let difference = ((sample - predictor) & 0xFFFF) as u32;
            let (category, extra) = category_and_bits(difference);
            let (code, code_len) = codes[usize::from(category)];
            writer.write_bits(code, code_len);
            if (1..=15).contains(&category) {
                writer.write_bits(extra, category);
            }
            current_row[x] = sample as u16;
        }
        std::mem::swap(&mut previous_row, &mut current_row);
    }
    writer.pad_ones();
    writer.push_marker(0xD9); // EOI
    writer.out
}
