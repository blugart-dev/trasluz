//! ITU-T T.81 sequential DCT Huffman JPEG decoding for DICOM transfer
//! syntaxes 1.2.840.10008.1.2.4.50 (baseline) and .51 (extended sequential).
//!
//! Supported: single-component grayscale, 8-bit baseline / 8 or 12-bit
//! extended, Huffman coding, restart intervals, arbitrary dimensions cropped
//! from 8x8 MCUs, and encapsulated frames with or without a Basic Offset Table.

use crate::dicom::rle::{EncapsulatedFragment, decode_sample};
use crate::error::Error;

const MARKER_SOI: u8 = 0xD8;
const MARKER_EOI: u8 = 0xD9;
const MARKER_SOS: u8 = 0xDA;
const MARKER_DHT: u8 = 0xC4;
const MARKER_DRI: u8 = 0xDD;
const MARKER_DQT: u8 = 0xDB;
const MARKER_SOF0: u8 = 0xC0;
const MARKER_SOF1: u8 = 0xC1;

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

fn jpeg_error(message: impl Into<String>) -> Error {
    Error::Parse(format!("JPEG DCT: {}", message.into()))
}

fn jpeg_unsupported(message: impl Into<String>) -> Error {
    Error::Unsupported(format!("JPEG DCT: {}", message.into()))
}

/// Image-level DICOM context needed while decoding sequential DCT frames.
#[derive(Debug, Clone, Copy)]
pub(crate) struct JpegDctInfo {
    pub frames: usize,
    pub rows: usize,
    pub cols: usize,
    pub bits_allocated: u16,
    pub bits_stored: u16,
    pub signed: bool,
    /// True for DICOM .51 extended sequential; false for .50 baseline.
    pub extended: bool,
}

fn with_frame_context(frame_index: usize, error: Error) -> Error {
    match error {
        Error::Parse(message) => Error::Parse(format!("JPEG DCT frame {frame_index}: {message}")),
        Error::Unsupported(message) => {
            Error::Unsupported(format!("JPEG DCT frame {frame_index}: {message}"))
        }
        other => other,
    }
}

#[derive(Debug, Clone)]
struct HuffmanTable {
    mincode: [i32; 17],
    maxcode: [i32; 17],
    valptr: [usize; 17],
    symbols: Vec<u8>,
    fast: [(u8, u8); 256],
}

