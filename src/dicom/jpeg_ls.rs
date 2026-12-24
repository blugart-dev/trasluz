//! ITU-T T.87 JPEG-LS decoding for DICOM transfer syntaxes
//! 1.2.840.10008.1.2.4.80 (lossless) and .81 (near-lossless).
//!
//! Supported: single-component grayscale, precision 2..=16 bits, LOCO-I
//! regular and run modes, default and LSE type-1 coding parameters, NEAR
//! near-lossless error bounds, and encapsulated frames with or without a
//! Basic Offset Table.

use crate::dicom::rle::{EncapsulatedFragment, decode_sample};
use crate::error::Error;

const MARKER_SOI: u8 = 0xD8;
const MARKER_EOI: u8 = 0xD9;
const MARKER_SOS: u8 = 0xDA;
const MARKER_SOF55: u8 = 0xF7;
const MARKER_LSE: u8 = 0xF8;
const MARKER_DRI: u8 = 0xDD;

const LOG2_RUN: [u8; 32] = [
    0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 9, 10, 11, 12, 13,
    14, 15,
];

fn jls_error(message: impl Into<String>) -> Error {
    Error::Parse(format!("JPEG-LS: {}", message.into()))
}

fn jls_unsupported(message: impl Into<String>) -> Error {
    Error::Unsupported(format!("JPEG-LS: {}", message.into()))
}

/// Image-level DICOM context needed while decoding JPEG-LS frames.
#[derive(Debug, Clone, Copy)]
pub(crate) struct JpegLsInfo {
    pub frames: usize,
    pub rows: usize,
    pub cols: usize,
    pub bits_allocated: u16,
    pub bits_stored: u16,
    pub signed: bool,
    /// True for .81 near-lossless; false for .80 lossless.
    pub near_allowed: bool,
}

