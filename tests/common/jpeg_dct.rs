#![allow(dead_code)]

//! Independent synthetic sequential DCT JPEG encoder for tests.
//! It uses a floating-point forward DCT and a simple all-length-8 Huffman
//! code, and computes reference pixels with a direct floating-point IDCT.

use super::jpeg::{dht_segment, jpeg_segment};

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

pub struct DctJpegSpec<'a> {
    pub width: usize,
    pub height: usize,
    pub precision: u8,
    /// Restart interval in 8x8 blocks (MCUs for a single 1x1 component).
    pub restart_interval: usize,
    pub samples: &'a [u16],
    /// Natural-order quantization table.
    pub quant: &'a [u16; 64],
}

pub fn flat_quant_table() -> [u16; 64] {
    [1; 64]
}

pub fn varied_quant_table() -> [u16; 64] {
    let mut table = [1u16; 64];
    for (index, value) in table.iter_mut().enumerate() {
        *value = 1 + ((index * 7 + 3) % 23) as u16;
    }
    table
}

pub struct EncodedDct {
    pub stream: Vec<u8>,
    /// Direct f64 IDCT of the quantized coefficients, rounded and clamped.
    pub reference: Vec<u16>,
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

    fn write_bit(&mut self, bit: u8) {
        self.current = (self.current << 1) | (bit & 1);
        self.bits += 1;
        if self.bits == 8 {
            let byte = self.current;
            self.current = 0;
            self.bits = 0;
            self.out.push(byte);
            if byte == 0xFF {
                self.out.push(0x00);
            }
        }
    }

    fn write_bits(&mut self, value: u32, count: u8) {
        for shift in (0..count).rev() {
            self.write_bit(((value >> shift) & 1) as u8);
        }
    }

    fn pad_ones(&mut self) {
        if self.bits > 0 {
            let pad = 8 - self.bits;
            self.current <<= pad;
            self.current |= (1u8 << pad) - 1;
            let byte = self.current;
            self.current = 0;
            self.bits = 0;
            self.out.push(byte);
            if byte == 0xFF {
                self.out.push(0x00);
            }
        }
    }

    fn push_marker(&mut self, code: u8) {
        debug_assert_eq!(self.bits, 0);
        self.out.push(0xFF);
        self.out.push(code);
    }
}

fn all_length_eight_codes(symbols: &[u8]) -> Vec<(u32, u8)> {
    assert!(symbols.len() <= 256);
    let mut by_symbol = vec![(0u32, 0u8); 256];
    for (index, &symbol) in symbols.iter().enumerate() {
        by_symbol[usize::from(symbol)] = (index as u32, 8);
    }
    by_symbol
}

fn dc_symbols() -> Vec<u8> {
    (0..=15).collect()
}

fn ac_symbols() -> Vec<u8> {
    let mut symbols = vec![0x00u8, 0xF0u8];
    for run in 0..16u8 {
        for size in 1..=15u8 {
            symbols.push((run << 4) | size);
        }
    }
    symbols
}

fn length_eight_table(symbols: &[u8], class: u8) -> Vec<u8> {
    let mut counts = [0u8; 16];
    counts[7] = symbols.len() as u8;
    dht_segment(&counts, symbols, class, 0)
}

fn dqt_segment(quant: &[u16; 64]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(65);
    payload.push(0);
    for &index in &ZIGZAG {
        let value = quant[index];
        assert!((1..=255).contains(&value));
        payload.push(value as u8);
    }
    jpeg_segment(0xDB, &payload)
}

fn dct_basis() -> [[f64; 8]; 8] {
    let mut basis = [[0.0f64; 8]; 8];
    for (k, row) in basis.iter_mut().enumerate() {
        let scale = if k == 0 { 1.0 / 2.0_f64.sqrt() } else { 1.0 };
        for (n, value) in row.iter_mut().enumerate() {
            *value = scale * (((2 * n + 1) as f64 * k as f64 * std::f64::consts::PI) / 16.0).cos();
        }
    }
    basis
}

fn forward_dct(block: &[f64; 64], basis: &[[f64; 8]; 8]) -> [f64; 64] {
    let mut tmp = [0.0f64; 64];
    for v in 0..8 {
        for x in 0..8 {
            let mut sum = 0.0;
            for y in 0..8 {
                sum += block[y * 8 + x] * basis[v][y];
            }
            tmp[v * 8 + x] = sum;
        }
    }
    let mut out = [0.0f64; 64];
    for v in 0..8 {
        for u in 0..8 {
            let mut sum = 0.0;
            for x in 0..8 {
                sum += tmp[v * 8 + x] * basis[u][x];
            }
            out[v * 8 + u] = 0.25 * sum;
        }
    }
    out
}

fn inverse_dct(block: &[i32; 64], basis: &[[f64; 8]; 8]) -> [f64; 64] {
    let mut tmp = [0.0f64; 64];
    for v in 0..8 {
        for x in 0..8 {
            let mut sum = 0.0;
            for u in 0..8 {
                sum += f64::from(block[v * 8 + u]) * basis[u][x];
            }
            tmp[v * 8 + x] = sum;
        }
    }
    let mut out = [0.0f64; 64];
    for y in 0..8 {
        for x in 0..8 {
            let mut sum = 0.0;
            for v in 0..8 {
                sum += tmp[v * 8 + x] * basis[v][y];
            }
            out[y * 8 + x] = 0.25 * sum;
        }
    }
    out
}

fn category_and_bits(value: i32) -> (u8, u32) {
    if value == 0 {
        return (0, 0);
    }
    let magnitude = value.unsigned_abs();
    let category = (32 - magnitude.leading_zeros()) as u8;
    let extra = if value > 0 {
        value as u32
    } else {
        (value + ((1i32 << category) - 1)) as u32
    };
    (category, extra)
}

