//! ITU-T T.81 lossless Huffman JPEG (SOF3) decoding for DICOM transfer
//! syntaxes 1.2.840.10008.1.2.4.57 (Process 14) and .70 (Selection Value 1).
//!
//! Supported: grayscale, and three full components in one or several scans,
//! precision 2..=16, predictors 1..=7, point transform, restart intervals aligned to MCU rows, byte stuffing,
//! category-16 differences (no extra bits, modulo-2^16 reconstruction), and
//! frames fragmented across encapsulated Pixel Data items with or without a
//! Basic Offset Table.

use crate::dicom::jpeg_frames::JpegInfo;
use crate::dicom::rle::decode_sample;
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

    /// Leaves the bits that fill the last byte of a scan and returns where the
    /// next marker is.
    fn finish(self) -> usize {
        self.pos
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
    component_ids: Vec<u8>,
}

fn parse_sof3(payload: &[u8], info: &JpegInfo) -> Result<JpegFrameHeader, Error> {
    let (rows, cols, bits_allocated) = (info.rows, info.cols, info.bits_allocated);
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
    if components != info.samples_per_pixel {
        return Err(jpeg_unsupported(format!(
            "a JPEG Lossless stream with {components} color component(s) in an image with SamplesPerPixel={} is not supported",
            info.samples_per_pixel
        )));
    }
    let mut component_ids: Vec<u8> = Vec::with_capacity(components);
    for &[id, sampling, _] in payload[6..].as_chunks::<3>().0 {
        if sampling != 0x11 {
            return Err(jpeg_unsupported(format!(
                "JPEG Lossless component sampling {}x{} is not supported; only 1x1 sampling is",
                sampling >> 4,
                sampling & 0x0F
            )));
        }
        if component_ids.contains(&id) {
            return Err(jpeg_parse_error(format!(
                "component {id} is declared twice"
            )));
        }
        component_ids.push(id);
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
        component_ids,
    })
}

struct ScanHeader {
    /// Position in the frame header and Huffman table of each component.
    components: Vec<(usize, usize)>,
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
    if components > frame.component_ids.len() {
        return Err(jpeg_unsupported(format!(
            "a scan of {components} color components in a frame of {} is not supported",
            frame.component_ids.len()
        )));
    }
    let expected = 4 + 2 * components;
    if payload.len() != expected {
        return Err(jpeg_parse_error(format!(
            "invalid SOS segment length: expected {expected} payload bytes, found {}",
            payload.len()
        )));
    }
    let (selectors, parameters) = payload[1..].split_at(2 * components);
    let mut selected: Vec<(usize, usize)> = Vec::with_capacity(components);
    for &[id, tables] in selectors.as_chunks::<2>().0 {
        let Some(index) = frame.component_ids.iter().position(|&other| other == id) else {
            return Err(jpeg_parse_error(format!(
                "SOS component selector {id} does not match any SOF3 component"
            )));
        };
        if selected.iter().any(|&(other, _)| other == index) {
            return Err(jpeg_parse_error(format!(
                "SOS selects component {id} twice"
            )));
        }
        let table_id = usize::from(tables >> 4);
        if table_id > 3 {
            return Err(jpeg_parse_error(format!(
                "invalid Huffman table selector {table_id} in SOS"
            )));
        }
        selected.push((index, table_id));
    }
    let predictor = parameters[0];
    if !(1..=7).contains(&predictor) {
        return Err(jpeg_parse_error(format!(
            "predictor selection value {predictor} is outside the supported range 1..=7"
        )));
    }
    let spectral_selection = parameters[1];
    if spectral_selection != 0 {
        return Err(jpeg_parse_error(format!(
            "SOS spectral selection Se={spectral_selection} must be 0 for lossless JPEG"
        )));
    }
    let ah = parameters[2] >> 4;
    let point_transform = parameters[2] & 0x0F;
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
        components: selected,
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

/// A component of a scan while it is decoded.
struct Channel<'a> {
    /// Position among the samples of a pixel.
    index: usize,
    table: &'a HuffmanTable,
    previous_row: Vec<u16>,
    current_row: Vec<u16>,
}

fn scan_channels<'a>(
    frame: &JpegFrameHeader,
    scan: &ScanHeader,
    tables: &'a [Option<HuffmanTable>; 4],
) -> Result<Vec<Channel<'a>>, Error> {
    scan.components
        .iter()
        .map(|&(index, table_id)| {
            Ok(Channel {
                index,
                table: tables[table_id].as_ref().ok_or_else(|| {
                    jpeg_parse_error(format!(
                        "Huffman table {table_id} is not defined before SOS"
                    ))
                })?,
                previous_row: vec![0; frame.width],
                current_row: vec![0; frame.width],
            })
        })
        .collect()
}

