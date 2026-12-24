//! ITU-T T.81 lossless Huffman JPEG (SOF3) decoding for DICOM transfer
//! syntaxes 1.2.840.10008.1.2.4.57 (Process 14) and .70 (Selection Value 1).
//!
//! Supported: single-component grayscale, precision 2..=16, predictors 1..=7,
//! point transform, restart intervals aligned to MCU rows, byte stuffing,
//! category-16 differences (no extra bits, modulo-2^16 reconstruction), and
//! frames fragmented across encapsulated Pixel Data items with or without a
//! Basic Offset Table.

use crate::dicom::rle::{EncapsulatedFragment, decode_sample};
use crate::error::Error;

const MARKER_SOI: u8 = 0xD8;
const MARKER_EOI: u8 = 0xD9;
const MARKER_SOS: u8 = 0xDA;
const MARKER_DHT: u8 = 0xC4;
const MARKER_DRI: u8 = 0xDD;
const MARKER_SOF3: u8 = 0xC3;

fn jpeg_parse_error(message: impl Into<String>) -> Error {
    Error::Parse(format!("JPEG Lossless: {}", message.into()))
}

fn jpeg_unsupported(message: impl Into<String>) -> Error {
    Error::Unsupported(format!("JPEG Lossless: {}", message.into()))
}

/// Image-level DICOM context needed while decoding JPEG Lossless frames.
#[derive(Debug, Clone, Copy)]
pub(crate) struct JpegLosslessInfo {
    pub frames: usize,
    pub rows: usize,
    pub cols: usize,
    pub bits_allocated: u16,
    pub bits_stored: u16,
    pub signed: bool,
}