fn build_huffman_table(
    counts: &[u8; 16],
    symbols: &[u8],
    is_dc: bool,
) -> Result<HuffmanTable, Error> {
    let total: usize = counts.iter().map(|&count| usize::from(count)).sum();
    if total == 0 {
        return Err(jpeg_error("bad Huffman table: no symbols declared"));
    }
    if total > 256 {
        return Err(jpeg_error(
            "bad Huffman table: more than 256 symbols declared",
        ));
    }
    if symbols.len() < total {
        return Err(jpeg_error(
            "bad Huffman table: fewer symbols than declared by code counts",
        ));
    }
    let mut mincode = [0i32; 17];
    let mut maxcode = [-1i32; 17];
    let mut valptr = [0usize; 17];
    let mut values = Vec::with_capacity(total);
    let mut fast = [(0u8, 0u8); 256];
    let mut code = 0u32;
    let mut index = 0usize;
    for len in 1..=16usize {
        let count = usize::from(counts[len - 1]);
        if count > 0 {
            let end = code
                .checked_add(count as u32)
                .ok_or_else(|| jpeg_error("bad Huffman table: code space overflow"))?;
            if end > (1u32 << len) {
                return Err(jpeg_error(format!(
                    "bad Huffman table: oversubscribed at code length {len}"
                )));
            }
            mincode[len] = code as i32;
            maxcode[len] = (end - 1) as i32;
            valptr[len] = index;
            let chunk = symbols
                .get(index..index + count)
                .ok_or_else(|| jpeg_error("bad Huffman table: truncated symbol list"))?;
            for (offset, &symbol) in chunk.iter().enumerate() {
                if is_dc {
                    if symbol > 15 {
                        return Err(jpeg_error(format!(
                            "bad Huffman table: DC symbol {symbol} is outside the supported category range 0..=15"
                        )));
                    }
                } else {
                    let size = symbol & 0x0F;
                    let run = symbol >> 4;
                    if size == 0 && run != 0 && run != 15 {
                        return Err(jpeg_error(format!(
                            "bad Huffman table: invalid AC symbol 0x{symbol:02X}"
                        )));
                    }
                }
                values.push(symbol);
                if len <= 8 {
                    let code_value = code + offset as u32;
                    let shift = 8 - len;
                    let start = (code_value as usize) << shift;
                    let end = ((code_value + 1) as usize) << shift;
                    for entry in &mut fast[start..end] {
                        *entry = (symbol, len as u8);
                    }
                }
            }
            code = end;
            index += count;
        }
        code <<= 1;
    }
    Ok(HuffmanTable {
        mincode,
        maxcode,
        valptr,
        symbols: values,
        fast,
    })
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buffer: u64,
    bits: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], pos: usize) -> Self {
        Self {
            data,
            pos,
            buffer: 0,
            bits: 0,
        }
    }

    #[inline]
    fn load_entropy_byte(&mut self) -> Result<u8, Error> {
        let first = *self
            .data
            .get(self.pos)
            .ok_or_else(|| jpeg_error("truncated entropy-coded scan"))?;
        if first == 0xFF {
            let second = *self
                .data
                .get(self.pos + 1)
                .ok_or_else(|| jpeg_error("truncated 0xFF escape in entropy-coded scan"))?;
            if second == 0x00 {
                self.pos += 2;
                Ok(0xFF)
            } else {
                Err(jpeg_error(format!(
                    "unexpected marker FF{second:02X} in entropy-coded scan before all blocks were decoded"
                )))
            }
        } else {
            self.pos += 1;
            Ok(first)
        }
    }

    #[inline]
    fn ensure_bits(&mut self, needed: u32) -> Result<(), Error> {
        while self.bits < needed {
            let byte = self.load_entropy_byte()?;
            self.buffer = (self.buffer << 8) | u64::from(byte);
            self.bits += 8;
        }
        Ok(())
    }

    #[inline]
    fn fill_up_to(&mut self, wanted: u32) {
        while self.bits < wanted {
            let Some(&first) = self.data.get(self.pos) else {
                break;
            };
            let byte = if first == 0xFF {
                let Some(&second) = self.data.get(self.pos + 1) else {
                    break;
                };
                if second != 0x00 {
                    break;
                }
                self.pos += 2;
                0xFF
            } else {
                self.pos += 1;
                first
            };
            self.buffer = (self.buffer << 8) | u64::from(byte);
            self.bits += 8;
        }
    }

    #[inline]
    fn consume_bits(&mut self, count: u32) {
        self.bits -= count;
        if self.bits == 0 {
            self.buffer = 0;
        } else {
            self.buffer &= (1u64 << self.bits) - 1;
        }
    }

    #[inline]
    fn get_bits(&mut self, count: u32) -> Result<u32, Error> {
        if count == 0 {
            return Ok(0);
        }
        self.ensure_bits(count)?;
        let mask = (1u64 << count) - 1;
        self.bits -= count;
        let value = ((self.buffer >> self.bits) & mask) as u32;
        if self.bits == 0 {
            self.buffer = 0;
        } else {
            self.buffer &= (1u64 << self.bits) - 1;
        }
        Ok(value)
    }

    fn read_marker_at_boundary(&mut self) -> Result<u8, Error> {
        self.buffer = 0;
        self.bits = 0;
        let first = *self
            .data
            .get(self.pos)
            .ok_or_else(|| jpeg_error("truncated scan: expected marker, found end of frame"))?;
        if first != 0xFF {
            return Err(jpeg_error(format!(
                "expected marker prefix FF after entropy-coded scan, found {first:02X}"
            )));
        }
        self.pos += 1;
        loop {
            let code = *self
                .data
                .get(self.pos)
                .ok_or_else(|| jpeg_error("truncated marker after entropy-coded scan"))?;
            self.pos += 1;
            match code {
                0xFF => continue,
                0x00 => {
                    return Err(jpeg_error(
                        "invalid FF00 stuffing outside entropy-coded data",
                    ));
                }
                other => return Ok(other),
            }
        }
    }
}

fn read_marker(data: &[u8], pos: &mut usize) -> Result<u8, Error> {
    let first = *data
        .get(*pos)
        .ok_or_else(|| jpeg_error("unexpected end of JPEG stream: expected marker"))?;
    if first != 0xFF {
        return Err(jpeg_error(format!(
            "expected marker prefix FF at offset {}, found {first:02X}",
            *pos
        )));
    }
    *pos += 1;
    loop {
        let code = *data
            .get(*pos)
            .ok_or_else(|| jpeg_error("truncated JPEG marker"))?;
        *pos += 1;
        match code {
            0xFF => continue,
            0x00 => {
                return Err(jpeg_error(
                    "invalid FF00 stuffing outside entropy-coded data",
                ));
            }
            other => return Ok(other),
        }
    }
}

fn read_segment<'a>(data: &'a [u8], pos: &mut usize, marker: u8) -> Result<&'a [u8], Error> {
    let length_bytes = data
        .get(*pos..*pos + 2)
        .ok_or_else(|| jpeg_error(format!("truncated marker FF{marker:02X} segment length")))?;
    let length = usize::from(u16::from_be_bytes([length_bytes[0], length_bytes[1]]));
    if length < 2 {
        return Err(jpeg_error(format!(
            "invalid segment length {length} for JPEG marker FF{marker:02X}"
        )));
    }
    *pos += 2;
    let payload_len = length - 2;
    let end = pos
        .checked_add(payload_len)
        .ok_or_else(|| jpeg_error("JPEG segment length overflow"))?;
    let payload = data
        .get(*pos..end)
        .ok_or_else(|| jpeg_error(format!("truncated content of JPEG marker FF{marker:02X}")))?;
    *pos = end;
    Ok(payload)
}

const CONST_BITS: u32 = 13;
const FIX_0_298631336: i64 = 2446;
const FIX_0_390180644: i64 = 3196;
const FIX_0_541196100: i64 = 4433;
const FIX_0_765366865: i64 = 6270;
const FIX_0_899976223: i64 = 7373;
const FIX_1_175875602: i64 = 9633;
const FIX_1_501321110: i64 = 12299;
const FIX_1_847759065: i64 = 15137;
const FIX_1_961570560: i64 = 16069;
const FIX_2_053119869: i64 = 16819;
const FIX_2_562915447: i64 = 20995;
const FIX_3_072711026: i64 = 25172;