fn with_frame_context(frame_index: usize, error: Error) -> Error {
    match error {
        Error::Parse(message) => Error::Parse(format!("JPEG-LS frame {frame_index}: {message}")),
        Error::Unsupported(message) => {
            Error::Unsupported(format!("JPEG-LS frame {frame_index}: {message}"))
        }
        other => other,
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct LseParameters {
    maxval: Option<u16>,
    t1: Option<u16>,
    t2: Option<u16>,
    t3: Option<u16>,
    reset: Option<u16>,
}

struct JlsState {
    maxval: i32,
    near: i32,
    twonear: i32,
    range: i32,
    qbpp: i32,
    limit: i32,
    reset: i32,
    thresholds: [i32; 3],
    a: Vec<i64>,
    b: Vec<i64>,
    c: Vec<i32>,
    n: Vec<i64>,
    run_index: usize,
}

fn bit_length(value: i32) -> i32 {
    32 - value.unsigned_abs().leading_zeros() as i32
}

fn iso_clip(value: i32, minimum: i32, maximum: i32) -> i32 {
    if value > maximum || value < minimum {
        minimum
    } else {
        value
    }
}

impl JlsState {
    fn new(precision: u8, near: u8, parameters: LseParameters) -> Result<Self, Error> {
        let near = i32::from(near);
        let default_maxval = ((1u32 << precision) - 1) as i32;
        let maxval = match parameters.maxval {
            Some(0) | None => default_maxval,
            Some(value) => i32::from(value),
        };
        if maxval <= 0 || maxval >= (1 << precision) {
            return Err(jls_error(format!(
                "invalid maximum sample value {maxval} for precision {precision}"
            )));
        }
        let twonear = 2 * near + 1;
        let range = (maxval + twonear - 1) / twonear + 1;
        if range < 2 {
            return Err(jls_error(format!(
                "invalid JPEG-LS coding range {range} for MAXVAL={maxval} and NEAR={near}"
            )));
        }
        let mut qbpp = 0i32;
        loop {
            if qbpp >= 31 {
                return Err(jls_error("JPEG-LS coding range is too large"));
            }
            if (1i64 << qbpp) >= i64::from(range) {
                break;
            }
            qbpp += 1;
        }
        let (default_t1, default_t2, default_t3) = if maxval >= 128 {
            let factor = (maxval.min(4095) + 128) >> 8;
            let t1 = iso_clip(factor + 2 + 3 * near, near + 1, maxval);
            let t2 = iso_clip(4 * factor + 3 + 5 * near, t1, maxval);
            let t3 = iso_clip(17 * factor + 4 + 7 * near, t2, maxval);
            (t1, t2, t3)
        } else {
            let factor = 256 / (maxval + 1);
            let t1 = iso_clip(2i32.max(3 / factor + 3 * near), near + 1, maxval);
            let t2 = iso_clip(3i32.max(7 / factor + 5 * near), t1, maxval);
            let t3 = iso_clip(4i32.max(21 / factor + 7 * near), t2, maxval);
            (t1, t2, t3)
        };
        let parameter_or = |value: Option<u16>, default: i32| -> i32 {
            match value {
                Some(0) | None => default,
                Some(value) => i32::from(value),
            }
        };
        let t1 = parameter_or(parameters.t1, default_t1);
        let t2 = parameter_or(parameters.t2, default_t2);
        let t3 = parameter_or(parameters.t3, default_t3);
        let reset = parameter_or(parameters.reset, 64);
        if t1 > t2 || t2 > t3 || t3 > maxval {
            return Err(jls_error(format!(
                "invalid JPEG-LS thresholds T1={t1}, T2={t2}, T3={t3} for MAXVAL={maxval}"
            )));
        }
        if reset > 255.max(maxval) || reset <= 0 {
            return Err(jls_error(format!(
                "invalid JPEG-LS RESET value {reset} for MAXVAL={maxval}"
            )));
        }
        let bpp = bit_length(maxval).max(2);
        let limit = 2 * (bpp + bpp.max(8)) - qbpp;
        if limit <= 0 {
            return Err(jls_error(format!("invalid JPEG-LS Golomb limit {limit}")));
        }
        let initial_a = i64::from(((range + 32) >> 6).max(2));
        Ok(Self {
            maxval,
            near,
            twonear,
            range,
            qbpp,
            limit,
            reset,
            thresholds: [t1, t2, t3],
            a: vec![initial_a; 367],
            b: vec![0; 367],
            c: vec![0; 367],
            n: vec![1; 367],
            run_index: 0,
        })
    }

    fn downscale(&mut self, q: usize) {
        if self.n[q] == i64::from(self.reset) {
            self.a[q] >>= 1;
            self.b[q] >>= 1;
            self.n[q] >>= 1;
        }
        self.n[q] += 1;
    }

    fn update_regular(&mut self, q: usize, err: i64) -> Result<i64, Error> {
        if err.abs() > 0xFFFF {
            return Err(jls_error("decoded prediction error is out of range"));
        }
        self.a[q] = self.a[q]
            .checked_add(err.abs())
            .ok_or_else(|| jls_error("JPEG-LS state accumulator overflow"))?;
        let scaled = err
            .checked_mul(i64::from(self.twonear))
            .ok_or_else(|| jls_error("JPEG-LS bias accumulator overflow"))?;
        self.b[q] = self.b[q]
            .checked_add(scaled)
            .ok_or_else(|| jls_error("JPEG-LS bias accumulator overflow"))?;
        self.downscale(q);
        if self.b[q] <= -self.n[q] {
            self.b[q] = (self.b[q] + self.n[q]).max(1 - self.n[q]);
            if self.c[q] > -128 {
                self.c[q] -= 1;
            }
        } else if self.b[q] > 0 {
            self.b[q] = (self.b[q] - self.n[q]).min(0);
            if self.c[q] < 127 {
                self.c[q] += 1;
            }
        }
        Ok(scaled)
    }
}

fn quantize(thresholds: [i32; 3], near: i32, value: i32) -> i32 {
    let [t1, t2, t3] = thresholds;
    if value == 0 {
        0
    } else if value < 0 {
        if value <= -t3 {
            -4
        } else if value <= -t2 {
            -3
        } else if value <= -t1 {
            -2
        } else if value < -near {
            -1
        } else {
            0
        }
    } else if value <= near {
        0
    } else if value < t1 {
        1
    } else if value < t2 {
        2
    } else if value < t3 {
        3
    } else {
        4
    }
}

fn mid_pred(a: i32, b: i32, c: i32) -> i32 {
    if a > b {
        let t = a;
        let a = b;
        let b = t;
        if b > c { if a > c { a } else { c } } else { b }
    } else if b > c {
        if a > c { a } else { c }
    } else {
        b
    }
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

    /// Load the next JPEG-LS data chunk. An 0xFF byte is followed by a
    /// 7-bit escaped byte with MSB zero; a byte with MSB one starts a marker.
    fn load_chunk(&mut self) -> Result<bool, Error> {
        let first = *self
            .data
            .get(self.pos)
            .ok_or_else(|| jls_error("truncated entropy-coded JPEG-LS scan"))?;
        if first == 0xFF {
            let second = *self
                .data
                .get(self.pos + 1)
                .ok_or_else(|| jls_error("truncated 0xFF escape in JPEG-LS scan"))?;
            if second & 0x80 != 0 {
                return Ok(false);
            }
            self.pos += 2;
            self.buffer = (self.buffer << 8) | 0xFF;
            self.buffer = (self.buffer << 7) | u64::from(second & 0x7F);
            self.bits += 15;
            Ok(true)
        } else {
            self.pos += 1;
            self.buffer = (self.buffer << 8) | u64::from(first);
            self.bits += 8;
            Ok(true)
        }
    }

    fn ensure_bits(&mut self, needed: u32) -> Result<(), Error> {
        if needed > 32 {
            return Err(jls_error("internal error: bit request exceeds 32 bits"));
        }
        while self.bits < needed {
            if !self.load_chunk()? {
                return Err(jls_error(
                    "unexpected marker before all JPEG-LS samples were decoded",
                ));
            }
        }
        Ok(())
    }

    fn get_bit(&mut self) -> Result<u8, Error> {
        self.ensure_bits(1)?;
        self.bits -= 1;
        let value = ((self.buffer >> self.bits) & 1) as u8;
        if self.bits == 0 {
            self.buffer = 0;
        } else {
            self.buffer &= (1u64 << self.bits) - 1;
        }
        Ok(value)
    }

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

    fn read_marker_at_end(&mut self) -> Result<(u8, usize), Error> {
        self.buffer = 0;
        self.bits = 0;
        if self.data.get(self.pos) != Some(&0xFF) {
            return Err(jls_error(
                "expected marker prefix FF after JPEG-LS entropy-coded scan",
            ));
        }
        self.pos += 1;
        loop {
            let code = *self
                .data
                .get(self.pos)
                .ok_or_else(|| jls_error("truncated marker after JPEG-LS scan"))?;
            self.pos += 1;
            match code {
                0xFF => continue,
                0x00 => {
                    return Err(jls_error(
                        "invalid FF00 stuffing outside JPEG-LS entropy data",
                    ));
                }
                other if other < 0x80 => {
                    return Err(jls_error(format!(
                        "invalid marker FF{other:02X} after JPEG-LS scan"
                    )));
                }
                other => return Ok((other, self.pos)),
            }
        }
    }
}

fn decode_golomb(
    bits: &mut BitReader<'_>,
    k: i32,
    limit: i32,
    escape_bits: i32,
) -> Result<i64, Error> {
    if !(0..=31).contains(&k) || limit <= 0 || !(1..=31).contains(&escape_bits) {
        return Err(jls_error(format!(
            "invalid Golomb parameters k={k}, limit={limit}, escape_bits={escape_bits}"
        )));
    }
    let mut i = 0i32;
    while i < limit {
        if bits.get_bit()? == 1 {
            break;
        }
        i += 1;
    }
    if i < limit - 1 {
        let remainder = i64::from(bits.get_bits(k as u32)?);
        Ok(remainder + (i64::from(i) << k))
    } else if i == limit - 1 {
        let value = i64::from(bits.get_bits(escape_bits as u32)?);
        Ok(value + 1)
    } else {
        Err(jls_error(
            "invalid Golomb code: zero unary run reached the limit",
        ))
    }
}

fn read_marker(data: &[u8], pos: &mut usize) -> Result<u8, Error> {
    let first = *data
        .get(*pos)
        .ok_or_else(|| jls_error("unexpected end of JPEG-LS stream: expected marker"))?;
    if first != 0xFF {
        return Err(jls_error(format!(
            "expected marker prefix FF at offset {}, found {first:02X}",
            *pos
        )));
    }
    *pos += 1;
    loop {
        let code = *data
            .get(*pos)
            .ok_or_else(|| jls_error("truncated JPEG-LS marker"))?;
        *pos += 1;
        match code {
            0xFF => continue,
            0x00 => {
                return Err(jls_error(
                    "invalid FF00 stuffing outside JPEG-LS entropy data",
                ));
            }
            other => return Ok(other),
        }
    }
}

fn read_segment<'a>(data: &'a [u8], pos: &mut usize, marker: u8) -> Result<&'a [u8], Error> {
    let length_bytes = data
        .get(*pos..*pos + 2)
        .ok_or_else(|| jls_error(format!("truncated marker FF{marker:02X} segment length")))?;
    let length = usize::from(u16::from_be_bytes([length_bytes[0], length_bytes[1]]));
    if length < 2 {
        return Err(jls_error(format!(
            "invalid segment length {length} for JPEG-LS marker FF{marker:02X}"
        )));
    }
    *pos += 2;
    let payload_len = length - 2;
    let end = pos
        .checked_add(payload_len)
        .ok_or_else(|| jls_error("JPEG-LS segment length overflow"))?;
    let payload = data.get(*pos..end).ok_or_else(|| {
        jls_error(format!(
            "truncated content of JPEG-LS marker FF{marker:02X}"
        ))
    })?;
    *pos = end;
    Ok(payload)
}