/// Decodes a scan into its places of `output`, which has the samples of each
/// pixel together, and returns where the marker after it is.
fn decode_scan(
    mut bits: BitReader<'_>,
    frame: &JpegFrameHeader,
    scan: &ScanHeader,
    mut channels: Vec<Channel<'_>>,
    restart_interval: u16,
    info: &JpegInfo,
    output: &mut [i32],
) -> Result<usize, Error> {
    let width = frame.width;
    let count = frame.component_ids.len();
    let initial_predictor =
        1i32 << (usize::from(frame.precision) - usize::from(scan.point_transform) - 1);
    let output_bits = info.bits_stored.max(u16::from(frame.precision));
    let interval_rows = usize::from(restart_interval) / width;
    let mut restart_index = 0usize;
    for (row, pixels) in output.chunks_exact_mut(width * count).enumerate() {
        let starts_interval = if interval_rows > 0 {
            row.is_multiple_of(interval_rows)
        } else {
            row == 0
        };
        if starts_interval && row > 0 {
            let marker = bits.read_marker_at_boundary()?;
            let expected = 0xD0 + (restart_index % 8) as u8;
            if marker != expected {
                return Err(jpeg_parse_error(format!(
                    "expected restart marker RST{} (FF{expected:02X}) after restart interval, found FF{marker:02X}",
                    restart_index % 8
                )));
            }
            restart_index += 1;
        }
        for (x, pixel) in pixels.chunks_exact_mut(count).enumerate() {
            for channel in &mut channels {
                let predictor = match (starts_interval, x) {
                    (true, 0) => initial_predictor,
                    (true, _) => i32::from(channel.current_row[x - 1]),
                    (false, 0) => i32::from(channel.previous_row[0]),
                    (false, _) => predictor_value(
                        scan.predictor,
                        i32::from(channel.current_row[x - 1]),
                        i32::from(channel.previous_row[x]),
                        i32::from(channel.previous_row[x - 1]),
                    ),
                };
                let category = read_huffman_symbol(&mut bits, channel.table)?;
                let difference = decode_difference(&mut bits, category)?;
                let value = ((predictor + difference) & 0xFFFF) as u16;
                channel.current_row[x] = value;
                let shifted = (u32::from(value) << scan.point_transform) & 0xFFFF;
                pixel[channel.index] = decode_sample(shifted, output_bits, info.signed);
            }
        }
        for channel in &mut channels {
            std::mem::swap(&mut channel.previous_row, &mut channel.current_row);
        }
    }
    Ok(bits.finish())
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
        return Err(jpeg_parse_error(format!(
            "expected SOI (FFD8) at start of JPEG frame, found marker FF{first_marker:02X}"
        )));
    }
    let mut tables: [Option<HuffmanTable>; 4] = [None, None, None, None];
    let mut frame: Option<JpegFrameHeader> = None;
    let mut restart_interval = 0u16;
    let mut output: Vec<i32> = Vec::new();
    let mut seen: Vec<usize> = Vec::new();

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
                let header = parse_sof3(payload, info)?;
                if decode_samples {
                    output = vec![0; header.width * header.height * header.component_ids.len()];
                }
                frame = Some(header);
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
                for &(index, _) in &scan.components {
                    if seen.contains(&index) {
                        return Err(jpeg_parse_error("a component is in two scans"));
                    }
                    seen.push(index);
                }
                let channels = scan_channels(frame_header, &scan, &tables)?;
                pos = if decode_samples {
                    decode_scan(
                        BitReader::new(data, pos),
                        frame_header,
                        &scan,
                        channels,
                        restart_interval,
                        info,
                        &mut output,
                    )?
                } else {
                    scan_entropy_markers(data, pos)?
                };
                if seen.len() < frame_header.component_ids.len() {
                    continue;
                }
                let marker = read_marker(data, &mut pos)?;
                if marker != MARKER_EOI {
                    return Err(jpeg_parse_error(format!(
                        "expected EOI (FFD9) after lossless scan, found marker FF{marker:02X}"
                    )));
                }
                return Ok((output, pos));
            }
            _ => {
                let _ = read_segment(data, &mut pos, marker)?;
            }
        }
    }
}

/// Goes over the entropy-coded data of a scan and returns where the marker
/// after it is.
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
            0xD0..=0xD7 => continue,
            _ => return Ok(pos - 2),
        }
    }
}