fn descale(value: i64, shift: u32) -> i64 {
    (value + (1i64 << (shift - 1))) >> shift
}

/// The accurate integer Loeffler/Ligtenberg-Moschytz IDCT used by libjpeg's
/// ISLOW implementation. Keeping the same fixed-point constants and
/// rounding gives results within one level of libjpeg on valid coefficients.
fn idct_1d(input: &[i64; 8]) -> [i64; 8] {
    let z2 = input[2];
    let z3 = input[6];
    let z1 = (z2 + z3) * FIX_0_541196100;
    let tmp2 = z1 + z3 * (-FIX_1_847759065);
    let tmp3 = z1 + z2 * FIX_0_765366865;
    let z2 = input[0];
    let z3 = input[4];
    let tmp0 = (z2 + z3) << CONST_BITS;
    let tmp1 = (z2 - z3) << CONST_BITS;
    let tmp10 = tmp0 + tmp3;
    let tmp13 = tmp0 - tmp3;
    let tmp11 = tmp1 + tmp2;
    let tmp12 = tmp1 - tmp2;

    let mut tmp0 = input[7];
    let mut tmp1 = input[5];
    let mut tmp2 = input[3];
    let mut tmp3 = input[1];
    let mut z1 = tmp0 + tmp3;
    let mut z2 = tmp1 + tmp2;
    let mut z3 = tmp0 + tmp2;
    let mut z4 = tmp1 + tmp3;
    let z5 = (z3 + z4) * FIX_1_175875602;
    tmp0 *= FIX_0_298631336;
    tmp1 *= FIX_2_053119869;
    tmp2 *= FIX_3_072711026;
    tmp3 *= FIX_1_501321110;
    z1 *= -FIX_0_899976223;
    z2 *= -FIX_2_562915447;
    z3 *= -FIX_1_961570560;
    z4 *= -FIX_0_390180644;
    z3 += z5;
    z4 += z5;
    tmp0 += z1 + z3;
    tmp1 += z2 + z4;
    tmp2 += z2 + z3;
    tmp3 += z1 + z4;

    [
        tmp10 + tmp3,
        tmp11 + tmp2,
        tmp12 + tmp1,
        tmp13 + tmp0,
        tmp13 - tmp0,
        tmp12 - tmp1,
        tmp11 - tmp2,
        tmp10 - tmp3,
    ]
}

fn idct_islow(coef: &[i64; 64], precision: u8) -> [i32; 64] {
    let pass1_bits = if precision <= 8 { 2u32 } else { 1u32 };
    let mut workspace = [0i64; 64];
    for column in 0..8 {
        let mut input = [0i64; 8];
        for row in 0..8 {
            input[row] = coef[row * 8 + column];
        }
        let output = idct_1d(&input);
        for row in 0..8 {
            workspace[row * 8 + column] = descale(output[row], CONST_BITS - pass1_bits);
        }
    }
    let center = 1i64 << (precision - 1);
    let maxval = (1i64 << precision) - 1;
    let final_shift = CONST_BITS + pass1_bits + 3;
    let mut pixels = [0i32; 64];
    for row in 0..8 {
        let mut input = [0i64; 8];
        for column in 0..8 {
            input[column] = workspace[row * 8 + column];
        }
        let output = idct_1d(&input);
        for column in 0..8 {
            let value = descale(output[column], final_shift) + center;
            pixels[row * 8 + column] = value.clamp(0, maxval) as i32;
        }
    }
    pixels
}

struct FrameHeader {
    precision: u8,
    width: usize,
    height: usize,
    component_id: u8,
    quant_id: u8,
}

struct ScanHeader {
    dc_table: u8,
    ac_table: u8,
}