struct FrameHeader {
    precision: u8,
    width: usize,
    height: usize,
    component_id: u8,
}

fn parse_sof55(payload: &[u8], info: &JpegLsInfo) -> Result<FrameHeader, Error> {
    if payload.len() < 6 {
        return Err(jls_error("truncated SOF55 frame header"));
    }
    let precision = payload[0];
    if !(2..=16).contains(&precision) {
        return Err(jls_error(format!(
            "precision {precision} is outside the supported range 2..=16"
        )));
    }
    if u16::from(precision) > info.bits_allocated {
        return Err(jls_error(format!(
            "precision {precision} exceeds DICOM BitsAllocated {}",
            info.bits_allocated
        )));
    }
    let height = usize::from(u16::from_be_bytes([payload[1], payload[2]]));
    let width = usize::from(u16::from_be_bytes([payload[3], payload[4]]));
    if height == 0 || width == 0 {
        return Err(jls_error(
            "SOF55 frame dimensions must be positive (DNL-defined zero-height frames are not supported)",
        ));
    }
    let components = usize::from(payload[5]);
    if components == 0 {
        return Err(jls_error("SOF55 frame declares zero components"));
    }
    let expected = 6usize
        .checked_add(3 * components)
        .ok_or_else(|| jls_error("SOF55 component count overflow"))?;
    if payload.len() != expected {
        return Err(jls_error(format!(
            "invalid SOF55 segment length: expected {expected} payload bytes, found {}",
            payload.len()
        )));
    }
    if components != 1 {
        return Err(jls_unsupported(format!(
            "multi-component/color JPEG-LS streams are not supported (components={components}); only single-component grayscale is supported"
        )));
    }
    let component_id = payload[6];
    let sampling = payload[7];
    let horizontal = sampling >> 4;
    let vertical = sampling & 0x0F;
    if horizontal != 1 || vertical != 1 {
        return Err(jls_unsupported(format!(
            "JPEG-LS component sampling {horizontal}x{vertical} is not supported; only 1x1 sampling for a single component is supported"
        )));
    }
    if payload[8] > 3 {
        return Err(jls_error(format!(
            "invalid JPEG-LS component mapping table selector {}",
            payload[8]
        )));
    }
    if width != info.cols || height != info.rows {
        return Err(jls_error(format!(
            "JPEG-LS frame dimensions {width}x{height} (columns x rows) do not match DICOM Columns x Rows {}x{}",
            info.cols, info.rows
        )));
    }
    Ok(FrameHeader {
        precision,
        width,
        height,
        component_id,
    })
}

