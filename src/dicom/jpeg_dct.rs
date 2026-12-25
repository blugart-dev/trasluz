//! ITU-T T.81 sequential DCT Huffman JPEG decoding for DICOM transfer
//! syntaxes 1.2.840.10008.1.2.4.50 (baseline) and .51 (extended sequential).
//!
//! Supported: grayscale, 8-bit baseline / 8 or 12-bit extended, and 8-bit
//! colour with any whole subsampling, in one or several scans; Huffman coding,
//! restart intervals, arbitrary dimensions cropped from 8x8 MCUs, and
//! encapsulated frames with or without a Basic Offset Table.
//!
//! Colour comes out as RGB. Subsampled channels are enlarged and converted as
//! libjpeg does by default, so that both give the same pixels.

use crate::dicom::jpeg_frames::{JpegInfo, JpegProcess};
use crate::dicom::rle::decode_sample;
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

    /// Leaves the bits that fill the last byte of a scan and returns where the
    /// next marker is.
    fn finish(self) -> usize {
        self.pos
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

struct Component {
    id: u8,
    /// Blocks per MCU, across and down.
    sampling: (usize, usize),
    quant_id: usize,
}

struct FrameHeader {
    precision: u8,
    width: usize,
    height: usize,
    components: Vec<Component>,
    /// The largest sampling of all components.
    max_sampling: (usize, usize),
}

impl FrameHeader {
    /// Samples of a component, across and down.
    fn size(&self, component: &Component) -> (usize, usize) {
        let (h_max, v_max) = self.max_sampling;
        let (h, v) = component.sampling;
        (
            (self.width * h).div_ceil(h_max),
            (self.height * v).div_ceil(v_max),
        )
    }

    /// MCUs of the frame, across and down, if all components are together.
    fn mcus(&self) -> (usize, usize) {
        let (h_max, v_max) = self.max_sampling;
        (
            self.width.div_ceil(8 * h_max),
            self.height.div_ceil(8 * v_max),
        )
    }
}

struct ScanComponent {
    /// Position in the frame header.
    index: usize,
    dc_table: usize,
    ac_table: usize,
}

fn parse_sof(payload: &[u8], marker: u8, info: &JpegInfo) -> Result<FrameHeader, Error> {
    if payload.len() < 6 {
        return Err(jpeg_error("truncated SOF frame header"));
    }
    let precision = payload[0];
    // Either syntax may bring either marker, but only the extended process
    // has 12 bits.
    let deep = info.process == JpegProcess::Extended && marker == MARKER_SOF1;
    if precision != 8 && !(deep && precision == 12) {
        return Err(jpeg_unsupported(format!(
            "precision {precision} is not supported in a frame of marker FF{marker:02X} with this transfer syntax; only {} are",
            if deep { "8 and 12 bits" } else { "8 bits" }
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
    if components != info.samples_per_pixel {
        return Err(jpeg_unsupported(format!(
            "a JPEG DCT stream with {components} color component(s) in an image with SamplesPerPixel={} is not supported",
            info.samples_per_pixel
        )));
    }
    if components == 3 && precision != 8 {
        return Err(jpeg_unsupported(format!(
            "color JPEG DCT with {precision} bits is not supported; only 8 bits are"
        )));
    }
    let (entries, _) = payload[6..].as_chunks::<3>();
    let mut parsed: Vec<Component> = Vec::with_capacity(components);
    for &[id, sampling, quant_id] in entries {
        let sampling = (usize::from(sampling >> 4), usize::from(sampling & 0x0F));
        if !(1..=4).contains(&sampling.0) || !(1..=4).contains(&sampling.1) {
            return Err(jpeg_error(format!(
                "invalid component sampling {}x{}",
                sampling.0, sampling.1
            )));
        }
        if quant_id > 3 {
            return Err(jpeg_error("invalid quantization table selector"));
        }
        if parsed.iter().any(|other| other.id == id) {
            return Err(jpeg_error(format!("component {id} is declared twice")));
        }
        parsed.push(Component {
            id,
            // With nothing to be compared with, it means nothing.
            sampling: if components == 1 { (1, 1) } else { sampling },
            quant_id: usize::from(quant_id),
        });
    }
    let max_sampling = parsed.iter().fold((1, 1), |max, component| {
        (
            max.0.max(component.sampling.0),
            max.1.max(component.sampling.1),
        )
    });
    if parsed.iter().any(|component| {
        !max_sampling.0.is_multiple_of(component.sampling.0)
            || !max_sampling.1.is_multiple_of(component.sampling.1)
    }) {
        return Err(jpeg_unsupported(
            "color components whose sampling is not a whole part of the largest one are not supported",
        ));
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
        components: parsed,
        max_sampling,
    })
}

fn parse_sos(payload: &[u8], frame: &FrameHeader) -> Result<Vec<ScanComponent>, Error> {
    let count = usize::from(
        *payload
            .first()
            .ok_or_else(|| jpeg_error("empty SOS segment"))?,
    );
    if count == 0 || count > frame.components.len() {
        return Err(jpeg_error(format!(
            "SOS declares {count} component(s) of {}",
            frame.components.len()
        )));
    }
    if payload.len() != 4 + 2 * count {
        return Err(jpeg_error(format!(
            "invalid SOS segment length {}: expected {} payload bytes for {count} component(s)",
            payload.len(),
            4 + 2 * count
        )));
    }
    let (selectors, rest) = payload[1..].split_at(2 * count);
    let mut scan: Vec<ScanComponent> = Vec::with_capacity(count);
    for &[id, tables] in selectors.as_chunks::<2>().0 {
        let index = frame
            .components
            .iter()
            .position(|component| component.id == id)
            .ok_or_else(|| {
                jpeg_error(format!(
                    "SOS component selector {id} is not in the SOF header"
                ))
            })?;
        if scan.iter().any(|other| other.index == index) {
            return Err(jpeg_error(format!("SOS selects component {id} twice")));
        }
        let (dc_table, ac_table) = (usize::from(tables >> 4), usize::from(tables & 0x0F));
        if dc_table > 3 || ac_table > 3 {
            return Err(jpeg_error(format!(
                "invalid Huffman table selector DC={dc_table} AC={ac_table} in SOS"
            )));
        }
        scan.push(ScanComponent {
            index,
            dc_table,
            ac_table,
        });
    }
    if rest[0] != 0 || rest[1] != 63 {
        return Err(jpeg_error(format!(
            "SOS spectral selection Ss={} Se={} is not a sequential DCT scan (expected 0 and 63)",
            rest[0], rest[1]
        )));
    }
    if rest[2] != 0 {
        return Err(jpeg_error(format!(
            "SOS successive approximation/point transform byte 0x{:02X} must be 0 for sequential DCT",
            rest[2]
        )));
    }
    let blocks: usize = scan
        .iter()
        .map(|component| {
            let (h, v) = frame.components[component.index].sampling;
            h * v
        })
        .sum();
    if count > 1 && blocks > 10 {
        return Err(jpeg_error(format!(
            "an MCU of {blocks} blocks is larger than the 10 that JPEG allows"
        )));
    }
    Ok(scan)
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

/// The samples of one component as they are decoded, in whole blocks.
#[derive(Default)]
struct Plane {
    /// Samples per row, a multiple of 8.
    stride: usize,
    samples: Vec<u16>,
}

struct Tables {
    quant: [[u16; 64]; 4],
    quant_defined: [bool; 4],
    dc: [Option<HuffmanTable>; 4],
    ac: [Option<HuffmanTable>; 4],
}

/// What a component of a scan is decoded with.
struct Decoder<'a> {
    quant: &'a [u16; 64],
    dc_table: &'a HuffmanTable,
    ac_table: &'a HuffmanTable,
}

impl Tables {
    fn decoder(&self, component: &Component, scan: &ScanComponent) -> Result<Decoder<'_>, Error> {
        if !self.quant_defined[component.quant_id] {
            return Err(jpeg_error(format!(
                "quantization table {} is not defined before SOS",
                component.quant_id
            )));
        }
        let table = |id: usize, kind: &str| {
            jpeg_error(format!(
                "{kind} Huffman table {id} is not defined before SOS"
            ))
        };
        Ok(Decoder {
            quant: &self.quant[component.quant_id],
            dc_table: self.dc[scan.dc_table]
                .as_ref()
                .ok_or_else(|| table(scan.dc_table, "DC"))?,
            ac_table: self.ac[scan.ac_table]
                .as_ref()
                .ok_or_else(|| table(scan.ac_table, "AC"))?,
        })
    }
}

impl Decoder<'_> {
    /// Decodes a block into its place, given in blocks.
    fn block(
        &self,
        bits: &mut BitReader<'_>,
        previous_dc: &mut i32,
        precision: u8,
        plane: &mut Plane,
        (x, y): (usize, usize),
    ) -> Result<(), Error> {
        let coefficients = decode_block(bits, self.dc_table, self.ac_table, previous_dc)?;
        let mut dequantized = [0i64; 64];
        for index in 0..64 {
            let value = i64::from(coefficients[index]) * i64::from(self.quant[index]);
            dequantized[index] = value.clamp(-1_000_000, 1_000_000);
        }
        let pixels = idct_islow(&dequantized, precision);
        let start = y * 8 * plane.stride + x * 8;
        for (row, values) in pixels.as_chunks::<8>().0.iter().enumerate() {
            let at = start + row * plane.stride;
            for (sample, value) in plane.samples[at..at + 8].iter_mut().zip(values) {
                *sample = *value as u16;
            }
        }
        Ok(())
    }
}

/// Decodes a scan into the planes of its components and returns where the
/// marker after it is.
fn decode_scan(
    data: &[u8],
    start: usize,
    frame: &FrameHeader,
    scan: &[ScanComponent],
    tables: &Tables,
    restart_interval: usize,
    planes: &mut [Plane],
) -> Result<usize, Error> {
    let mcus = frame.mcus();
    let mut decoders = Vec::with_capacity(scan.len());
    for part in scan {
        let component = &frame.components[part.index];
        let decoder = tables.decoder(component, part)?;
        let (h, v) = component.sampling;
        let stride = mcus.0 * h * 8;
        planes[part.index] = Plane {
            stride,
            samples: vec![0; stride * mcus.1 * v * 8],
        };
        // Alone in a scan, a component goes block by block up to its own end.
        let blocks = if scan.len() == 1 { (1, 1) } else { (h, v) };
        decoders.push((part.index, decoder, blocks));
    }
    let (across, down) = if let [part] = scan {
        let (width, height) = frame.size(&frame.components[part.index]);
        (width.div_ceil(8), height.div_ceil(8))
    } else {
        mcus
    };
    let mut bits = BitReader::new(data, start);
    let mut previous_dc = [0i32; 3];
    let mut done = 0usize;
    let mut restarts = 0usize;
    for mcu_y in 0..down {
        for mcu_x in 0..across {
            if restart_interval > 0 && done > 0 && done.is_multiple_of(restart_interval) {
                let marker = bits.read_marker_at_boundary()?;
                let expected = 0xD0 + (restarts % 8) as u8;
                if marker != expected {
                    return Err(jpeg_error(format!(
                        "expected restart marker RST{} (FF{expected:02X}) after restart interval, found FF{marker:02X}",
                        restarts % 8
                    )));
                }
                restarts += 1;
                previous_dc = [0; 3];
            }
            for (index, decoder, (h, v)) in &decoders {
                for y in 0..*v {
                    for x in 0..*h {
                        decoder.block(
                            &mut bits,
                            &mut previous_dc[*index],
                            frame.precision,
                            &mut planes[*index],
                            (mcu_x * h + x, mcu_y * v + y),
                        )?;
                    }
                }
            }
            done += 1;
        }
    }
    Ok(bits.finish())
}

/// A row of a component at twice its width: each new sample is three parts of
/// the nearest one and one part of the next nearest. The values of `row` are
/// `scale / 4` times the samples, and `round` is what is added before dividing
/// in the left and in the right half of each.
fn double_row(row: &[u32], scale: u32, round: [u32; 2], out: &mut Vec<u8>) {
    let last = row.len() - 1;
    for (x, &here) in row.iter().enumerate() {
        let before = if x == 0 { here } else { row[x - 1] };
        let after = if x == last { here } else { row[x + 1] };
        out.push(((here * 3 + before + round[0]) / scale) as u8);
        out.push(((here * 3 + after + round[1]) / scale) as u8);
    }
}

/// A component in the size of the image.
fn enlarge(plane: &Plane, frame: &FrameHeader, component: &Component) -> Vec<u8> {
    let (width, height) = frame.size(component);
    let across = frame.max_sampling.0 / component.sampling.0;
    let down = frame.max_sampling.1 / component.sampling.1;
    let row = |y: usize| &plane.samples[y * plane.stride..][..width];
    // The row that has a part in row `y` of the image besides the nearest.
    let nearest = |y: usize| {
        let here = y / 2;
        let other = if y.is_multiple_of(2) {
            here.saturating_sub(1)
        } else {
            (here + 1).min(height - 1)
        };
        (here, other)
    };
    let mut out = Vec::with_capacity(frame.width * frame.height);
    let mut line: Vec<u8> = Vec::new();
    let mut sums: Vec<u32> = Vec::new();
    for y in 0..frame.height {
        line.clear();
        sums.clear();
        match (across, down) {
            (1, 1) => line.extend(row(y).iter().map(|&value| value as u8)),
            // libjpeg does not smooth components this narrow.
            (2, 1) if width > 2 => {
                sums.extend(row(y).iter().map(|&value| u32::from(value)));
                double_row(&sums, 4, [1, 2], &mut line);
            }
            (2, 2) if width > 2 => {
                let (here, other) = nearest(y);
                sums.extend(
                    row(here)
                        .iter()
                        .zip(row(other))
                        .map(|(&here, &other)| u32::from(here) * 3 + u32::from(other)),
                );
                double_row(&sums, 16, [8, 7], &mut line);
            }
            (1, 2) => {
                let (here, other) = nearest(y);
                let round = if y.is_multiple_of(2) { 1 } else { 2 };
                line.extend(row(here).iter().zip(row(other)).map(|(&here, &other)| {
                    ((u32::from(here) * 3 + u32::from(other) + round) / 4) as u8
                }));
            }
            _ => {
                for &value in row(y / down) {
                    line.extend(std::iter::repeat_n(value as u8, across));
                }
            }
        }
        out.extend_from_slice(&line[..frame.width]);
    }
    out
}

/// YCbCr to RGB with the fixed-point constants of libjpeg.
fn ycc_to_rgb([y, cb, cr]: [u8; 3]) -> [u8; 3] {
    const HALF: i32 = 1 << 15;
    let y = i32::from(y);
    let (cb, cr) = (i32::from(cb) - 128, i32::from(cr) - 128);
    [
        y + ((91_881 * cr + HALF) >> 16),
        y + ((-22_554 * cb - 46_802 * cr + HALF) >> 16),
        y + ((116_130 * cb + HALF) >> 16),
    ]
    .map(|value| value.clamp(0, 255) as u8)
}

/// What the markers of a stream say of its colours.
#[derive(Default)]
struct ColorMarkers {
    jfif: bool,
    /// The transform of the Adobe marker.
    adobe: Option<u8>,
}

impl ColorMarkers {
    fn read(&mut self, marker: u8, payload: &[u8]) {
        if marker == 0xE0 && payload.starts_with(b"JFIF\0") {
            self.jfif = true;
        } else if marker == 0xEE && payload.len() >= 12 && payload.starts_with(b"Adobe") {
            self.adobe = Some(payload[11]);
        }
    }

    /// Whether the components are YCbCr. Many files are wrong about it, or
    /// were compressed by a program that changed the colours and not the
    /// header, so the stream comes first.
    fn is_ycc(&self, frame: &FrameHeader, header_says: bool) -> bool {
        if self.jfif {
            return true;
        }
        match self.adobe {
            Some(0) => return false,
            Some(1) => return true,
            _ => {}
        }
        let ids: Vec<u8> = frame.components.iter().map(|part| part.id).collect();
        if ids == *b"RGB" {
            return false;
        }
        // Nobody takes detail away from red, green or blue.
        header_says
            || frame
                .components
                .iter()
                .any(|part| part.sampling != frame.max_sampling)
    }
}

fn finish_frame(
    frame: &FrameHeader,
    planes: &[Plane],
    colors: &ColorMarkers,
    info: &JpegInfo,
) -> Vec<i32> {
    if let ([_], [plane]) = (&frame.components[..], planes) {
        return plane
            .samples
            .chunks_exact(plane.stride)
            .take(frame.height)
            .flat_map(|row| &row[..frame.width])
            .map(|&value| decode_sample(u32::from(value), info.bits_stored, info.signed))
            .collect();
    }
    let channels: Vec<Vec<u8>> = planes
        .iter()
        .zip(&frame.components)
        .map(|(plane, component)| enlarge(plane, frame, component))
        .collect();
    let is_ycc = colors.is_ycc(frame, info.ybr);
    let mut out = Vec::with_capacity(frame.width * frame.height * 3);
    for ((&a, &b), &c) in channels[0].iter().zip(&channels[1]).zip(&channels[2]) {
        let pixel = [a, b, c];
        let pixel = if is_ycc { ycc_to_rgb(pixel) } else { pixel };
        out.extend(pixel.map(i32::from));
    }
    out
}

/// Goes over the entropy-coded data of a scan and returns where the marker
/// after it is.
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
            0xD0..=0xD7 => continue,
            _ => return Ok(pos - 2),
        }
    }
}

