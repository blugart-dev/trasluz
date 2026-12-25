use super::geometry::Orientation;
use super::mq::{CTX_AGG, CTX_MAG0, CTX_SC0, CTX_UNI, CTX_ZC0, MqDecoder};
use super::packet::CodeblockPacketState;
use super::{j2k_error, j2k_unsupported};
use crate::error::Error;

const MAX_BITPLANES: u32 = 24;
const MAX_COEFFICIENT_MAGNITUDE: u32 = 1 << 24;

#[derive(Clone)]
struct CodeblockState {
    width: usize,
    height: usize,
    sig: Vec<bool>,
    visited: Vec<bool>,
    was_sig: Vec<bool>,
    refined: Vec<bool>,
    negative: Vec<bool>,
    magnitude: Vec<u32>,
    vertical_causal: bool,
}

impl CodeblockState {
    fn new(width: usize, height: usize) -> Self {
        let count = width * height;
        Self {
            width,
            height,
            sig: vec![false; count],
            visited: vec![false; count],
            was_sig: vec![false; count],
            refined: vec![false; count],
            negative: vec![false; count],
            magnitude: vec![0; count],
            vertical_causal: false,
        }
    }

    fn index(&self, x: usize, y: usize) -> usize {
        y * self.width + x
    }

    fn is_sig(&self, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return false;
        }
        self.sig[self.index(x as usize, y as usize)]
    }

    fn neighbor_counts(&self, x: usize, y: usize) -> (u32, u32, u32, bool) {
        let xi = x as i32;
        let yi = y as i32;
        let stripe_end = if self.vertical_causal {
            (((y / 4) + 1) * 4).min(self.height) as i32
        } else {
            self.height as i32
        };
        let sig = |nx: i32, ny: i32| -> bool {
            if self.vertical_causal && ny >= stripe_end {
                false
            } else {
                self.is_sig(nx, ny)
            }
        };
        let h = u32::from(sig(xi - 1, yi)) + u32::from(sig(xi + 1, yi));
        let v = u32::from(sig(xi, yi - 1)) + u32::from(sig(xi, yi + 1));
        let d = u32::from(sig(xi - 1, yi - 1))
            + u32::from(sig(xi + 1, yi - 1))
            + u32::from(sig(xi - 1, yi + 1))
            + u32::from(sig(xi + 1, yi + 1));
        let any = h + v + d > 0;
        (h, v, d, any)
    }

    fn sign_contribution(&self, x: i32, y: i32) -> i32 {
        if !self.is_sig(x, y) {
            return 0;
        }
        let negative = self.negative[self.index(x as usize, y as usize)];
        if negative { -1 } else { 1 }
    }

    fn sign_context(&self, x: usize, y: usize) -> (usize, u8) {
        let xi = x as i32;
        let yi = y as i32;
        let stripe_end = if self.vertical_causal {
            (((y / 4) + 1) * 4).min(self.height) as i32
        } else {
            self.height as i32
        };
        let contribution = |nx: i32, ny: i32| -> i32 {
            if self.vertical_causal && ny >= stripe_end {
                0
            } else {
                self.sign_contribution(nx, ny)
            }
        };
        let h = (contribution(xi - 1, yi) + contribution(xi + 1, yi)).clamp(-1, 1);
        let v = (contribution(xi, yi - 1) + contribution(xi, yi + 1)).clamp(-1, 1);
        let (context, xor) = match (h, v) {
            (0, 0) => (0, 0),
            (0, 1) => (1, 0),
            (0, -1) => (1, 1),
            (1, 0) => (2, 0),
            (-1, 0) => (2, 1),
            (1, 1) => (3, 0),
            (-1, -1) => (3, 1),
            (1, -1) => (4, 0),
            (-1, 1) => (4, 1),
            _ => (0, 0),
        };
        (CTX_SC0 + context, xor)
    }

    fn zc_context(&self, orient: Orientation, x: usize, y: usize) -> usize {
        let (h, v, d, _) = self.neighbor_counts(x, y);
        let hc = h.min(2);
        let vc = v.min(2);
        let dc = d.min(2);
        let n = match orient {
            Orientation::Ll | Orientation::Lh => zc_ll_lh_observed(hc, vc, dc),
            Orientation::Hl => zc_ll_lh_observed(vc, hc, dc),
            Orientation::Hh => match d {
                0 => (hc + vc).min(2),
                1 => 3 + (hc + vc).min(2),
                2 => {
                    if hc + vc == 0 {
                        6
                    } else {
                        7
                    }
                }
                _ => 8,
            },
        };
        CTX_ZC0 + n as usize
    }

    fn mag_context(&self, x: usize, y: usize) -> usize {
        let idx = self.index(x, y);
        if self.refined[idx] {
            CTX_MAG0 + 2
        } else {
            let (_, _, _, any) = self.neighbor_counts(x, y);
            if any { CTX_MAG0 + 1 } else { CTX_MAG0 }
        }
    }

    fn to_coefficients(&self) -> Vec<i32> {
        self.magnitude
            .iter()
            .enumerate()
            .map(|(index, &magnitude)| {
                let value = magnitude as i32;
                if self.negative[index] { -value } else { value }
            })
            .collect()
    }
}

