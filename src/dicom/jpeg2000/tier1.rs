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