fn parse_lse(payload: &[u8], parameters: &mut LseParameters) -> Result<(), Error> {
    if payload.is_empty() {
        return Err(jls_error("truncated LSE segment: missing extension id"));
    }
    let id = payload[0];
    match id {
        1 => {
            // id(1) + MAXVAL,T1,T2,T3,RESET (5 x u16) = 11 payload bytes.
            if payload.len() < 11 {
                return Err(jls_error(format!(
                    "truncated LSE type 1 coding parameters: {} payload bytes, expected at least 11",
                    payload.len()
                )));
            }
            let word = |offset: usize| -> u16 {
                u16::from_be_bytes([payload[offset], payload[offset + 1]])
            };
            parameters.maxval = Some(word(1));
            parameters.t1 = Some(word(3));
            parameters.t2 = Some(word(5));
            parameters.t3 = Some(word(7));
            parameters.reset = Some(word(9));
        }
        2 | 3 => {
            return Err(jls_unsupported(
                "JPEG-LS palette/mapping tables (LSE type 2/3) are not supported for grayscale",
            ));
        }
        4 => {
            return Err(jls_unsupported(
                "JPEG-LS oversize image extension (LSE type 4) is not supported",
            ));
        }
        other => {
            return Err(jls_error(format!(
                "invalid JPEG-LS LSE extension id {other}"
            )));
        }
    }
    Ok(())
}

struct ScanHeader {
    near: u8,
}