fn parse_sof(payload: &[u8], marker: u8, info: &JpegDctInfo) -> Result<FrameHeader, Error> {
    if info.extended {
        if marker != MARKER_SOF1 {
            return Err(jpeg_unsupported(format!(
                "extended sequential JPEG transfer syntax requires SOF1 (FFC1), found marker FF{marker:02X}"
            )));
        }
    } else if marker != MARKER_SOF0 {
        return Err(jpeg_unsupported(format!(
            "baseline JPEG transfer syntax requires SOF0 (FFC0), found marker FF{marker:02X}"
        )));
    }
    if payload.len() < 6 {
        return Err(jpeg_error("truncated SOF frame header"));
    }
    let precision = payload[0];
    let valid_precision = if info.extended {
        matches!(precision, 8 | 12)
    } else {
        precision == 8
    };
    if !valid_precision {
        return Err(jpeg_unsupported(format!(
            "JPEG precision {precision} is not supported for {} sequential DCT; only {} are supported",
            if info.extended {
                "extended"
            } else {
                "baseline"
            },
            if info.extended {
                "8 or 12 bits"
            } else {
                "8 bits"
            }
        )));
    }
    if u16::from(precision) > info.bits_allocated {
        return Err(jpeg_error(format!(
            "precision {precision} exceeds DICOM BitsAllocated {}",
            info.bits_allocated
        )));
    }
    let height = usize::from(u16::from_be_bytes([payload[1], payload[2]]));
    let width = usize::from(u16::from_be_bytes([payload[3], payload[4]]));
    if height == 0 || width == 0 {
        return Err(jpeg_error("SOF frame dimensions must be positive"));
    }
    let components = usize::from(payload[5]);
    if components == 0 {
        return Err(jpeg_error("SOF frame declares zero components"));
    }
    let expected = 6usize
        .checked_add(3 * components)
        .ok_or_else(|| jpeg_error("SOF component count overflow"))?;
    if payload.len() != expected {
        return Err(jpeg_error(format!(
            "invalid SOF segment length: expected {expected} payload bytes, found {}",
            payload.len()
        )));
    }
    if components != 1 {
        return Err(jpeg_unsupported(format!(
            "multi-component/color JPEG DCT streams are not supported (components={components}); only single-component grayscale is supported"
        )));
    }
    let component_id = payload[6];
    let sampling = payload[7];
    let horizontal = sampling >> 4;
    let vertical = sampling & 0x0F;
    if horizontal != 1 || vertical != 1 {
        return Err(jpeg_unsupported(format!(
            "JPEG DCT component sampling {horizontal}x{vertical} is not supported; only 1x1 sampling for a single component is supported"
        )));
    }
    let quant_id = payload[8];
    if quant_id > 3 {
        return Err(jpeg_error("invalid quantization table selector"));
    }
    if width != info.cols || height != info.rows {
        return Err(jpeg_error(format!(
            "JPEG DCT frame dimensions {width}x{height} (columns x rows) do not match DICOM Columns x Rows {}x{}",
            info.cols, info.rows
        )));
    }
    Ok(FrameHeader {
        precision,
        width,
        height,
        component_id,
        quant_id,
    })
}

fn parse_sos(payload: &[u8], frame: &FrameHeader) -> Result<ScanHeader, Error> {
    if payload.len() != 6 {
        return Err(jpeg_error(format!(
            "invalid SOS segment length {}: expected 6 payload bytes for one grayscale component",
            payload.len()
        )));
    }
    if payload[0] != 1 {
        return Err(jpeg_unsupported(
            "multi-component/color JPEG DCT scans are not supported; only one scan component is supported",
        ));
    }
    if payload[1] != frame.component_id {
        return Err(jpeg_error(format!(
            "SOS component selector {} does not match SOF component {}",
            payload[1], frame.component_id
        )));
    }
    let dc_table = payload[2] >> 4;
    let ac_table = payload[2] & 0x0F;
    if dc_table > 3 || ac_table > 3 {
        return Err(jpeg_error(format!(
            "invalid Huffman table selector DC={dc_table} AC={ac_table} in SOS"
        )));
    }
    if payload[3] != 0 || payload[4] != 63 {
        return Err(jpeg_error(format!(
            "SOS spectral selection Ss={} Se={} is not a sequential DCT scan (expected 0 and 63)",
            payload[3], payload[4]
        )));
    }
    if payload[5] != 0 {
        return Err(jpeg_error(format!(
            "SOS successive approximation/point transform byte 0x{:02X} must be 0 for sequential DCT",
            payload[5]
        )));
    }
    Ok(ScanHeader { dc_table, ac_table })
}

fn parse_dqt(
    payload: &[u8],
    tables: &mut [[u16; 64]; 4],
    defined: &mut [bool; 4],
) -> Result<(), Error> {
    let mut pos = 0usize;
    if payload.is_empty() {
        return Err(jpeg_error("empty DQT segment"));
    }
    while pos < payload.len() {
        let info = payload[pos];
        pos += 1;
        let precision = info >> 4;
        let id = info & 0x0F;
        if precision > 1 {
            return Err(jpeg_error(format!(
                "invalid DQT precision selector {precision}"
            )));
        }
        if id > 3 {
            return Err(jpeg_error(format!("invalid DQT table id {id}")));
        }
        let value_bytes = if precision == 0 { 1 } else { 2 };
        let needed = 64 * value_bytes;
        let end = pos
            .checked_add(needed)
            .ok_or_else(|| jpeg_error("DQT segment length overflow"))?;
        let values = payload
            .get(pos..end)
            .ok_or_else(|| jpeg_error("truncated DQT quantization values"))?;
        pos = end;
        for (zigzag_index, &natural) in ZIGZAG.iter().enumerate() {
            let value = if precision == 0 {
                u16::from(values[zigzag_index])
            } else {
                let offset = zigzag_index * 2;
                u16::from_be_bytes([values[offset], values[offset + 1]])
            };
            if value == 0 {
                return Err(jpeg_error("DQT quantization table contains zero"));
            }
            tables[usize::from(id)][natural] = value;
        }
        defined[usize::from(id)] = true;
    }
    Ok(())
}