fn zc_ll_lh_observed(h: u32, v: u32, d: u32) -> u32 {
    const MAP: [u32; 27] = [
        0, 4, 2, 3, 3, 3, 5, 5, 5, 6, 7, 7, 8, 8, 8, 8, 8, 8, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    ];
    let index = (h.min(2) as usize) * 9 + (v.min(2) as usize) * 3 + d.min(2) as usize;
    MAP[index]
}

struct RawBitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    current: u8,
    bits_left: u8,
    last_loaded_was_ff: bool,
}

impl<'a> RawBitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            current: 0,
            bits_left: 0,
            last_loaded_was_ff: false,
        }
    }

    fn load_byte(&mut self) -> Result<(), Error> {
        let byte = *self
            .data
            .get(self.byte_pos)
            .ok_or_else(|| j2k_error("truncated raw bypass segment"))?;
        self.byte_pos += 1;
        let valid_bits = if self.last_loaded_was_ff {
            if byte & 0x80 != 0 {
                return Err(j2k_error("raw bypass bit stuffing missing after 0xFF byte"));
            }
            7u8
        } else {
            8u8
        };
        self.current = byte;
        self.bits_left = valid_bits;
        self.last_loaded_was_ff = byte == 0xFF;
        Ok(())
    }

    fn bit(&mut self) -> Result<u8, Error> {
        if self.bits_left == 0 {
            self.load_byte()?;
        }
        self.bits_left -= 1;
        Ok((self.current >> self.bits_left) & 1)
    }
}

enum ActiveCoder<'a> {
    Mq(MqDecoder<'a>),
    Raw(RawBitReader<'a>),
}

impl ActiveCoder<'_> {
    fn decode_bit(&mut self, raw: bool, context: usize) -> Result<u8, Error> {
        match (raw, self) {
            (true, Self::Raw(reader)) => reader.bit(),
            (false, Self::Mq(mq)) => mq.decode(context),
            _ => Err(j2k_error("internal coding mode mismatch")),
        }
    }

    fn decode_uniform(&mut self) -> Result<u8, Error> {
        match self {
            Self::Mq(mq) => mq.decode(CTX_UNI),
            Self::Raw(_) => Err(j2k_error("internal MQ coder required")),
        }
    }
}

fn mark_significant(
    state: &mut CodeblockState,
    coder: &mut ActiveCoder<'_>,
    raw: bool,
    x: usize,
    y: usize,
    bp: u32,
) -> Result<(), Error> {
    let idx = state.index(x, y);
    state.sig[idx] = true;
    if raw {
        state.negative[idx] = coder.decode_bit(true, 0)? != 0;
    } else {
        let (context, xor) = state.sign_context(x, y);
        let bit = coder.decode_bit(false, context)?;
        state.negative[idx] = (bit ^ xor) != 0;
    }
    state.magnitude[idx] |= 1u32 << bp;
    Ok(())
}

fn sigprop_pass(
    state: &mut CodeblockState,
    coder: &mut ActiveCoder<'_>,
    raw: bool,
    bp: u32,
    orient: Orientation,
) -> Result<(), Error> {
    let width = state.width;
    let height = state.height;
    state.visited.fill(false);
    for y0 in (0..height).step_by(4) {
        for x in 0..width {
            for y in y0..(y0 + 4).min(height) {
                let idx = state.index(x, y);
                if state.sig[idx] {
                    continue;
                }
                let (_, _, _, any) = state.neighbor_counts(x, y);
                if !any {
                    continue;
                }
                state.visited[idx] = true;
                let context = state.zc_context(orient, x, y);
                let bit = coder.decode_bit(raw, context)?;
                if bit == 1 {
                    mark_significant(state, coder, raw, x, y, bp)?;
                }
            }
        }
    }
    Ok(())
}

fn magref_pass(
    state: &mut CodeblockState,
    coder: &mut ActiveCoder<'_>,
    raw: bool,
    bp: u32,
) -> Result<(), Error> {
    let width = state.width;
    let height = state.height;
    for y0 in (0..height).step_by(4) {
        for x in 0..width {
            for y in y0..(y0 + 4).min(height) {
                let idx = state.index(x, y);
                if !state.was_sig[idx] {
                    continue;
                }
                let context = state.mag_context(x, y);
                let bit = coder.decode_bit(raw, context)?;
                if bit == 1 {
                    state.magnitude[idx] |= 1u32 << bp;
                }
                state.refined[idx] = true;
            }
        }
    }
    Ok(())
}

fn cleanup_process_sample(
    state: &mut CodeblockState,
    coder: &mut ActiveCoder<'_>,
    bp: u32,
    orient: Orientation,
    x: usize,
    y: usize,
) -> Result<(), Error> {
    let idx = state.index(x, y);
    if state.sig[idx] || state.visited[idx] {
        return Ok(());
    }
    let context = state.zc_context(orient, x, y);
    let bit = coder.decode_bit(false, context)?;
    if bit == 1 {
        mark_significant(state, coder, false, x, y, bp)?;
    }
    Ok(())
}