fn parse_sos(payload: &[u8], frame: &FrameHeader, info: &JpegLsInfo) -> Result<ScanHeader, Error> {
    if payload.is_empty() {
        return Err(jls_error("truncated JPEG-LS SOS scan header"));
    }
    if payload[0] != 1 {
        return Err(jls_unsupported(
            "multi-component/color JPEG-LS scans are not supported; only one scan component is supported",
        ));
    }
    if payload.len() != 6 {
        return Err(jls_error(format!(
            "invalid JPEG-LS SOS segment length {}: expected 6 payload bytes for one grayscale component",
            payload.len()
        )));
    }
    if payload[1] != frame.component_id {
        return Err(jls_error(format!(
            "SOS component selector {} does not match SOF55 component {}",
            payload[1], frame.component_id
        )));
    }
    if payload[2] != 0 {
        return Err(jls_unsupported(
            "JPEG-LS mapping table selectors in SOS are not supported for grayscale",
        ));
    }
    let near = payload[3];
    if near != 0 && !info.near_allowed {
        return Err(jls_error(format!(
            "JPEG-LS lossless transfer syntax requires NEAR=0, found NEAR={near}"
        )));
    }
    if payload[4] != 0 {
        return Err(jls_unsupported(format!(
            "JPEG-LS interleaving mode ILV={} is not supported; only non-interleaved single-component scans are supported",
            payload[4]
        )));
    }
    if payload[5] != 0 {
        return Err(jls_unsupported(
            "JPEG-LS point transform/successive approximation in SOS is not supported",
        ));
    }
    Ok(ScanHeader { near })
}

fn scan_entropy_markers(data: &[u8], mut pos: usize) -> Result<usize, Error> {
    loop {
        let byte = *data
            .get(pos)
            .ok_or_else(|| jls_error("truncated JPEG-LS scan: missing EOI"))?;
        if byte != 0xFF {
            pos += 1;
            continue;
        }
        pos += 1;
        let mut code = *data
            .get(pos)
            .ok_or_else(|| jls_error("truncated marker in JPEG-LS scan"))?;
        pos += 1;
        if code < 0x80 {
            // Escaped 7-bit data byte following 0xFF.
            continue;
        }
        while code == 0xFF {
            code = *data
                .get(pos)
                .ok_or_else(|| jls_error("truncated marker in JPEG-LS scan"))?;
            pos += 1;
        }
        match code {
            MARKER_EOI => return Ok(pos),
            0xD0..=0xD7 => continue,
            other if other < 0x80 => {
                return Err(jls_error(format!(
                    "invalid marker FF{other:02X} after JPEG-LS scan fill bytes"
                )));
            }
            other => {
                return Err(jls_error(format!(
                    "unexpected marker FF{other:02X} in JPEG-LS scan"
                )));
            }
        }
    }
}

fn decode_regular(bits: &mut BitReader<'_>, state: &mut JlsState, q: usize) -> Result<i64, Error> {
    let mut k = 0i32;
    while (state.n[q] << k) < state.a[q] {
        k += 1;
        if k > 31 {
            return Err(jls_error("Golomb parameter exceeds 31 bits"));
        }
    }
    let value = decode_golomb(bits, k, state.limit, state.qbpp)?;
    let mut err = if value & 1 != 0 {
        -((value + 1) >> 1)
    } else {
        value >> 1
    };
    if state.near == 0 && k == 0 && 2 * state.b[q] <= -state.n[q] {
        err = -(err + 1);
    }
    state.update_regular(q, err)
}

fn decode_runterm(
    bits: &mut BitReader<'_>,
    state: &mut JlsState,
    ri_type: usize,
    limit_add: i32,
) -> Result<i64, Error> {
    let q = 365 + ri_type;
    let mut temp = state.a[q];
    if ri_type == 1 {
        temp += state.n[q] >> 1;
    }
    let mut k = 0i32;
    while (state.n[q] << k) < temp {
        k += 1;
        if k > 31 {
            return Err(jls_error("run-term Golomb parameter exceeds 31 bits"));
        }
    }
    let limit = state.limit - limit_add - 1;
    let value = decode_golomb(bits, k, limit, state.qbpp)?;
    let mut map = 0i64;
    if k == 0 && (ri_type == 1 || value != 0) && 2 * state.b[q] < state.n[q] {
        map = 1;
    }
    let mut ret = value + ri_type as i64 + map;
    if ret & 1 != 0 {
        ret = map - ((ret + 1) >> 1);
        state.b[q] += 1;
    } else {
        ret >>= 1;
    }
    if ret.abs() > 0xFFFF {
        return Err(jls_error("run-term prediction error is out of range"));
    }
    let next_a = state.a[q] + ret.abs() - ri_type as i64;
    if next_a < 0 {
        return Err(jls_error("run-term state accumulator became negative"));
    }
    state.a[q] = next_a;
    let scaled = ret
        .checked_mul(i64::from(state.twonear))
        .ok_or_else(|| jls_error("run-term error scale overflow"))?;
    state.downscale(q);
    Ok(scaled)
}