/// See `JpegInfo::stream`.
pub(super) fn decode_stream(
    data: &[u8],
    start: usize,
    info: &JpegInfo,
    decode_samples: bool,
) -> Result<(Vec<i32>, usize), Error> {
    let mut pos = start;
    let first_marker = read_marker(data, &mut pos)?;
    if first_marker != MARKER_SOI {
        return Err(jpeg_error(format!(
            "expected SOI (FFD8) at start of JPEG frame, found marker FF{first_marker:02X}"
        )));
    }
    let mut tables = Tables {
        quant: [[0; 64]; 4],
        quant_defined: [false; 4],
        dc: [None, None, None, None],
        ac: [None, None, None, None],
    };
    let mut frame: Option<FrameHeader> = None;
    let mut restart_interval = 0u16;
    let mut colors = ColorMarkers::default();
    let mut planes: Vec<Plane> = Vec::new();
    let mut seen: Vec<usize> = Vec::new();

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
                let payload = read_segment(data, &mut pos, marker)?;
                colors.read(marker, payload);
            }
            MARKER_DQT => {
                let payload = read_segment(data, &mut pos, marker)?;
                parse_dqt(payload, &mut tables.quant, &mut tables.quant_defined)?;
            }
            MARKER_DHT => {
                let payload = read_segment(data, &mut pos, marker)?;
                parse_dht(payload, &mut tables.dc, &mut tables.ac)?;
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
                let header = parse_sof(payload, marker, info)?;
                planes.resize_with(header.components.len(), Plane::default);
                frame = Some(header);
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
                for part in &scan {
                    if seen.contains(&part.index) {
                        return Err(jpeg_error("a component is in two sequential scans"));
                    }
                    seen.push(part.index);
                }
                pos = if decode_samples {
                    decode_scan(
                        data,
                        pos,
                        frame_header,
                        &scan,
                        &tables,
                        usize::from(restart_interval),
                        &mut planes,
                    )?
                } else {
                    for part in &scan {
                        tables.decoder(&frame_header.components[part.index], part)?;
                    }
                    scan_entropy_markers(data, pos)?
                };
                if seen.len() < frame_header.components.len() {
                    continue;
                }
                let marker = read_marker(data, &mut pos)?;
                if marker != MARKER_EOI {
                    return Err(jpeg_error(format!(
                        "expected EOI (FFD9) after sequential DCT scan, found marker FF{marker:02X}"
                    )));
                }
                let samples = if decode_samples {
                    finish_frame(frame_header, &planes, &colors, info)
                } else {
                    Vec::new()
                };
                return Ok((samples, pos));
            }
            other => {
                return Err(jpeg_unsupported(format!(
                    "unsupported JPEG marker FF{other:02X} in sequential DCT stream"
                )));
            }
        }
    }
}