fn parse_dht(
    payload: &[u8],
    dc_tables: &mut [Option<HuffmanTable>; 4],
    ac_tables: &mut [Option<HuffmanTable>; 4],
) -> Result<(), Error> {
    let mut pos = 0usize;
    if payload.is_empty() {
        return Err(jpeg_error("empty DHT segment"));
    }
    while pos < payload.len() {
        let info = payload[pos];
        pos += 1;
        let class = info >> 4;
        let id = info & 0x0F;
        if class > 1 {
            return Err(jpeg_error(format!(
                "bad Huffman table: invalid class {class}"
            )));
        }
        if id > 3 {
            return Err(jpeg_error(format!(
                "bad Huffman table: invalid table id {id}"
            )));
        }
        let counts_slice = payload
            .get(pos..pos + 16)
            .ok_or_else(|| jpeg_error("bad Huffman table: truncated code counts in DHT"))?;
        let mut counts = [0u8; 16];
        counts.copy_from_slice(counts_slice);
        pos += 16;
        let total: usize = counts.iter().map(|&count| usize::from(count)).sum();
        let end = pos
            .checked_add(total)
            .ok_or_else(|| jpeg_error("bad Huffman table: symbol count overflow"))?;
        let symbols = payload
            .get(pos..end)
            .ok_or_else(|| jpeg_error("bad Huffman table: truncated symbols in DHT"))?;
        pos = end;
        let table = build_huffman_table(&counts, symbols, class == 0)?;
        if class == 0 {
            dc_tables[usize::from(id)] = Some(table);
        } else {
            ac_tables[usize::from(id)] = Some(table);
        }
    }
    Ok(())
}

fn read_huffman_symbol(bits: &mut BitReader<'_>, table: &HuffmanTable) -> Result<u8, Error> {
    bits.fill_up_to(8);
    if bits.bits >= 8 {
        let peek = ((bits.buffer >> (bits.bits - 8)) & 0xFF) as usize;
        let (symbol, length) = table.fast[peek];
        if length != 0 {
            bits.consume_bits(u32::from(length));
            return Ok(symbol);
        }
    }
    let mut code = 0i32;
    for len in 1..=16usize {
        code = (code << 1) | (bits.get_bits(1)? as i32);
        let max = table.maxcode[len];
        if max >= 0 && code >= table.mincode[len] && code <= max {
            let offset = (code - table.mincode[len]) as usize;
            let index = table.valptr[len] + offset;
            return table
                .symbols
                .get(index)
                .copied()
                .ok_or_else(|| jpeg_error("bad Huffman table: lookup index out of range"));
        }
    }
    Err(jpeg_error("invalid Huffman code in entropy-coded scan"))
}

fn decode_difference(bits: &mut BitReader<'_>, category: u8) -> Result<i32, Error> {
    match category {
        0 => Ok(0),
        1..=15 => {
            let count = u32::from(category);
            let raw = bits.get_bits(count)? as i32;
            let threshold = 1i32 << (count - 1);
            if raw < threshold {
                Ok(raw - ((1i32 << count) - 1))
            } else {
                Ok(raw)
            }
        }
        other => Err(jpeg_error(format!(
            "invalid DC difference category {other}"
        ))),
    }
}

fn decode_block(
    bits: &mut BitReader<'_>,
    dc_table: &HuffmanTable,
    ac_table: &HuffmanTable,
    previous_dc: &mut i32,
) -> Result<[i32; 64], Error> {
    let mut coefficients = [0i32; 64];
    let dc_category = read_huffman_symbol(bits, dc_table)?;
    let difference = decode_difference(bits, dc_category)?;
    let dc = i64::from(*previous_dc) + i64::from(difference);
    if !(-(1i64 << 24)..=(1i64 << 24)).contains(&dc) {
        return Err(jpeg_error("DC predictor out of supported range"));
    }
    *previous_dc = dc as i32;
    coefficients[0] = dc as i32;

    let mut k = 1usize;
    while k < 64 {
        let symbol = read_huffman_symbol(bits, ac_table)?;
        if symbol == 0x00 {
            break;
        }
        let run = usize::from(symbol >> 4);
        let size = symbol & 0x0F;
        if size == 0 {
            if run != 15 {
                return Err(jpeg_error(format!(
                    "invalid AC Huffman symbol 0x{symbol:02X}"
                )));
            }
            k = k
                .checked_add(16)
                .ok_or_else(|| jpeg_error("AC zero run overflow"))?;
            if k > 64 {
                return Err(jpeg_error("AC zero run exceeds the 8x8 block"));
            }
            continue;
        }
        k = k
            .checked_add(run)
            .ok_or_else(|| jpeg_error("AC coefficient index overflow"))?;
        if k >= 64 {
            return Err(jpeg_error("AC coefficient run exceeds the 8x8 block"));
        }
        let value = decode_difference(bits, size)?;
        coefficients[ZIGZAG[k]] = value;
        k += 1;
    }
    Ok(coefficients)
}

struct ScanContext<'a> {
    frame: &'a FrameHeader,
    quant: &'a [u16; 64],
    dc_table: &'a HuffmanTable,
    ac_table: &'a HuffmanTable,
    restart_interval: u16,
    info: &'a JpegDctInfo,
}