fn apply_near_and_level(prediction: i64, state: &JlsState) -> i32 {
    let maxval = i64::from(state.maxval);
    let mut value = prediction;
    if state.near != 0 {
        if value < -i64::from(state.near) {
            value += i64::from(state.range) * i64::from(state.twonear);
        } else if value > maxval + i64::from(state.near) {
            value -= i64::from(state.range) * i64::from(state.twonear);
        }
        value = value.clamp(0, maxval);
    } else {
        value = value.rem_euclid(maxval + 1);
    }
    value as i32
}

fn decode_line(
    state: &mut JlsState,
    bits: &mut BitReader<'_>,
    previous_row: &[i32],
    current_row: &mut [i32],
    last2: i32,
) -> Result<(), Error> {
    let width = current_row.len();
    let mut x = 0usize;
    while x < width {
        let ra = if x > 0 {
            current_row[x - 1]
        } else {
            previous_row[0]
        };
        let rb = previous_row[x];
        let rc = if x > 0 { previous_row[x - 1] } else { last2 };
        let rd = if x + 1 >= width {
            previous_row[x]
        } else {
            previous_row[x + 1]
        };
        let d0 = rd - rb;
        let d1 = rb - rc;
        let d2 = rc - ra;
        if d0.abs() <= state.near && d1.abs() <= state.near && d2.abs() <= state.near {
            loop {
                if bits.get_bit()? == 0 {
                    break;
                }
                let chunk = 1usize << LOG2_RUN[state.run_index];
                let mut run = chunk;
                if x + run > width {
                    run = width - x;
                }
                for slot in &mut current_row[x..x + run] {
                    *slot = ra;
                }
                x += run;
                if run != chunk {
                    return Ok(());
                }
                if state.run_index < 31 {
                    state.run_index += 1;
                }
                if x >= width {
                    return Ok(());
                }
            }
            let run_bits = LOG2_RUN[state.run_index];
            let mut run = if run_bits > 0 {
                bits.get_bits(u32::from(run_bits))? as usize
            } else {
                0
            };
            if x + run > width {
                run = width - x;
            }
            for slot in &mut current_row[x..x + run] {
                *slot = ra;
            }
            x += run;
            if x >= width {
                return Err(jls_error(
                    "JPEG-LS run mode aborted run reaches end of line",
                ));
            }
            let rb = previous_row[x];
            let ri_type = usize::from((ra - rb).abs() <= state.near);
            let limit_add = i32::from(LOG2_RUN[state.run_index]);
            let err = decode_runterm(bits, state, ri_type, limit_add)?;
            if state.run_index > 0 {
                state.run_index -= 1;
            }
            let prediction = if state.near > 0 && ri_type == 1 {
                i64::from(ra) + err
            } else if rb < ra {
                i64::from(rb) - err
            } else {
                i64::from(rb) + err
            };
            current_row[x] = apply_near_and_level(prediction, state);
            x += 1;
        } else {
            let context = quantize(state.thresholds, state.near, d0) * 81
                + quantize(state.thresholds, state.near, d1) * 9
                + quantize(state.thresholds, state.near, d2);
            let base_prediction = mid_pred(ra, ra + rb - rc, rb);
            let (q, sign, adjusted_prediction) = if context < 0 {
                let q = (-context) as usize;
                let adjusted = (base_prediction - state.c[q]).clamp(0, state.maxval);
                (q, true, adjusted)
            } else {
                let q = context as usize;
                let adjusted = (base_prediction + state.c[q]).clamp(0, state.maxval);
                (q, false, adjusted)
            };
            let decoded = decode_regular(bits, state, q)?;
            let delta = if sign { -decoded } else { decoded };
            let prediction = i64::from(adjusted_prediction) + delta;
            current_row[x] = apply_near_and_level(prediction, state);
            x += 1;
        }
    }
    Ok(())
}