fn cleanup_pass(
    state: &mut CodeblockState,
    coder: &mut ActiveCoder<'_>,
    bp: u32,
    orient: Orientation,
) -> Result<(), Error> {
    let width = state.width;
    let height = state.height;
    for y0 in (0..height).step_by(4) {
        let full_group = y0 + 4 <= height;
        for x in 0..width {
            let mut run_mode = full_group;
            if run_mode {
                for y in y0..y0 + 4 {
                    let idx = state.index(x, y);
                    if state.sig[idx] || state.visited[idx] {
                        run_mode = false;
                        break;
                    }
                    let (_, _, _, any) = state.neighbor_counts(x, y);
                    if any {
                        run_mode = false;
                        break;
                    }
                }
            }
            if run_mode {
                let aggregate = coder.decode_bit(false, CTX_AGG)?;
                if aggregate == 0 {
                    continue;
                }
                let high = coder.decode_uniform()?;
                let low = coder.decode_uniform()?;
                let first = usize::from((high << 1) | low);
                let first_y = y0 + first;
                let idx = state.index(x, first_y);
                state.sig[idx] = true;
                let (context, xor) = state.sign_context(x, first_y);
                let bit = coder.decode_bit(false, context)?;
                state.negative[idx] = (bit ^ xor) != 0;
                state.magnitude[idx] |= 1u32 << bp;
                for y in first_y + 1..y0 + 4 {
                    cleanup_process_sample(state, coder, bp, orient, x, y)?;
                }
            } else {
                for y in y0..(y0 + 4).min(height) {
                    cleanup_process_sample(state, coder, bp, orient, x, y)?;
                }
            }
        }
    }
    Ok(())
}

fn pass_is_raw(style: u8, pass_index: usize) -> bool {
    style & 0x01 != 0 && pass_index >= 10 && !pass_index.is_multiple_of(3)
}

fn decode_one_pass(
    state: &mut CodeblockState,
    coder: &mut ActiveCoder<'_>,
    raw: bool,
    pass_kind: u8,
    bp: u32,
    orient: Orientation,
    segmentation_symbol: bool,
) -> Result<(), Error> {
    match pass_kind {
        0 => sigprop_pass(state, coder, raw, bp, orient)?,
        1 => magref_pass(state, coder, raw, bp)?,
        2 => cleanup_pass(state, coder, bp, orient)?,
        _ => return Err(j2k_error("internal invalid coding pass kind")),
    }
    if segmentation_symbol && pass_kind == 2 {
        let bits = [
            coder.decode_uniform()?,
            coder.decode_uniform()?,
            coder.decode_uniform()?,
            coder.decode_uniform()?,
        ];
        if bits != [1, 0, 1, 0] {
            return Err(j2k_error("code-block segmentation symbol is invalid"));
        }
    }
    Ok(())
}

fn advance_pass(state: &mut CodeblockState, bp: &mut u32, pass_kind: &mut u8) -> Result<(), Error> {
    if *pass_kind == 2 {
        if *bp == 0 {
            return Err(j2k_error(
                "code-block pass count exceeds available bitplanes",
            ));
        }
        *bp -= 1;
        state.was_sig.copy_from_slice(&state.sig);
        state.visited.fill(false);
        *pass_kind = 0;
    } else if *pass_kind == 0 {
        *pass_kind = 1;
    } else {
        *pass_kind = 2;
    }
    Ok(())
}