fn decode_scan(
    data: &[u8],
    start: usize,
    context: &ScanContext<'_>,
) -> Result<(Vec<i32>, usize), Error> {
    let frame = context.frame;
    let quant = context.quant;
    let dc_table = context.dc_table;
    let ac_table = context.ac_table;
    let restart_interval = context.restart_interval;
    let info = context.info;
    let width = frame.width;
    let height = frame.height;
    let sample_count = width
        .checked_mul(height)
        .ok_or_else(|| jpeg_error("JPEG frame sample count overflow"))?;
    let blocks_x = width.div_ceil(8);
    let blocks_y = height.div_ceil(8);
    let _total_blocks = blocks_x
        .checked_mul(blocks_y)
        .ok_or_else(|| jpeg_error("JPEG MCU count overflow"))?;
    let mut output = vec![0i32; sample_count];
    let mut bits = BitReader::new(data, start);
    let mut previous_dc = 0i32;
    let interval = usize::from(restart_interval);
    let mut block_index = 0usize;
    let mut restart_index = 0usize;

    for block_y in 0..blocks_y {
        for block_x in 0..blocks_x {
            if interval > 0 && block_index > 0 && block_index.is_multiple_of(interval) {
                let marker = bits.read_marker_at_boundary()?;
                let expected = 0xD0 + (restart_index % 8) as u8;
                if marker != expected {
                    return Err(jpeg_error(format!(
                        "expected restart marker RST{} (FF{expected:02X}) after restart interval, found FF{marker:02X}",
                        restart_index % 8
                    )));
                }
                restart_index += 1;
                previous_dc = 0;
            }
            let coefficients = decode_block(&mut bits, dc_table, ac_table, &mut previous_dc)?;
            let mut dequantized = [0i64; 64];
            for index in 0..64 {
                let value = i64::from(coefficients[index]) * i64::from(quant[index]);
                dequantized[index] = value.clamp(-1_000_000, 1_000_000);
            }
            let pixels = idct_islow(&dequantized, frame.precision);
            for y in 0..8usize {
                let py = block_y * 8 + y;
                if py >= height {
                    break;
                }
                for x in 0..8usize {
                    let px = block_x * 8 + x;
                    if px >= width {
                        break;
                    }
                    let sample =
                        decode_sample(pixels[y * 8 + x] as u32, info.bits_stored, info.signed);
                    output[py * width + px] = sample;
                }
            }
            block_index += 1;
        }
    }
    let marker = bits.read_marker_at_boundary()?;
    if marker != MARKER_EOI {
        return Err(jpeg_error(format!(
            "expected EOI (FFD9) after sequential DCT scan, found marker FF{marker:02X}"
        )));
    }
    Ok((output, bits.pos))
}

fn scan_entropy_markers(data: &[u8], mut pos: usize) -> Result<usize, Error> {
    loop {
        let byte = *data
            .get(pos)
            .ok_or_else(|| jpeg_error("truncated JPEG scan: missing EOI"))?;
        if byte != 0xFF {
            pos += 1;
            continue;
        }
        pos += 1;
        let mut code = *data
            .get(pos)
            .ok_or_else(|| jpeg_error("truncated marker in JPEG scan"))?;
        pos += 1;
        if code == 0x00 {
            continue;
        }
        while code == 0xFF {
            code = *data
                .get(pos)
                .ok_or_else(|| jpeg_error("truncated marker in JPEG scan"))?;
            pos += 1;
        }
        match code {
            0x00 => {
                return Err(jpeg_error(
                    "invalid FF00 stuffing outside entropy-coded data",
                ));
            }
            MARKER_EOI => return Ok(pos),
            0xD0..=0xD7 => continue,
            other => {
                return Err(jpeg_error(format!(
                    "unexpected marker FF{other:02X} in JPEG DCT scan"
                )));
            }
        }
    }
}