fn decode_scan(
    data: &[u8],
    start: usize,
    frame: &FrameHeader,
    scan: &ScanHeader,
    parameters: LseParameters,
    info: &JpegLsInfo,
) -> Result<(Vec<i32>, usize), Error> {
    let mut state = JlsState::new(frame.precision, scan.near, parameters)?;
    let width = frame.width;
    let height = frame.height;
    let sample_count = width
        .checked_mul(height)
        .ok_or_else(|| jls_error("JPEG-LS frame sample count overflow"))?;
    let mut output = vec![0i32; sample_count];
    let mut previous_row = vec![0i32; width];
    let mut current_row = vec![0i32; width];
    let mut last2 = 0i32;
    let mut bits = BitReader::new(data, start);
    let output_bits = info.bits_stored.max(u16::from(frame.precision));
    for y in 0..height {
        let old_first = previous_row[0];
        decode_line(
            &mut state,
            &mut bits,
            &previous_row,
            &mut current_row,
            last2,
        )?;
        for x in 0..width {
            output[y * width + x] = decode_sample(current_row[x] as u32, output_bits, info.signed);
        }
        last2 = old_first;
        std::mem::swap(&mut previous_row, &mut current_row);
    }
    let (marker, end) = bits.read_marker_at_end()?;
    if marker != MARKER_EOI {
        return Err(jls_error(format!(
            "expected EOI (FFD9) after JPEG-LS scan, found marker FF{marker:02X}"
        )));
    }
    Ok((output, end))
}

fn decode_one_stream(
    data: &[u8],
    start: usize,
    info: &JpegLsInfo,
    decode_samples: bool,
) -> Result<(Vec<i32>, usize), Error> {
    let mut pos = start;
    let first_marker = read_marker(data, &mut pos)?;
    if first_marker != MARKER_SOI {
        return Err(jls_error(format!(
            "expected SOI (FFD8) at start of JPEG-LS frame, found marker FF{first_marker:02X}"
        )));
    }
    let mut frame: Option<FrameHeader> = None;
    let mut parameters = LseParameters::default();

    loop {
        let marker = read_marker(data, &mut pos)?;
        match marker {
            MARKER_SOI => {
                return Err(jls_error("duplicate SOI marker before JPEG-LS scan"));
            }
            MARKER_EOI => {
                return Err(jls_error(
                    "unexpected EOI before JPEG-LS entropy-coded scan",
                ));
            }
            0xD0..=0xD7 => {
                return Err(jls_error("restart marker found outside JPEG-LS scan"));
            }
            0x01 => continue,
            0xE0..=0xEF | 0xFE => {
                let _ = read_segment(data, &mut pos, marker)?;
            }
            MARKER_SOF55 => {
                if frame.is_some() {
                    return Err(jls_error("duplicate SOF55 frame header"));
                }
                let payload = read_segment(data, &mut pos, marker)?;
                frame = Some(parse_sof55(payload, info)?);
            }
            MARKER_LSE => {
                let payload = read_segment(data, &mut pos, marker)?;
                parse_lse(payload, &mut parameters)?;
            }
            MARKER_DRI => {
                let payload = read_segment(data, &mut pos, marker)?;
                if !(2..=4).contains(&payload.len()) {
                    return Err(jls_error(format!(
                        "invalid JPEG-LS DRI segment length {}: expected 2, 3, or 4 interval bytes",
                        payload.len()
                    )));
                }
                let mut interval = 0u32;
                for &byte in payload {
                    interval = (interval << 8) | u32::from(byte);
                }
                if interval != 0 {
                    return Err(jls_unsupported(
                        "JPEG-LS restart intervals (nonzero DRI) are not supported",
                    ));
                }
            }
            0xC0..=0xCF => {
                return Err(jls_unsupported(format!(
                    "JPEG marker FF{marker:02X} is not JPEG-LS SOF55; only JPEG-LS lossless/near-lossless (SOF55) is supported"
                )));
            }
            MARKER_SOS => {
                let frame_header = frame
                    .as_ref()
                    .ok_or_else(|| jls_error("SOS appears before SOF55 frame header"))?;
                let payload = read_segment(data, &mut pos, marker)?;
                let scan = parse_sos(payload, frame_header, info)?;
                // Validate coding parameters in metadata-only mode too.
                let _ = JlsState::new(frame_header.precision, scan.near, parameters)?;
                if decode_samples {
                    return decode_scan(data, pos, frame_header, &scan, parameters, info);
                }
                let end = scan_entropy_markers(data, pos)?;
                return Ok((Vec::new(), end));
            }
            other => {
                return Err(jls_unsupported(format!(
                    "unsupported JPEG-LS marker FF{other:02X}"
                )));
            }
        }
    }
}