fn with_frame_context(frame_index: usize, error: Error) -> Error {
    match error {
        Error::Parse(message) => Error::Parse(format!("JPEG frame {frame_index}: {message}")),
        Error::Unsupported(message) => {
            Error::Unsupported(format!("JPEG frame {frame_index}: {message}"))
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
    /// 8-bit prefix lookup: (symbol, code length); length 0 means a longer
    /// code (or unused prefix) that takes the bit-by-bit path.
    fast: [(u8, u8); 256],
}

fn build_huffman_table(
    counts: &[u8; 16],
    symbols: &[u8],
    is_dc: bool,
) -> Result<HuffmanTable, Error> {
    let total: usize = counts.iter().map(|&count| usize::from(count)).sum();
    if total == 0 {
        return Err(jpeg_parse_error("bad Huffman table: no symbols declared"));
    }
    if total > 256 {
        return Err(jpeg_parse_error(
            "bad Huffman table: more than 256 symbols declared",
        ));
    }
    if symbols.len() < total {
        return Err(jpeg_parse_error(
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
                .ok_or_else(|| jpeg_parse_error("bad Huffman table: code space overflow"))?;
            if end > (1u32 << len) {
                return Err(jpeg_parse_error(format!(
                    "bad Huffman table: oversubscribed at code length {len}"
                )));
            }
            mincode[len] = code as i32;
            maxcode[len] = (end - 1) as i32;
            valptr[len] = index;
            let chunk = symbols
                .get(index..index + count)
                .ok_or_else(|| jpeg_parse_error("bad Huffman table: truncated symbol list"))?;
            for (offset, &symbol) in chunk.iter().enumerate() {
                if is_dc && symbol > 16 {
                    return Err(jpeg_parse_error(format!(
                        "bad Huffman table: DC symbol {symbol} is outside the lossless difference categories 0..=16"
                    )));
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
            .ok_or_else(|| jpeg_parse_error("truncated entropy-coded scan"))?;
        if first == 0xFF {
            let second = *self
                .data
                .get(self.pos + 1)
                .ok_or_else(|| jpeg_parse_error("truncated 0xFF escape in entropy-coded scan"))?;
            if second == 0x00 {
                self.pos += 2;
                Ok(0xFF)
            } else {
                Err(jpeg_parse_error(format!(
                    "unexpected marker FF{second:02X} in entropy-coded scan (truncated scan or marker before all samples were decoded)"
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

    /// Load entropy bytes while bits < wanted, stopping cleanly at a marker,
    /// EOF, or truncated escape. Callers that actually need the missing bits
    /// will go through `ensure_bits`/`get_bits` and receive a precise error.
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

    /// Discard remaining padding bits and read the next marker code at a byte
    /// boundary. Returns the marker code without the 0xFF prefix.
    fn read_marker_at_boundary(&mut self) -> Result<u8, Error> {
        self.buffer = 0;
        self.bits = 0;
        let first = *self.data.get(self.pos).ok_or_else(|| {
            jpeg_parse_error("truncated scan: expected marker, found end of frame")
        })?;
        if first != 0xFF {
            return Err(jpeg_parse_error(format!(
                "expected marker prefix FF after entropy-coded interval, found {first:02X}"
            )));
        }
        self.pos += 1;
        loop {
            let code = *self
                .data
                .get(self.pos)
                .ok_or_else(|| jpeg_parse_error("truncated marker after entropy-coded scan"))?;
            self.pos += 1;
            match code {
                0xFF => continue,
                0x00 => {
                    return Err(jpeg_parse_error(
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
        .ok_or_else(|| jpeg_parse_error("unexpected end of JPEG stream: expected marker"))?;
    if first != 0xFF {
        return Err(jpeg_parse_error(format!(
            "expected marker prefix FF at offset {}, found {first:02X}",
            *pos
        )));
    }
    *pos += 1;
    loop {
        let code = *data
            .get(*pos)
            .ok_or_else(|| jpeg_parse_error("truncated JPEG marker"))?;
        *pos += 1;
        match code {
            0xFF => continue,
            0x00 => {
                return Err(jpeg_parse_error(
                    "invalid FF00 stuffing outside entropy-coded data",
                ));
            }
            other => return Ok(other),
        }
    }
}

fn read_segment<'a>(data: &'a [u8], pos: &mut usize, marker: u8) -> Result<&'a [u8], Error> {
    let length_bytes = data.get(*pos..*pos + 2).ok_or_else(|| {
        jpeg_parse_error(format!("truncated marker FF{marker:02X} segment length"))
    })?;
    let length = usize::from(u16::from_be_bytes([length_bytes[0], length_bytes[1]]));
    if length < 2 {
        return Err(jpeg_parse_error(format!(
            "invalid segment length {length} for JPEG marker FF{marker:02X}"
        )));
    }
    *pos += 2;
    let payload_len = length - 2;
    let end = pos
        .checked_add(payload_len)
        .ok_or_else(|| jpeg_parse_error("JPEG segment length overflow"))?;
    let payload = data.get(*pos..end).ok_or_else(|| {
        jpeg_parse_error(format!("truncated content of JPEG marker FF{marker:02X}"))
    })?;
    *pos = end;
    Ok(payload)
}

struct JpegFrameHeader {
    precision: u8,
    width: usize,
    height: usize,
    component_id: u8,
}

fn parse_sof3(
    payload: &[u8],
    rows: usize,
    cols: usize,
    bits_allocated: u16,
) -> Result<JpegFrameHeader, Error> {
    if payload.len() < 6 {
        return Err(jpeg_parse_error("truncated SOF3 frame header"));
    }
    let precision = payload[0];
    if !(2..=16).contains(&precision) {
        return Err(jpeg_parse_error(format!(
            "precision {precision} is outside the supported range 2..=16"
        )));
    }
    if u16::from(precision) > bits_allocated {
        return Err(jpeg_parse_error(format!(
            "precision {precision} exceeds DICOM BitsAllocated {bits_allocated}"
        )));
    }
    let height = usize::from(u16::from_be_bytes([payload[1], payload[2]]));
    let width = usize::from(u16::from_be_bytes([payload[3], payload[4]]));
    if height == 0 || width == 0 {
        return Err(jpeg_parse_error("SOF3 frame dimensions must be positive"));
    }
    let components = usize::from(payload[5]);
    if components == 0 {
        return Err(jpeg_parse_error("SOF3 frame declares zero components"));
    }
    let expected = 6usize
        .checked_add(3 * components)
        .ok_or_else(|| jpeg_parse_error("SOF3 component count overflow"))?;
    if payload.len() != expected {
        return Err(jpeg_parse_error(format!(
            "invalid SOF3 segment length: expected {expected} payload bytes, found {}",
            payload.len()
        )));
    }
    if components != 1 {
        return Err(jpeg_unsupported(format!(
            "multi-component/color JPEG Lossless streams are not supported (components={components}); only single-component grayscale is supported"
        )));
    }
    let component_id = payload[6];
    let sampling = payload[7];
    let horizontal = sampling >> 4;
    let vertical = sampling & 0x0F;
    if horizontal != 1 || vertical != 1 {
        return Err(jpeg_unsupported(format!(
            "JPEG Lossless component sampling {horizontal}x{vertical} is not supported; only 1x1 sampling for a single component is supported"
        )));
    }
    if width != cols || height != rows {
        return Err(jpeg_parse_error(format!(
            "JPEG Lossless frame dimensions {width}x{height} (columns x rows) do not match DICOM Columns x Rows {cols}x{rows}"
        )));
    }
    Ok(JpegFrameHeader {
        precision,
        width,
        height,
        component_id,
    })
}

struct ScanHeader {
    table_id: u8,
    predictor: u8,
    point_transform: u8,
}

fn parse_sos(payload: &[u8], frame: &JpegFrameHeader) -> Result<ScanHeader, Error> {
    if payload.is_empty() {
        return Err(jpeg_parse_error("truncated SOS scan header"));
    }
    let components = usize::from(payload[0]);
    if components == 0 {
        return Err(jpeg_parse_error("SOS scan header declares zero components"));
    }
    if components != 1 {
        return Err(jpeg_unsupported(
            "multi-component/color JPEG Lossless scans are not supported; only one scan component is supported",
        ));
    }
    let expected = 4 + 2 * components;
    if payload.len() != expected {
        return Err(jpeg_parse_error(format!(
            "invalid SOS segment length: expected {expected} payload bytes, found {}",
            payload.len()
        )));
    }
    let component_id = payload[1];
    if component_id != frame.component_id {
        return Err(jpeg_parse_error(format!(
            "SOS component selector {component_id} does not match SOF3 component {}",
            frame.component_id
        )));
    }
    let table_selector = payload[2];
    let table_id = table_selector >> 4;
    if table_id > 3 {
        return Err(jpeg_parse_error(format!(
            "invalid Huffman table selector {table_id} in SOS"
        )));
    }
    let predictor = payload[3];
    if !(1..=7).contains(&predictor) {
        return Err(jpeg_parse_error(format!(
            "predictor selection value {predictor} is outside the supported range 1..=7"
        )));
    }
    let spectral_selection = payload[4];
    if spectral_selection != 0 {
        return Err(jpeg_parse_error(format!(
            "SOS spectral selection Se={spectral_selection} must be 0 for lossless JPEG"
        )));
    }
    let ah = payload[5] >> 4;
    let point_transform = payload[5] & 0x0F;
    if ah != 0 {
        return Err(jpeg_parse_error(
            "SOS successive approximation Ah must be 0 for lossless JPEG",
        ));
    }
    if point_transform >= frame.precision {
        return Err(jpeg_parse_error(format!(
            "point transform Al={point_transform} must be less than precision {}",
            frame.precision
        )));
    }
    Ok(ScanHeader {
        table_id,
        predictor,
        point_transform,
    })
}

fn parse_dht(payload: &[u8], tables: &mut [Option<HuffmanTable>; 4]) -> Result<(), Error> {
    let mut pos = 0usize;
    while pos < payload.len() {
        let info = payload[pos];
        pos += 1;
        let class = info >> 4;
        let id = info & 0x0F;
        if class > 1 {
            return Err(jpeg_parse_error(format!(
                "bad Huffman table: invalid class {class}"
            )));
        }
        if id > 3 {
            return Err(jpeg_parse_error(format!(
                "bad Huffman table: invalid table id {id}"
            )));
        }
        let counts_slice = payload
            .get(pos..pos + 16)
            .ok_or_else(|| jpeg_parse_error("bad Huffman table: truncated code counts in DHT"))?;
        let mut counts = [0u8; 16];
        counts.copy_from_slice(counts_slice);
        pos += 16;
        let total: usize = counts.iter().map(|&count| usize::from(count)).sum();
        let end = pos
            .checked_add(total)
            .ok_or_else(|| jpeg_parse_error("bad Huffman table: symbol count overflow"))?;
        let symbols = payload
            .get(pos..end)
            .ok_or_else(|| jpeg_parse_error("bad Huffman table: truncated symbols in DHT"))?;
        pos = end;
        let table = build_huffman_table(&counts, symbols, class == 0)?;
        if class == 0 {
            tables[usize::from(id)] = Some(table);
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
                .ok_or_else(|| jpeg_parse_error("bad Huffman table: lookup index out of range"));
        }
    }
    Err(jpeg_parse_error(
        "invalid Huffman code in entropy-coded scan",
    ))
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
        // Table H.2 category 16: no extra bits follow. Modulo 2^16 this is
        // the difference 32,768 (equivalent to -32,768).
        16 => Ok(32_768),
        other => Err(jpeg_parse_error(format!(
            "invalid lossless difference category {other}"
        ))),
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
        _ => 0,
    }
}

fn decode_scan(
    data: &[u8],
    start: usize,
    frame: &JpegFrameHeader,
    scan: &ScanHeader,
    table: &HuffmanTable,
    restart_interval: u16,
    info: &JpegLosslessInfo,
) -> Result<(Vec<i32>, usize), Error> {
    let width = frame.width;
    let total = width
        .checked_mul(frame.height)
        .ok_or_else(|| jpeg_parse_error("JPEG frame sample count overflow"))?;
    let mut output = Vec::with_capacity(total);
    let mut previous_row = vec![0u16; width];
    let mut current_row = vec![0u16; width];
    let initial_predictor =
        1i32 << (usize::from(frame.precision) - usize::from(scan.point_transform) - 1);
    let output_bits = info.bits_stored.max(u16::from(frame.precision));
    let mut bits = BitReader::new(data, start);
    let interval = usize::from(restart_interval);
    let mut sample_index = 0usize;
    let mut restart_index = 0usize;

    while sample_index < total {
        let interval_start = sample_index;
        let interval_end = if interval > 0 {
            (interval_start + interval).min(total)
        } else {
            total
        };
        let mut row_in_interval = 0usize;
        while sample_index < interval_end {
            let x = sample_index % width;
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
                    scan.predictor,
                    i32::from(current_row[x - 1]),
                    i32::from(previous_row[x]),
                    i32::from(previous_row[x - 1]),
                )
            };
            let category = read_huffman_symbol(&mut bits, table)?;
            let difference = decode_difference(&mut bits, category)?;
            let reconstructed = (predictor + difference) & 0xFFFF;
            let transformed = reconstructed as u16;
            current_row[x] = transformed;
            let shifted = (u32::from(transformed) << usize::from(scan.point_transform)) & 0xFFFF;
            output.push(decode_sample(shifted, output_bits, info.signed));
            sample_index += 1;
            if x + 1 == width {
                std::mem::swap(&mut previous_row, &mut current_row);
                row_in_interval += 1;
            }
        }
        if sample_index < total {
            let marker = bits.read_marker_at_boundary()?;
            let expected = 0xD0 + (restart_index % 8) as u8;
            if marker != expected {
                return Err(jpeg_parse_error(format!(
                    "expected restart marker RST{} (FF{expected:02X}) after restart interval, found FF{marker:02X}",
                    restart_index % 8
                )));
            }
            restart_index += 1;
        } else {
            let marker = bits.read_marker_at_boundary()?;
            if marker != MARKER_EOI {
                return Err(jpeg_parse_error(format!(
                    "expected EOI (FFD9) after lossless scan, found marker FF{marker:02X}"
                )));
            }
            return Ok((output, bits.pos));
        }
    }
    Err(jpeg_parse_error("lossless scan ended without EOI"))
}

fn decode_one_stream(
    data: &[u8],
    start: usize,
    info: &JpegLosslessInfo,
    decode_samples: bool,
) -> Result<(Vec<i32>, usize), Error> {
    let mut pos = start;
    let first_marker = read_marker(data, &mut pos)?;
    if first_marker != MARKER_SOI {
        return Err(jpeg_parse_error(format!(
            "expected SOI (FFD8) at start of JPEG frame, found marker FF{first_marker:02X}"
        )));
    }
    let mut tables: [Option<HuffmanTable>; 4] = [None, None, None, None];
    let mut frame: Option<JpegFrameHeader> = None;
    let mut restart_interval = 0u16;

    loop {
        let marker = read_marker(data, &mut pos)?;
        match marker {
            MARKER_SOI => {
                return Err(jpeg_parse_error(
                    "duplicate SOI marker before entropy-coded scan",
                ));
            }
            MARKER_EOI => {
                return Err(jpeg_parse_error("unexpected EOI before entropy-coded scan"));
            }
            0xD0..=0xD7 => {
                return Err(jpeg_parse_error(
                    "restart marker found outside entropy-coded scan",
                ));
            }
            0x01 => continue, // TEM standalone marker
            MARKER_SOF3 => {
                if frame.is_some() {
                    return Err(jpeg_parse_error("duplicate SOF3 frame header"));
                }
                let payload = read_segment(data, &mut pos, marker)?;
                frame = Some(parse_sof3(
                    payload,
                    info.rows,
                    info.cols,
                    info.bits_allocated,
                )?);
            }
            0xC0..=0xCF if marker != MARKER_DHT => {
                return Err(jpeg_unsupported(format!(
                    "JPEG marker FF{marker:02X} is not lossless SOF3; only ITU-T T.81 lossless Huffman (SOF3) is supported"
                )));
            }
            MARKER_DHT => {
                let payload = read_segment(data, &mut pos, marker)?;
                parse_dht(payload, &mut tables)?;
            }
            MARKER_DRI => {
                let payload = read_segment(data, &mut pos, marker)?;
                if payload.len() != 2 {
                    return Err(jpeg_parse_error(format!(
                        "invalid DRI length {}: expected 2 payload bytes",
                        payload.len()
                    )));
                }
                restart_interval = u16::from_be_bytes([payload[0], payload[1]]);
            }
            MARKER_SOS => {
                let frame_header = frame
                    .as_ref()
                    .ok_or_else(|| jpeg_parse_error("SOS appears before SOF3 frame header"))?;
                if restart_interval > 0 && usize::from(restart_interval) % frame_header.width != 0 {
                    return Err(jpeg_parse_error(format!(
                        "restart interval {restart_interval} is not a multiple of JPEG row width {}",
                        frame_header.width
                    )));
                }
                let payload = read_segment(data, &mut pos, marker)?;
                let scan = parse_sos(payload, frame_header)?;
                let table = tables[usize::from(scan.table_id)].as_ref().ok_or_else(|| {
                    jpeg_parse_error(format!(
                        "Huffman table {} is not defined before SOS",
                        scan.table_id
                    ))
                })?;
                if decode_samples {
                    return decode_scan(
                        data,
                        pos,
                        frame_header,
                        &scan,
                        table,
                        restart_interval,
                        info,
                    );
                }
                let end = scan_entropy_markers(data, pos)?;
                return Ok((Vec::new(), end));
            }
            _ => {
                let _ = read_segment(data, &mut pos, marker)?;
            }
        }
    }
}

/// Structural scan of entropy-coded bytes up to EOI (no Huffman decoding).
fn scan_entropy_markers(data: &[u8], mut pos: usize) -> Result<usize, Error> {
    loop {
        let byte = *data
            .get(pos)
            .ok_or_else(|| jpeg_parse_error("truncated JPEG scan: missing EOI"))?;
        if byte != 0xFF {
            pos += 1;
            continue;
        }
        pos += 1;
        let mut code = *data
            .get(pos)
            .ok_or_else(|| jpeg_parse_error("truncated marker in JPEG scan"))?;
        pos += 1;
        if code == 0x00 {
            continue;
        }
        while code == 0xFF {
            code = *data
                .get(pos)
                .ok_or_else(|| jpeg_parse_error("truncated marker in JPEG scan"))?;
            pos += 1;
        }
        match code {
            0x00 => {
                return Err(jpeg_parse_error(
                    "invalid FF00 stuffing outside entropy-coded data",
                ));
            }
            MARKER_EOI => return Ok(pos),
            0xD0..=0xD7 => continue,
            other => {
                return Err(jpeg_parse_error(format!(
                    "unexpected marker FF{other:02X} in JPEG lossless scan"
                )));
            }
        }
    }
}

fn concat_fragments(fragments: &[EncapsulatedFragment]) -> Result<Vec<u8>, Error> {
    let total = fragments.iter().try_fold(0usize, |acc, fragment| {
        acc.checked_add(fragment.data.len())
            .ok_or_else(|| jpeg_parse_error("encapsulated JPEG fragment length overflow"))
    })?;
    let mut data = Vec::with_capacity(total);
    for fragment in fragments {
        data.extend_from_slice(&fragment.data);
    }
    Ok(data)
}

fn decode_bot_grouped_stream(
    data: &[u8],
    frame_index: usize,
    info: &JpegLosslessInfo,
    decode_samples: bool,
) -> Result<Vec<i32>, Error> {
    let (samples, end) = decode_one_stream(data, 0, info, decode_samples)
        .map_err(|err| with_frame_context(frame_index, err))?;
    if !trailing_padding_ok(&data[end..]) {
        return Err(with_frame_context(
            frame_index,
            jpeg_parse_error("trailing data or extra JPEG frame after EOI"),
        ));
    }
    Ok(samples)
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

fn decode_bot_frames(
    info: &JpegLosslessInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
    decode_samples: bool,
) -> Result<Vec<Vec<i32>>, Error> {
    if !bot.len().is_multiple_of(4) {
        return Err(jpeg_parse_error(format!(
            "JPEG Basic Offset Table length {} is not a multiple of 4",
            bot.len()
        )));
    }
    if fragments.is_empty() {
        return Err(jpeg_parse_error(
            "encapsulated JPEG Pixel Data contains no fragments",
        ));
    }
    let (chunks, _) = bot.as_chunks::<4>();
    let entries: Vec<u32> = chunks
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect();
    if entries.len() != info.frames {
        return Err(jpeg_parse_error(format!(
            "JPEG Basic Offset Table has {} entries, expected {} for NumberOfFrames",
            entries.len(),
            info.frames
        )));
    }
    if entries[0] != 0 {
        return Err(jpeg_parse_error(format!(
            "first JPEG Basic Offset Table entry must be 0, found {}",
            entries[0]
        )));
    }
    let mut starts = Vec::with_capacity(info.frames);
    for (frame_index, &entry) in entries.iter().enumerate() {
        let wanted = usize::try_from(entry)
            .map_err(|_| jpeg_parse_error("JPEG Basic Offset Table offset overflow"))?;
        let Some(fragment_index) = fragments
            .iter()
            .position(|fragment| fragment.offset == wanted)
        else {
            return Err(jpeg_parse_error(format!(
                "JPEG Basic Offset Table entry {entry} for frame {frame_index} does not point to a fragment item start"
            )));
        };
        if let Some(&previous) = starts.last()
            && fragment_index <= previous
        {
            return Err(jpeg_parse_error(
                "JPEG Basic Offset Table entries must point to strictly increasing fragments",
            ));
        }
        starts.push(fragment_index);
    }
    let mut output = Vec::with_capacity(info.frames);
    for frame_index in 0..info.frames {
        let start = starts[frame_index];
        let end = starts
            .get(frame_index + 1)
            .copied()
            .unwrap_or(fragments.len());
        if start >= end {
            return Err(jpeg_parse_error(format!(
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

pub(crate) fn decode_jpeg_lossless_frames(
    info: &JpegLosslessInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
) -> Result<Vec<Vec<i32>>, Error> {
    decode_jpeg_lossless_frames_mode(info, bot, fragments, true)
}

/// Validate JPEG Lossless headers, Huffman tables, dimensions, colour
/// constraints, fragment/BOT mapping, and scan termination (through EOI)
/// without reconstructing samples. Used for fast directory listing.
pub(crate) fn validate_jpeg_lossless_frames(
    info: &JpegLosslessInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
) -> Result<(), Error> {
    decode_jpeg_lossless_frames_mode(info, bot, fragments, false).map(|_| ())
}

fn decode_jpeg_lossless_frames_mode(
    info: &JpegLosslessInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
    decode_samples: bool,
) -> Result<Vec<Vec<i32>>, Error> {
    if bot.is_empty() {
        if fragments.is_empty() {
            return Err(jpeg_parse_error(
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
            return Err(jpeg_parse_error(format!(
                "trailing data or more JPEG frames than NumberOfFrames={}",
                info.frames
            )));
        }
        Ok(output)
    } else {
        decode_bot_frames(info, bot, fragments, decode_samples)
    }
}

pub(crate) fn decode_jpeg_lossless_frames_selected<F>(
    info: &JpegLosslessInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
    requested: &[usize],
    mut emit: F,
) -> Result<(), Error>
where
    F: FnMut(usize, Vec<i32>) -> Result<(), Error>,
{
    if let Some(&bad) = requested.iter().find(|&&index| index >= info.frames) {
        return Err(jpeg_parse_error(format!(
            "JPEG frame index {bad} is out of range 0..{}",
            info.frames
        )));
    }
    if bot.is_empty() {
        if fragments.is_empty() {
            return Err(jpeg_parse_error(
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
            return Err(jpeg_parse_error(format!(
                "trailing data or more JPEG frames than NumberOfFrames={}",
                info.frames
            )));
        }
        return Ok(());
    }
    if !bot.len().is_multiple_of(4) {
        return Err(jpeg_parse_error(format!(
            "JPEG Basic Offset Table length {} is not a multiple of 4",
            bot.len()
        )));
    }
    if fragments.is_empty() {
        return Err(jpeg_parse_error(
            "encapsulated JPEG Pixel Data contains no fragments",
        ));
    }
    let (chunks, _) = bot.as_chunks::<4>();
    let entries: Vec<u32> = chunks
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect();
    if entries.len() != info.frames {
        return Err(jpeg_parse_error(format!(
            "JPEG Basic Offset Table has {} entries, expected {} for NumberOfFrames",
            entries.len(),
            info.frames
        )));
    }
    if entries[0] != 0 {
        return Err(jpeg_parse_error(format!(
            "first JPEG Basic Offset Table entry must be 0, found {}",
            entries[0]
        )));
    }
    let mut starts = Vec::with_capacity(info.frames);
    for (frame_index, &entry) in entries.iter().enumerate() {
        let wanted = usize::try_from(entry)
            .map_err(|_| jpeg_parse_error("JPEG Basic Offset Table offset overflow"))?;
        let Some(fragment_index) = fragments
            .iter()
            .position(|fragment| fragment.offset == wanted)
        else {
            return Err(jpeg_parse_error(format!(
                "JPEG Basic Offset Table entry {entry} for frame {frame_index} does not point to a fragment item start"
            )));
        };
        if let Some(&previous) = starts.last()
            && fragment_index <= previous
        {
            return Err(jpeg_parse_error(
                "JPEG Basic Offset Table entries must point to strictly increasing fragments",
            ));
        }
        starts.push(fragment_index);
    }
    for &frame_index in requested {
        let start = starts[frame_index];
        let end = starts
            .get(frame_index + 1)
            .copied()
            .unwrap_or(fragments.len());
        if start >= end {
            return Err(jpeg_parse_error(format!(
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