fn decode_one_stream(
    data: &[u8],
    start: usize,
    info: &JpegDctInfo,
    decode_samples: bool,
) -> Result<(Vec<i32>, usize), Error> {
    let mut pos = start;
    let first_marker = read_marker(data, &mut pos)?;
    if first_marker != MARKER_SOI {
        return Err(jpeg_error(format!(
            "expected SOI (FFD8) at start of JPEG frame, found marker FF{first_marker:02X}"
        )));
    }
    let mut quant = [[0u16; 64]; 4];
    let mut quant_defined = [false; 4];
    let mut dc_tables: [Option<HuffmanTable>; 4] = [None, None, None, None];
    let mut ac_tables: [Option<HuffmanTable>; 4] = [None, None, None, None];
    let mut frame: Option<FrameHeader> = None;
    let mut restart_interval = 0u16;

    loop {
        let marker = read_marker(data, &mut pos)?;
        match marker {
            MARKER_SOI => {
                return Err(jpeg_error("duplicate SOI marker before scan"));
            }
            MARKER_EOI => {
                return Err(jpeg_error("unexpected EOI before entropy-coded scan"));
            }
            0xD0..=0xD7 => {
                return Err(jpeg_error(
                    "restart marker found outside entropy-coded scan",
                ));
            }
            0x01 => continue,
            0xE0..=0xEF | 0xFE => {
                let _ = read_segment(data, &mut pos, marker)?;
            }
            MARKER_DQT => {
                let payload = read_segment(data, &mut pos, marker)?;
                parse_dqt(payload, &mut quant, &mut quant_defined)?;
            }
            MARKER_DHT => {
                let payload = read_segment(data, &mut pos, marker)?;
                parse_dht(payload, &mut dc_tables, &mut ac_tables)?;
            }
            MARKER_DRI => {
                let payload = read_segment(data, &mut pos, marker)?;
                if payload.len() != 2 {
                    return Err(jpeg_error(format!(
                        "invalid DRI segment length {}: expected 2 payload bytes",
                        payload.len()
                    )));
                }
                restart_interval = u16::from_be_bytes([payload[0], payload[1]]);
            }
            MARKER_SOF0 | MARKER_SOF1 => {
                if frame.is_some() {
                    return Err(jpeg_error("duplicate SOF frame header"));
                }
                let payload = read_segment(data, &mut pos, marker)?;
                frame = Some(parse_sof(payload, marker, info)?);
            }
            0xCC => {
                return Err(jpeg_unsupported(
                    "JPEG arithmetic coding (DAC) is not supported",
                ));
            }
            0xC2 | 0xCA => {
                return Err(jpeg_unsupported(format!(
                    "progressive JPEG marker FF{marker:02X} is not supported; only sequential DCT Huffman (SOF0/SOF1) is supported"
                )));
            }
            0xC3 | 0xC7 | 0xCB | 0xCF => {
                return Err(jpeg_unsupported(format!(
                    "lossless JPEG marker FF{marker:02X} is not supported under a sequential DCT transfer syntax"
                )));
            }
            0xC9 => {
                return Err(jpeg_unsupported(
                    "arithmetic-coded JPEG (SOF9) is not supported",
                ));
            }
            0xC0..=0xCF if marker != MARKER_DHT => {
                return Err(jpeg_unsupported(format!(
                    "JPEG marker FF{marker:02X} is not supported; only sequential DCT Huffman baseline/extended (SOF0/SOF1) is supported"
                )));
            }
            MARKER_SOS => {
                let frame_header = frame
                    .as_ref()
                    .ok_or_else(|| jpeg_error("SOS appears before SOF frame header"))?;
                let payload = read_segment(data, &mut pos, marker)?;
                let scan = parse_sos(payload, frame_header)?;
                let quant_id = usize::from(frame_header.quant_id);
                if !quant_defined[quant_id] {
                    return Err(jpeg_error(format!(
                        "quantization table {quant_id} is not defined before SOS"
                    )));
                }
                let dc_table = dc_tables[usize::from(scan.dc_table)]
                    .as_ref()
                    .ok_or_else(|| {
                        jpeg_error(format!(
                            "DC Huffman table {} is not defined before SOS",
                            scan.dc_table
                        ))
                    })?;
                let ac_table = ac_tables[usize::from(scan.ac_table)]
                    .as_ref()
                    .ok_or_else(|| {
                        jpeg_error(format!(
                            "AC Huffman table {} is not defined before SOS",
                            scan.ac_table
                        ))
                    })?;
                if decode_samples {
                    let context = ScanContext {
                        frame: frame_header,
                        quant: &quant[quant_id],
                        dc_table,
                        ac_table,
                        restart_interval,
                        info,
                    };
                    return decode_scan(data, pos, &context);
                }
                let end = scan_entropy_markers(data, pos)?;
                return Ok((Vec::new(), end));
            }
            other => {
                return Err(jpeg_unsupported(format!(
                    "unsupported JPEG marker FF{other:02X} in sequential DCT stream"
                )));
            }
        }
    }
}

fn concat_fragments(fragments: &[EncapsulatedFragment]) -> Result<Vec<u8>, Error> {
    let total = fragments.iter().try_fold(0usize, |acc, fragment| {
        acc.checked_add(fragment.data.len())
            .ok_or_else(|| jpeg_error("encapsulated JPEG fragment length overflow"))
    })?;
    let mut data = Vec::with_capacity(total);
    for fragment in fragments {
        data.extend_from_slice(&fragment.data);
    }
    Ok(data)
}

fn trailing_padding_ok(rest: &[u8]) -> bool {
    let mut index = 0usize;
    while index < rest.len() {
        match rest[index] {
            0x00 => index += 1,
            0xFF => {
                if rest.get(index + 1) == Some(&MARKER_SOI) {
                    return false;
                }
                index += 1;
            }
            _ => return false,
        }
    }
    true
}

fn bot_frame_starts(
    info: &JpegDctInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
) -> Result<Vec<usize>, Error> {
    if !bot.len().is_multiple_of(4) {
        return Err(jpeg_error(format!(
            "JPEG Basic Offset Table length {} is not a multiple of 4",
            bot.len()
        )));
    }
    if fragments.is_empty() {
        return Err(jpeg_error(
            "encapsulated JPEG Pixel Data contains no fragments",
        ));
    }
    let (chunks, _) = bot.as_chunks::<4>();
    let entries: Vec<u32> = chunks
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect();
    if entries.len() != info.frames {
        return Err(jpeg_error(format!(
            "JPEG Basic Offset Table has {} entries, expected {} for NumberOfFrames",
            entries.len(),
            info.frames
        )));
    }
    if entries[0] != 0 {
        return Err(jpeg_error(format!(
            "first JPEG Basic Offset Table entry must be 0, found {}",
            entries[0]
        )));
    }
    let mut starts = Vec::with_capacity(info.frames);
    for (frame_index, &entry) in entries.iter().enumerate() {
        let wanted = usize::try_from(entry)
            .map_err(|_| jpeg_error("JPEG Basic Offset Table offset overflow"))?;
        let Some(fragment_index) = fragments
            .iter()
            .position(|fragment| fragment.offset == wanted)
        else {
            return Err(jpeg_error(format!(
                "JPEG Basic Offset Table entry {entry} for frame {frame_index} does not point to a fragment item start"
            )));
        };
        if let Some(&previous) = starts.last()
            && fragment_index <= previous
        {
            return Err(jpeg_error(
                "JPEG Basic Offset Table entries must point to strictly increasing fragments",
            ));
        }
        starts.push(fragment_index);
    }
    Ok(starts)
}