fn concat_fragments(fragments: &[EncapsulatedFragment]) -> Result<Vec<u8>, Error> {
    let total = fragments.iter().try_fold(0usize, |acc, fragment| {
        acc.checked_add(fragment.data.len())
            .ok_or_else(|| jls_error("encapsulated JPEG-LS fragment length overflow"))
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
    info: &JpegLsInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
) -> Result<Vec<usize>, Error> {
    if !bot.len().is_multiple_of(4) {
        return Err(jls_error(format!(
            "JPEG-LS Basic Offset Table length {} is not a multiple of 4",
            bot.len()
        )));
    }
    if fragments.is_empty() {
        return Err(jls_error(
            "encapsulated JPEG-LS Pixel Data contains no fragments",
        ));
    }
    let (chunks, _) = bot.as_chunks::<4>();
    let entries: Vec<u32> = chunks
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect();
    if entries.len() != info.frames {
        return Err(jls_error(format!(
            "JPEG-LS Basic Offset Table has {} entries, expected {} for NumberOfFrames",
            entries.len(),
            info.frames
        )));
    }
    if entries[0] != 0 {
        return Err(jls_error(format!(
            "first JPEG-LS Basic Offset Table entry must be 0, found {}",
            entries[0]
        )));
    }
    let mut starts = Vec::with_capacity(info.frames);
    for (frame_index, &entry) in entries.iter().enumerate() {
        let wanted = usize::try_from(entry)
            .map_err(|_| jls_error("JPEG-LS Basic Offset Table offset overflow"))?;
        let Some(fragment_index) = fragments
            .iter()
            .position(|fragment| fragment.offset == wanted)
        else {
            return Err(jls_error(format!(
                "JPEG-LS Basic Offset Table entry {entry} for frame {frame_index} does not point to a fragment item start"
            )));
        };
        if let Some(&previous) = starts.last()
            && fragment_index <= previous
        {
            return Err(jls_error(
                "JPEG-LS Basic Offset Table entries must point to strictly increasing fragments",
            ));
        }
        starts.push(fragment_index);
    }
    Ok(starts)
}

fn decode_bot_grouped_stream(
    data: &[u8],
    frame_index: usize,
    info: &JpegLsInfo,
    decode_samples: bool,
) -> Result<Vec<i32>, Error> {
    let (samples, end) = decode_one_stream(data, 0, info, decode_samples)
        .map_err(|err| with_frame_context(frame_index, err))?;
    if !trailing_padding_ok(&data[end..]) {
        return Err(with_frame_context(
            frame_index,
            jls_error("trailing data or extra JPEG-LS frame after EOI"),
        ));
    }
    Ok(samples)
}

fn decode_frames_mode(
    info: &JpegLsInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
    decode_samples: bool,
) -> Result<Vec<Vec<i32>>, Error> {
    if bot.is_empty() {
        if fragments.is_empty() {
            return Err(jls_error(
                "encapsulated JPEG-LS Pixel Data contains no fragments",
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
            return Err(jls_error(format!(
                "trailing data or more JPEG-LS frames than NumberOfFrames={}",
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
                return Err(jls_error(format!(
                    "JPEG-LS frame {frame_index} has no fragments"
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

pub(crate) fn decode_jpeg_ls_frames(
    info: &JpegLsInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
) -> Result<Vec<Vec<i32>>, Error> {
    decode_frames_mode(info, bot, fragments, true)
}

pub(crate) fn validate_jpeg_ls_frames(
    info: &JpegLsInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
) -> Result<(), Error> {
    decode_frames_mode(info, bot, fragments, false).map(|_| ())
}

pub(crate) fn decode_jpeg_ls_frames_selected<F>(
    info: &JpegLsInfo,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
    requested: &[usize],
    mut emit: F,
) -> Result<(), Error>
where
    F: FnMut(usize, Vec<i32>) -> Result<(), Error>,
{
    if let Some(&bad) = requested.iter().find(|&&index| index >= info.frames) {
        return Err(jls_error(format!(
            "JPEG-LS frame index {bad} is out of range 0..{}",
            info.frames
        )));
    }
    if bot.is_empty() {
        if fragments.is_empty() {
            return Err(jls_error(
                "encapsulated JPEG-LS Pixel Data contains no fragments",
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
            return Err(jls_error(format!(
                "trailing data or more JPEG-LS frames than NumberOfFrames={}",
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
            return Err(jls_error(format!(
                "JPEG-LS frame {frame_index} has no fragments"
            )));
        }
        let data = concat_fragments(&fragments[start..end])
            .map_err(|err| with_frame_context(frame_index, err))?;
        let samples = decode_bot_grouped_stream(&data, frame_index, info, true)?;
        emit(frame_index, samples)?;
    }
    Ok(())
}