pub(crate) fn decode_codeblock(
    band: &super::geometry::BandGeometry,
    codeblock: &CodeblockPacketState,
    style: u8,
) -> Result<Vec<i32>, Error> {
    let width = codeblock.width();
    let height = codeblock.height();
    let count = width
        .checked_mul(height)
        .ok_or_else(|| j2k_error("code-block sample count overflow"))?;
    if codeblock.data.is_empty() || codeblock.passes_received == 0 {
        return Ok(vec![0; count]);
    }
    if style & 0xC0 != 0 {
        return Err(j2k_unsupported(format!(
            "code-block style reserved bits 0x{:02X} are not supported",
            style & 0xC0
        )));
    }
    let bitplanes = band
        .numbps
        .checked_sub(codeblock.zero_bitplanes)
        .ok_or_else(|| j2k_error("code-block zero bitplanes exceed subband bitplanes"))?;
    if bitplanes == 0 {
        return Err(j2k_error("code-block has coded passes but zero bitplanes"));
    }
    if bitplanes > MAX_BITPLANES {
        return Err(j2k_error(format!(
            "code-block bitplane count {bitplanes} exceeds the supported limit of {MAX_BITPLANES}"
        )));
    }
    let total_passes = (3 * bitplanes).saturating_sub(2) as usize;
    if codeblock.passes_received > total_passes {
        return Err(j2k_error(
            "code-block has more coding passes than its bitplanes allow",
        ));
    }
    let mut state = CodeblockState::new(width, height);
    state.vertical_causal = style & 0x08 != 0;
    let lazy = style & 0x01 != 0;
    let reset_contexts = style & 0x02 != 0;
    let termination_all = style & 0x04 != 0;
    let segmentation_symbol = style & 0x20 != 0;
    let mut bp = bitplanes - 1;
    let mut pass_kind = 2u8; // cleanup
    let passes_received = codeblock.passes_received;
    let mut pass_index = 0usize;
    if !lazy && !termination_all {
        let mut coder = ActiveCoder::Mq(MqDecoder::new(&codeblock.data));
        while pass_index < passes_received {
            if reset_contexts && let ActiveCoder::Mq(mq) = &mut coder {
                mq.reset_contexts();
            }
            decode_one_pass(
                &mut state,
                &mut coder,
                false,
                pass_kind,
                bp,
                band.orientation,
                segmentation_symbol,
            )?;
            pass_index += 1;
            if pass_index < passes_received {
                advance_pass(&mut state, &mut bp, &mut pass_kind)?;
            }
        }
    } else {
        if codeblock.segment_lengths.len() != codeblock.segment_passes.len() {
            return Err(j2k_error(
                "code-block segment length and pass tables do not match",
            ));
        }
        let total_length = codeblock
            .segment_lengths
            .iter()
            .try_fold(0usize, |sum, &length| sum.checked_add(length))
            .ok_or_else(|| j2k_error("code-block segment length overflow"))?;
        if total_length != codeblock.data.len() {
            return Err(j2k_error(
                "code-block segment lengths do not match packet data",
            ));
        }
        let total_chunk_passes = codeblock
            .segment_passes
            .iter()
            .try_fold(0usize, |sum, &passes| sum.checked_add(passes))
            .ok_or_else(|| j2k_error("code-block segment pass count overflow"))?;
        if total_chunk_passes != passes_received {
            return Err(j2k_error(
                "code-block segment pass counts do not match packet passes",
            ));
        }
        let mut contexts = MqDecoder::initial_contexts();
        let mut offset = 0usize;
        let mut chunk_index = 0usize;
        while pass_index < passes_received {
            let capacity = if termination_all {
                1
            } else if pass_index < 10 {
                10 - pass_index
            } else if pass_index % 3 == 1 {
                2
            } else {
                1
            };
            let segment_passes = capacity.min(passes_received - pass_index);
            let segment_start = offset;
            let mut remaining = segment_passes;
            while remaining > 0 {
                let chunk_passes = *codeblock
                    .segment_passes
                    .get(chunk_index)
                    .ok_or_else(|| j2k_error("missing code-block segment pass count"))?;
                if chunk_passes == 0 || chunk_passes > remaining {
                    return Err(j2k_error(
                        "code-block segments cross a coding-segment boundary",
                    ));
                }
                let length = *codeblock
                    .segment_lengths
                    .get(chunk_index)
                    .ok_or_else(|| j2k_error("missing code-block segment length"))?;
                offset = offset
                    .checked_add(length)
                    .filter(|&end| end <= codeblock.data.len())
                    .ok_or_else(|| j2k_error("code-block segment extends past packet data"))?;
                remaining -= chunk_passes;
                chunk_index += 1;
            }
            let segment = codeblock
                .data
                .get(segment_start..offset)
                .ok_or_else(|| j2k_error("code-block segment slice out of range"))?;
            let raw = lazy && pass_is_raw(style, pass_index);
            for extra in 1..segment_passes {
                if lazy && pass_is_raw(style, pass_index + extra) != raw {
                    return Err(j2k_error(
                        "code-block segment mixes raw and MQ coding passes",
                    ));
                }
            }
            if raw {
                let mut coder = ActiveCoder::Raw(RawBitReader::new(segment));
                for _ in 0..segment_passes {
                    decode_one_pass(
                        &mut state,
                        &mut coder,
                        true,
                        pass_kind,
                        bp,
                        band.orientation,
                        segmentation_symbol,
                    )?;
                    pass_index += 1;
                    if pass_index < passes_received {
                        advance_pass(&mut state, &mut bp, &mut pass_kind)?;
                    }
                }
            } else {
                let initial = if reset_contexts {
                    MqDecoder::initial_contexts()
                } else {
                    contexts
                };
                let mut coder = ActiveCoder::Mq(MqDecoder::new_with_contexts(segment, initial));
                for _ in 0..segment_passes {
                    if reset_contexts && let ActiveCoder::Mq(mq) = &mut coder {
                        mq.reset_contexts();
                    }
                    decode_one_pass(
                        &mut state,
                        &mut coder,
                        false,
                        pass_kind,
                        bp,
                        band.orientation,
                        segmentation_symbol,
                    )?;
                    pass_index += 1;
                    if pass_index < passes_received {
                        advance_pass(&mut state, &mut bp, &mut pass_kind)?;
                    }
                }
                if let ActiveCoder::Mq(mq) = &coder {
                    contexts = mq.contexts;
                }
            }
        }
        if chunk_index != codeblock.segment_lengths.len()
            || offset != codeblock.data.len()
            || pass_index != passes_received
        {
            return Err(j2k_error(
                "code-block segments do not cover packet data and passes",
            ));
        }
    }
    if state
        .magnitude
        .iter()
        .any(|&magnitude| magnitude > MAX_COEFFICIENT_MAGNITUDE)
    {
        return Err(j2k_error(
            "code-block coefficient magnitude exceeds the supported range",
        ));
    }
    let mut coefficients = state.to_coefficients();
    if codeblock.passes_received < total_passes {
        for (index, value) in coefficients.iter_mut().enumerate() {
            if !state.sig[index] {
                continue;
            }
            let offset = match pass_kind {
                0 => {
                    if state.was_sig[index] {
                        1u32 << bp
                    } else if bp > 0 {
                        1u32 << (bp - 1)
                    } else {
                        0
                    }
                }
                1 | 2 if bp > 0 => 1u32 << (bp - 1),
                1 | 2 => 0,
                _ => 0,
            };
            if offset != 0 {
                let magnitude = value.unsigned_abs();
                let adjusted = (magnitude + offset) as i32;
                *value = if *value < 0 { -adjusted } else { adjusted };
            }
        }
    }
    if coefficients
        .iter()
        .any(|value| value.unsigned_abs() > MAX_COEFFICIENT_MAGNITUDE)
    {
        return Err(j2k_error(
            "reconstructed code-block coefficient exceeds the supported range",
        ));
    }
    Ok(coefficients)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dicom::jpeg2000::geometry::BandGeometry;
    use crate::dicom::jpeg2000::packet::CodeblockPacketState;

    const QE: [u16; 47] = [
        0x5601, 0x3401, 0x1801, 0x0AC1, 0x0521, 0x0221, 0x5601, 0x5401, 0x4801, 0x3801, 0x3001,
        0x2401, 0x1C01, 0x1601, 0x5601, 0x5401, 0x5101, 0x4801, 0x3801, 0x3401, 0x3001, 0x2801,
        0x2401, 0x2201, 0x1C01, 0x1801, 0x1601, 0x1401, 0x1201, 0x1101, 0x0AC1, 0x09C1, 0x08A1,
        0x0521, 0x0441, 0x02A1, 0x0221, 0x0141, 0x0111, 0x0085, 0x0049, 0x0025, 0x0015, 0x0009,
        0x0005, 0x0001, 0x5601,
    ];
    const NMPS: [u8; 47] = [
        1, 2, 3, 4, 5, 38, 7, 8, 9, 10, 11, 12, 13, 29, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 45,
        46,
    ];
    const NLPS: [u8; 47] = [
        1, 6, 9, 12, 29, 33, 6, 14, 14, 14, 17, 18, 20, 21, 14, 14, 15, 16, 17, 18, 19, 19, 20,
        21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42,
        43, 46,
    ];
    const SWITCH: [bool; 47] = [
        true, false, false, false, false, false, true, false, false, false, false, false, false,
        false, true, false, false, false, false, false, false, false, false, false, false, false,
        false, false, false, false, false, false, false, false, false, false, false, false, false,
        false, false, false, false, false, false, false, false,
    ];

    #[derive(Clone, Copy)]
    struct EncCtx {
        index: u8,
        mps: u8,
    }

    fn initial_contexts() -> [EncCtx; 19] {
        let mut contexts = [EncCtx {
            index: 0,
            mps: 0,
        }; 19];
        contexts[0].index = 4;
        contexts[17].index = 3;
        contexts[18].index = 46;
        contexts
    }

    struct MqEncoder {
        a: u32,
        c: u32,
        ct: u32,
        buf: Vec<u8>,
        bp: usize,
        contexts: [EncCtx; 19],
    }

    impl MqEncoder {
        fn new(contexts: [EncCtx; 19]) -> Self {
            Self {
                a: 0x8000,
                c: 0,
                ct: 12,
                buf: vec![0],
                bp: 0,
                contexts,
            }
        }

        fn reset_contexts(&mut self) {
            self.contexts = initial_contexts();
        }

        fn byteout(&mut self) {
            if self.buf[self.bp] == 0xFF {
                self.bp += 1;
                self.buf.push((self.c >> 20) as u8);
                self.c &= 0xFFFFF;
                self.ct = 7;
            } else if self.c & 0x800_0000 == 0 {
                self.bp += 1;
                self.buf.push((self.c >> 19) as u8);
                self.c &= 0x7FFFF;
                self.ct = 8;
            } else {
                self.buf[self.bp] = self.buf[self.bp].wrapping_add(1);
                if self.buf[self.bp] == 0xFF {
                    self.c &= 0x7FF_FFFF;
                    self.bp += 1;
                    self.buf.push((self.c >> 20) as u8);
                    self.c &= 0xFFFFF;
                    self.ct = 7;
                } else {
                    self.bp += 1;
                    self.buf.push((self.c >> 19) as u8);
                    self.c &= 0x7FFFF;
                    self.ct = 8;
                }
            }
        }

        fn renorm(&mut self) {
            loop {
                self.a <<= 1;
                self.c <<= 1;
                self.ct -= 1;
                if self.ct == 0 {
                    self.byteout();
                }
                if self.a & 0x8000 != 0 {
                    break;
                }
            }
        }

        fn encode(&mut self, context: usize, d: u8) {
            let ctx = &mut self.contexts[context];
            let idx = usize::from(ctx.index);
            let qeval = u32::from(QE[idx]);
            let temp = self.a - qeval;
            if d == ctx.mps {
                if temp & 0x8000 == 0 {
                    if temp < qeval {
                        self.a = qeval;
                    } else {
                        self.c = self.c.wrapping_add(qeval);
                        self.a = temp;
                    }
                    ctx.index = NMPS[idx];
                    self.renorm();
                } else {
                    self.c = self.c.wrapping_add(qeval);
                    self.a = temp;
                }
            } else {
                if temp < qeval {
                    self.c = self.c.wrapping_add(qeval);
                    self.a = temp;
                } else {
                    self.a = qeval;
                }
                if SWITCH[idx] {
                    ctx.mps ^= 1;
                }
                ctx.index = NLPS[idx];
                self.renorm();
            }
        }

        fn setbits(&mut self) {
            let tempc = self.c.wrapping_add(self.a);
            self.c |= 0xFFFF;
            if self.c >= tempc {
                self.c = self.c.wrapping_sub(0x8000);
            }
        }

        fn flush(mut self) -> (Vec<u8>, [EncCtx; 19]) {
            self.setbits();
            self.c <<= self.ct;
            self.byteout();
            self.c <<= self.ct;
            self.byteout();
            let end = if self.buf[self.bp] != 0xFF {
                self.bp + 1
            } else {
                self.bp
            };
            (self.buf[1..end].to_vec(), self.contexts)
        }
    }

    struct RawWriter {
        bytes: Vec<u8>,
        current: u8,
        bit_pos: i8,
    }

    impl RawWriter {
        fn new() -> Self {
            Self {
                bytes: Vec::new(),
                current: 0,
                bit_pos: -1,
            }
        }

        fn write_bit(&mut self, bit: u8) {
            if self.bit_pos < 0 {
                self.current = 0;
                self.bit_pos = if self.bytes.last().copied() == Some(0xFF) {
                    6
                } else {
                    7
                };
            }
            if bit != 0 {
                self.current |= 1 << self.bit_pos;
            }
            self.bit_pos -= 1;
            if self.bit_pos < 0 {
                self.bytes.push(self.current);
            }
        }

        fn flush(mut self) -> Vec<u8> {
            if self.bit_pos >= 0 {
                self.bytes.push(self.current);
                self.bit_pos = -1;
            }
            self.bytes
        }
    }

    enum EncCoder {
        Mq(MqEncoder),
        Raw(RawWriter),
    }

    #[derive(Clone)]
    struct TargetState {
        state: CodeblockState,
        mag: Vec<u32>,
        neg: Vec<bool>,
    }

    impl TargetState {
        fn new(width: usize, height: usize, values: &[i32], vertical_causal: bool) -> Self {
            let mag: Vec<u32> = values.iter().map(|value| value.unsigned_abs()).collect();
            let neg: Vec<bool> = values.iter().map(|value| *value < 0).collect();
            let mut state = CodeblockState::new(width, height);
            state.vertical_causal = vertical_causal;
            Self { state, mag, neg }
        }
    }

    fn target_sig_at(target: &TargetState, idx: usize, bp: u32) -> bool {
        (target.mag[idx] >> bp) & 1 != 0
    }

    fn enc_sign(
        target: &mut TargetState,
        coder: &mut EncCoder,
        raw: bool,
        x: usize,
        y: usize,
        bp: u32,
    ) {
        let idx = target.state.index(x, y);
        target.state.sig[idx] = true;
        if raw {
            let bit = u8::from(target.neg[idx]);
            if let EncCoder::Raw(writer) = coder {
                writer.write_bit(bit);
            }
        } else {
            let (context, xor) = target.state.sign_context(x, y);
            let bit = u8::from(target.neg[idx]) ^ xor;
            if let EncCoder::Mq(encoder) = coder {
                encoder.encode(context, bit);
            }
        }
        target.state.negative[idx] = target.neg[idx];
        target.state.magnitude[idx] |= 1 << bp;
    }

    fn enc_sigprop(target: &mut TargetState, coder: &mut EncCoder, raw: bool, bp: u32) {
        let width = target.state.width;
        let height = target.state.height;
        let orient = Orientation::Ll;
        target.state.visited.fill(false);
        for y0 in (0..height).step_by(4) {
            for x in 0..width {
                for y in y0..(y0 + 4).min(height) {
                    let idx = target.state.index(x, y);
                    if target.state.sig[idx] {
                        continue;
                    }
                    let (_, _, _, any) = target.state.neighbor_counts(x, y);
                    if !any {
                        continue;
                    }
                    target.state.visited[idx] = true;
                    let bit = u8::from(target_sig_at(target, idx, bp));
                    let context = target.state.zc_context(orient, x, y);
                    if raw {
                        if let EncCoder::Raw(writer) = coder {
                            writer.write_bit(bit);
                        }
                    } else if let EncCoder::Mq(encoder) = coder {
                        encoder.encode(context, bit);
                    }
                    if bit != 0 {
                        enc_sign(target, coder, raw, x, y, bp);
                    }
                }
            }
        }
    }

    fn enc_magref(target: &mut TargetState, coder: &mut EncCoder, raw: bool, bp: u32) {
        let width = target.state.width;
        let height = target.state.height;
        for y0 in (0..height).step_by(4) {
            for x in 0..width {
                for y in y0..(y0 + 4).min(height) {
                    let idx = target.state.index(x, y);
                    if !target.state.was_sig[idx] {
                        continue;
                    }
                    let bit = ((target.mag[idx] >> bp) & 1) as u8;
                    if raw {
                        if let EncCoder::Raw(writer) = coder {
                            writer.write_bit(bit);
                        }
                    } else {
                        let context = target.state.mag_context(x, y);
                        if let EncCoder::Mq(encoder) = coder {
                            encoder.encode(context, bit);
                        }
                    }
                    target.state.refined[idx] = true;
                }
            }
        }
    }

    fn enc_cleanup_sample(target: &mut TargetState, coder: &mut EncCoder, bp: u32, x: usize, y: usize) {
        let idx = target.state.index(x, y);
        if target.state.sig[idx] || target.state.visited[idx] {
            return;
        }
        let bit = u8::from(target_sig_at(target, idx, bp));
        let context = target.state.zc_context(Orientation::Ll, x, y);
        if let EncCoder::Mq(encoder) = coder {
            encoder.encode(context, bit);
        }
        if bit != 0 {
            enc_sign(target, coder, false, x, y, bp);
        }
    }

    fn enc_cleanup(target: &mut TargetState, coder: &mut EncCoder, bp: u32) {
        let width = target.state.width;
        let height = target.state.height;
        for y0 in (0..height).step_by(4) {
            let full_group = y0 + 4 <= height;
            for x in 0..width {
                let mut run_mode = full_group;
                if run_mode {
                    for y in y0..y0 + 4 {
                        let idx = target.state.index(x, y);
                        if target.state.sig[idx] || target.state.visited[idx] {
                            run_mode = false;
                            break;
                        }
                        let (_, _, _, any) = target.state.neighbor_counts(x, y);
                        if any {
                            run_mode = false;
                            break;
                        }
                    }
                }
                if run_mode {
                    let first = (y0..y0 + 4).find(|&y| {
                        let idx = target.state.index(x, y);
                        target_sig_at(target, idx, bp)
                    });
                    match first {
                        None => {
                            if let EncCoder::Mq(encoder) = coder {
                                encoder.encode(CTX_AGG, 0);
                            }
                        }
                        Some(first_y) => {
                            if let EncCoder::Mq(encoder) = coder {
                                encoder.encode(CTX_AGG, 1);
                                encoder.encode(CTX_UNI, ((first_y - y0) >> 1) as u8);
                                encoder.encode(CTX_UNI, ((first_y - y0) & 1) as u8);
                            }
                            let idx = target.state.index(x, first_y);
                            target.state.sig[idx] = true;
                            let (context, xor) = target.state.sign_context(x, first_y);
                            let bit = u8::from(target.neg[idx]) ^ xor;
                            if let EncCoder::Mq(encoder) = coder {
                                encoder.encode(context, bit);
                            }
                            target.state.negative[idx] = target.neg[idx];
                            target.state.magnitude[idx] |= 1 << bp;
                            for y in first_y + 1..y0 + 4 {
                                enc_cleanup_sample(target, coder, bp, x, y);
                            }
                        }
                    }
                } else {
                    for y in y0..(y0 + 4).min(height) {
                        enc_cleanup_sample(target, coder, bp, x, y);
                    }
                }
            }
        }
    }

    fn encode_pass(
        target: &mut TargetState,
        coder: &mut EncCoder,
        raw: bool,
        pass_kind: u8,
        bp: u32,
        segsym: bool,
    ) {
        match pass_kind {
            0 => enc_sigprop(target, coder, raw, bp),
            1 => enc_magref(target, coder, raw, bp),
            2 => enc_cleanup(target, coder, bp),
            _ => unreachable!(),
        }
        if segsym && pass_kind == 2 {
            if let EncCoder::Mq(encoder) = coder {
                for bit in [1u8, 0, 1, 0] {
                    encoder.encode(CTX_UNI, bit);
                }
            }
        }
    }

    struct EncodedBlock {
        data: Vec<u8>,
        segment_lengths: Vec<usize>,
        segment_passes: Vec<usize>,
        passes: usize,
    }

    fn encode_codeblock(
        width: usize,
        height: usize,
        values: &[i32],
        bitplanes: u32,
        style: u8,
    ) -> EncodedBlock {
        let total_passes = (3 * bitplanes).saturating_sub(2) as usize;
        let lazy = style & 0x01 != 0;
        let reset = style & 0x02 != 0;
        let termall = style & 0x04 != 0;
        let segsym = style & 0x20 != 0;
        let vertical_causal = style & 0x08 != 0;
        let mut target = TargetState::new(width, height, values, vertical_causal);
        let mut data = Vec::new();
        let mut segment_lengths = Vec::new();
        let mut segment_passes = Vec::new();
        let mut contexts = initial_contexts();
        let mut pass_index = 0usize;
        let mut bp = bitplanes - 1;
        let mut pass_kind = 2u8;
        while pass_index < total_passes {
            let passes = if termall {
                1
            } else if !lazy {
                total_passes - pass_index
            } else if pass_index < 10 {
                (10 - pass_index).min(total_passes - pass_index)
            } else if pass_index % 3 == 1 {
                2
            } else {
                1
            };
            let raw = lazy && pass_is_raw(style, pass_index);
            let bytes = if raw {
                let mut coder = EncCoder::Raw(RawWriter::new());
                for _ in 0..passes {
                    encode_pass(&mut target, &mut coder, true, pass_kind, bp, segsym);
                    pass_index += 1;
                    if pass_index < total_passes {
                        if pass_kind == 2 {
                            bp -= 1;
                            target.state.was_sig.copy_from_slice(&target.state.sig);
                            target.state.visited.fill(false);
                            pass_kind = 0;
                        } else if pass_kind == 0 {
                            pass_kind = 1;
                        } else {
                            pass_kind = 2;
                        }
                    }
                }
                match coder {
                    EncCoder::Raw(writer) => writer.flush(),
                    EncCoder::Mq(_) => unreachable!(),
                }
            } else {
                let mut coder = EncCoder::Mq(MqEncoder::new(contexts));
                for _ in 0..passes {
                    if reset {
                        if let EncCoder::Mq(encoder) = &mut coder {
                            encoder.reset_contexts();
                        }
                    }
                    encode_pass(&mut target, &mut coder, false, pass_kind, bp, segsym);
                    pass_index += 1;
                    if pass_index < total_passes {
                        if pass_kind == 2 {
                            bp -= 1;
                            target.state.was_sig.copy_from_slice(&target.state.sig);
                            target.state.visited.fill(false);
                            pass_kind = 0;
                        } else if pass_kind == 0 {
                            pass_kind = 1;
                        } else {
                            pass_kind = 2;
                        }
                    }
                }
                match coder {
                    EncCoder::Mq(encoder) => {
                        let (bytes, next) = encoder.flush();
                        contexts = next;
                        bytes
                    }
                    EncCoder::Raw(_) => unreachable!(),
                }
            };
            segment_lengths.push(bytes.len());
            segment_passes.push(passes);
            data.extend_from_slice(&bytes);
        }
        EncodedBlock {
            data,
            segment_lengths,
            segment_passes,
            passes: total_passes,
        }
    }

    fn decode_encoding(
        encoded: &EncodedBlock,
        width: usize,
        height: usize,
        style: u8,
        bitplanes: u32,
    ) -> Vec<i32> {
        let band = BandGeometry {
            orientation: Orientation::Ll,
            x0: 0,
            y0: 0,
            x1: width as i32,
            y1: height as i32,
            cbw: width as i32,
            cbh: height as i32,
            quant_exp: 0,
            quant_mant: 0,
            numbps: bitplanes,
        };
        let codeblock = CodeblockPacketState {
            x0: 0,
            y0: 0,
            x1: width as i32,
            y1: height as i32,
            band_index: 0,
            included: true,
            zero_bitplanes: 0,
            lblock: 0,
            passes_received: encoded.passes,
            total_passes: encoded.passes,
            data: encoded.data.clone(),
            segment_lengths: encoded.segment_lengths.clone(),
            segment_passes: encoded.segment_passes.clone(),
        };
        decode_codeblock(&band, &codeblock, style).expect("decode encoded block")
    }

    fn sample_values(width: usize, height: usize, seed: u32, bitplanes: u32) -> Vec<i32> {
        let mask = (1i32 << bitplanes) - 1;
        let mut values = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let raw = ((x * 13 + y * 7 + seed as usize * 11) as i32) & mask;
                let signed = if (x + y + seed as usize) % 3 == 0 {
                    -raw
                } else {
                    raw
                };
                values.push(signed);
            }
        }
        values
    }

    #[test]
    fn codeblock_styles_roundtrip_with_reference_encoder() {
        for style in [
            0u8, 1, 2, 3, 4, 5, 8, 9, 11, 13, 15, 16, 17, 25, 32, 33, 47, 63,
        ] {
            for seed in 0..20u32 {
                let (width, height) = match seed % 3 {
                    0 => (4, 4),
                    1 => (5, 7),
                    _ => (8, 8),
                };
                for bitplanes in 5..=8u32 {
                    let values = sample_values(width, height, seed, bitplanes);
                    let encoded = encode_codeblock(width, height, &values, bitplanes, style);
                    let decoded =
                        decode_encoding(&encoded, width, height, style, bitplanes);
                    assert_eq!(
                        decoded, values,
                        "style={style} seed={seed} size={width}x{height} bp={bitplanes}"
                    );
                }
            }
        }
    }

    #[test]
    fn mq_encoder_roundtrips_with_decoder() {
        let bits = [1u8, 0, 1, 1, 0, 0, 1, 0, 1, 0, 1, 1, 1, 0, 0, 1, 0, 1];
        for split in 0..bits.len() {
            let mut encoder = MqEncoder::new(initial_contexts());
            for &bit in &bits[..split.max(1).min(bits.len())] {
                encoder.encode(0, bit);
            }
            let (bytes, _) = encoder.flush();
            let mut decoder = crate::dicom::jpeg2000::mq::MqDecoder::new(&bytes);
            for (index, &bit) in bits[..split.max(1).min(bits.len())].iter().enumerate() {
                let got = decoder.decode(0).expect("decode");
                assert_eq!(got, bit, "split {split} bit {index} bytes {bytes:?}");
            }
        }
    }
}