fn decode_bot_grouped_stream(
    data: &[u8],
    frame_index: usize,
    info: &JpegDctInfo,
    decode_samples: bool,
) -> Result<Vec<i32>, Error> {
    let (samples, end) = decode_one_stream(data, 0, info, decode_samples)
        .map_err(|err| with_frame_context(frame_index, err))?;
    if !trailing_padding_ok(&data[end..]) {
        return Err(with_frame_context(
            frame_index,
            jpeg_error("trailing data or extra JPEG frame after EOI"),
        ));
    }
    Ok(samples)
}

fn decode_frames_mode(
    info: &JpegDctInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
    decode_samples: bool,
) -> Result<Vec<Vec<i32>>, Error> {
    if bot.is_empty() {
        if fragments.is_empty() {
            return Err(jpeg_error(
                "encapsulated JPEG Pixel Data contains no fragments",
            ));
        }
        let data = concat_fragments(fragments)?;
        let mut pos = 0usize;
        let mut output = Vec::with_capacity(info.frames);
        for frame_index in 0..info.frames {
            while data.get(pos) == Some(&0x00) {
                pos += 1;
            }
            let (samples, end) = decode_one_stream(&data, pos, info, decode_samples)
                .map_err(|err| with_frame_context(frame_index, err))?;
            output.push(samples);
            pos = end;
        }
        if !trailing_padding_ok(&data[pos..]) {
            return Err(jpeg_error(format!(
                "trailing data or more JPEG frames than NumberOfFrames={}",
                info.frames
            )));
        }
        Ok(output)
    } else {
        let starts = bot_frame_starts(info, bot, fragments)?;
        let mut output = Vec::with_capacity(info.frames);
        for frame_index in 0..info.frames {
            let start = starts[frame_index];
            let end = starts
                .get(frame_index + 1)
                .copied()
                .unwrap_or(fragments.len());
            if start >= end {
                return Err(jpeg_error(format!(
                    "JPEG frame {frame_index} has no fragments"
                )));
            }
            let data = concat_fragments(&fragments[start..end])
                .map_err(|err| with_frame_context(frame_index, err))?;
            output.push(decode_bot_grouped_stream(
                &data,
                frame_index,
                info,
                decode_samples,
            )?);
        }
        Ok(output)
    }
}

pub(crate) fn decode_jpeg_dct_frames(
    info: &JpegDctInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
) -> Result<Vec<Vec<i32>>, Error> {
    decode_frames_mode(info, bot, fragments, true)
}

pub(crate) fn validate_jpeg_dct_frames(
    info: &JpegDctInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
) -> Result<(), Error> {
    decode_frames_mode(info, bot, fragments, false).map(|_| ())
}

pub(crate) fn decode_jpeg_dct_frames_selected<F>(
    info: &JpegDctInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
    requested: &[usize],
    mut emit: F,
) -> Result<(), Error>
where
    F: FnMut(usize, Vec<i32>) -> Result<(), Error>,
{
    if let Some(&bad) = requested.iter().find(|&&index| index >= info.frames) {
        return Err(jpeg_error(format!(
            "JPEG frame index {bad} is out of range 0..{}",
            info.frames
        )));
    }
    if bot.is_empty() {
        if fragments.is_empty() {
            return Err(jpeg_error(
                "encapsulated JPEG Pixel Data contains no fragments",
            ));
        }
        let data = concat_fragments(fragments)?;
        let mut pos = 0usize;
        let mut slot = 0usize;
        for frame_index in 0..info.frames {
            while data.get(pos) == Some(&0x00) {
                pos += 1;
            }
            let wanted = requested.get(slot) == Some(&frame_index);
            let (samples, end) = decode_one_stream(&data, pos, info, wanted)
                .map_err(|err| with_frame_context(frame_index, err))?;
            if wanted {
                emit(frame_index, samples)?;
                slot += 1;
            }
            pos = end;
        }
        if !trailing_padding_ok(&data[pos..]) {
            return Err(jpeg_error(format!(
                "trailing data or more JPEG frames than NumberOfFrames={}",
                info.frames
            )));
        }
        return Ok(());
    }
    let starts = bot_frame_starts(info, bot, fragments)?;
    for &frame_index in requested {
        let start = starts[frame_index];
        let end = starts
            .get(frame_index + 1)
            .copied()
            .unwrap_or(fragments.len());
        if start >= end {
            return Err(jpeg_error(format!(
                "JPEG frame {frame_index} has no fragments"
            )));
        }
        let data = concat_fragments(&fragments[start..end])
            .map_err(|err| with_frame_context(frame_index, err))?;
        let samples = decode_bot_grouped_stream(&data, frame_index, info, true)?;
        emit(frame_index, samples)?;
    }
    Ok(())
}