fn encode_block(
    writer: &mut BitWriter,
    coefficients: &[i32; 64],
    dc_codes: &[(u32, u8)],
    ac_codes: &[(u32, u8)],
    previous_dc: &mut i32,
) {
    let diff = coefficients[0] - *previous_dc;
    *previous_dc = coefficients[0];
    let (category, extra) = category_and_bits(diff);
    let (code, length) = dc_codes[usize::from(category)];
    writer.write_bits(code, length);
    if category > 0 {
        writer.write_bits(extra, category);
    }
    let mut zero_run = 0u8;
    for &natural in &ZIGZAG[1..] {
        let value = coefficients[natural];
        if value == 0 {
            zero_run += 1;
            continue;
        }
        while zero_run >= 16 {
            let (code, length) = ac_codes[0xF0];
            writer.write_bits(code, length);
            zero_run -= 16;
        }
        let (size, extra) = category_and_bits(value);
        let symbol = (zero_run << 4) | size;
        let (code, length) = ac_codes[usize::from(symbol)];
        writer.write_bits(code, length);
        writer.write_bits(extra, size);
        zero_run = 0;
    }
    if zero_run > 0 {
        let (code, length) = ac_codes[0x00];
        writer.write_bits(code, length);
    }
}

pub fn encode_dct_jpeg(spec: &DctJpegSpec<'_>) -> EncodedDct {
    assert!(spec.width > 0 && spec.height > 0);
    assert_eq!(spec.samples.len(), spec.width * spec.height);
    assert!(matches!(spec.precision, 8 | 12));
    let maxval = (1u32 << spec.precision) - 1;
    let center = 1i32 << (spec.precision - 1);
    let blocks_x = spec.width.div_ceil(8);
    let blocks_y = spec.height.div_ceil(8);
    let total_blocks = blocks_x * blocks_y;
    let basis = dct_basis();

    let mut all_blocks: Vec<[i32; 64]> = Vec::with_capacity(total_blocks);
    let mut reference = vec![0u16; spec.width * spec.height];
    for block_y in 0..blocks_y {
        for block_x in 0..blocks_x {
            let mut spatial = [0.0f64; 64];
            for y in 0..8 {
                for x in 0..8 {
                    let px = block_x * 8 + x;
                    let py = block_y * 8 + y;
                    let value = if px < spec.width && py < spec.height {
                        f64::from(spec.samples[py * spec.width + px]) - f64::from(center)
                    } else {
                        0.0
                    };
                    spatial[y * 8 + x] = value;
                }
            }
            let transformed = forward_dct(&spatial, &basis);
            let mut quantized = [0i32; 64];
            for (index, &value) in transformed.iter().enumerate() {
                let quant = f64::from(spec.quant[index]);
                quantized[index] = (value / quant).round() as i32;
            }
            let mut dequantized = [0i32; 64];
            for index in 0..64 {
                dequantized[index] = quantized[index] * i32::from(spec.quant[index]);
            }
            let pixels = inverse_dct(&dequantized, &basis);
            for y in 0..8 {
                for x in 0..8 {
                    let px = block_x * 8 + x;
                    let py = block_y * 8 + y;
                    if px < spec.width && py < spec.height {
                        let value = (pixels[y * 8 + x] + f64::from(center))
                            .round()
                            .clamp(0.0, f64::from(maxval));
                        reference[py * spec.width + px] = value as u16;
                    }
                }
            }
            for &coefficient in &quantized {
                assert!(coefficient.abs() < (1 << 20), "test coefficient overflow");
            }
            all_blocks.push(quantized);
        }
    }

    let dc_syms = dc_symbols();
    let ac_syms = ac_symbols();
    let dc_codes = all_length_eight_codes(&dc_syms);
    let ac_codes = all_length_eight_codes(&ac_syms);

    let sof_marker = if spec.precision == 8 { 0xC0 } else { 0xC1 };
    let mut sof = Vec::with_capacity(9);
    sof.push(spec.precision);
    sof.extend_from_slice(&(spec.height as u16).to_be_bytes());
    sof.extend_from_slice(&(spec.width as u16).to_be_bytes());
    sof.push(1);
    sof.extend_from_slice(&[1, 0x11, 0]);

    let mut out = vec![0xFF, 0xD8];
    out.extend_from_slice(&jpeg_segment(sof_marker, &sof));
    out.extend_from_slice(&dqt_segment(spec.quant));
    out.extend_from_slice(&length_eight_table(&dc_syms, 0));
    out.extend_from_slice(&length_eight_table(&ac_syms, 1));
    if spec.restart_interval > 0 {
        assert!(spec.restart_interval <= u16::MAX as usize);
        out.extend_from_slice(&jpeg_segment(
            0xDD,
            &(spec.restart_interval as u16).to_be_bytes(),
        ));
    }
    let sos = [1u8, 1, 0, 0, 63, 0];
    out.extend_from_slice(&jpeg_segment(0xDA, &sos));

    let mut writer = BitWriter::new(out);
    let mut previous_dc = 0i32;
    let mut restart_index = 0usize;
    for (block_index, block) in all_blocks.iter().enumerate() {
        if spec.restart_interval > 0
            && block_index > 0
            && block_index.is_multiple_of(spec.restart_interval)
        {
            writer.pad_ones();
            writer.push_marker(0xD0 + (restart_index % 8) as u8);
            restart_index += 1;
            previous_dc = 0;
        }
        encode_block(&mut writer, block, &dc_codes, &ac_codes, &mut previous_dc);
    }
    writer.pad_ones();
    writer.push_marker(0xD9);
    EncodedDct {
        stream: writer.out,
        reference,
    }
}
