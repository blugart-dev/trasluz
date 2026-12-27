//! ITU-T T.87 JPEG-LS decoding for DICOM transfer syntaxes
//! 1.2.840.10008.1.2.4.80 (lossless) and .81 (near-lossless).
//!
//! Supported: grayscale, and three full components in separate scans or
//! interleaved by line or by sample, precision 2..=16 bits, LOCO-I regular and
//! run modes, default and LSE type-1 coding parameters, NEAR
//! near-lossless error bounds, and encapsulated frames with or without a
//! Basic Offset Table.

use std::fmt::Display;

use super::JpegInfo;
use super::stream::{Family, MARKER_DRI, MARKER_EOI, MARKER_SOI, MARKER_SOS};
use crate::dicom::rle::decode_sample;
use crate::error::Error;

mod bits;
mod headers;
mod state;

use bits::{BitReader, decode_golomb};
use headers::{FrameHeader, Interleave, ScanHeader, parse_lse, parse_sof55, parse_sos};
use state::{JlsState, LseParameters, mid_pred, quantize};

const MARKER_SOF55: u8 = 0xF7;
const MARKER_LSE: u8 = 0xF8;

const LOG2_RUN: [u8; 32] = [
    0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 9, 10, 11, 12, 13,
    14, 15,
];

fn jls_error(message: impl Display) -> Error {
    Family::Ls.damaged(message)
}

fn jls_unsupported(message: impl Display) -> Error {
    Family::Ls.unsupported(message)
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

/// Samples around the one to be decoded: before it, above, above and before,
/// above and after. The names are those of the standard.
#[derive(Clone, Copy)]
struct Neighbours {
    ra: i32,
    rb: i32,
    rc: i32,
    rd: i32,
}

impl Neighbours {
    /// `corner` is the first sample two rows above.
    fn at(x: usize, current_row: &[i32], previous_row: &[i32], corner: i32) -> Self {
        let rb = previous_row[x];
        let (ra, rc) = if x > 0 {
            (current_row[x - 1], previous_row[x - 1])
        } else {
            (rb, corner)
        };
        Self {
            ra,
            rb,
            rc,
            rd: previous_row.get(x + 1).copied().unwrap_or(rb),
        }
    }

    /// Zero if everything around is the same, within the error allowed.
    fn context(self, state: &JlsState) -> i32 {
        let quantize = |difference| quantize(state.thresholds, state.near, difference);
        quantize(self.rd - self.rb) * 81
            + quantize(self.rb - self.rc) * 9
            + quantize(self.rc - self.ra)
    }
}

fn decode_regular_sample(
    state: &mut JlsState,
    bits: &mut BitReader<'_>,
    around: Neighbours,
    context: i32,
) -> Result<i32, Error> {
    let Neighbours { ra, rb, rc, .. } = around;
    let base_prediction = mid_pred(ra, ra + rb - rc, rb);
    let q = context.unsigned_abs() as usize;
    let sign = if context < 0 { -1 } else { 1 };
    let prediction = (base_prediction + sign * state.c[q]).clamp(0, state.maxval);
    let error = decode_regular(bits, state, q)?;
    Ok(apply_near_and_level(
        i64::from(prediction) + i64::from(sign) * error,
        state,
    ))
}

/// Pixels of a run that starts with `left` pixels to the end of the line. If
/// they are fewer than `left`, the run ends with a different pixel.
fn decode_run(state: &mut JlsState, bits: &mut BitReader<'_>, left: usize) -> Result<usize, Error> {
    let mut run = 0usize;
    while bits.get_bit()? == 1 {
        let chunk = 1usize << LOG2_RUN[state.run_index];
        if run + chunk > left {
            return Ok(left);
        }
        run += chunk;
        if state.run_index < 31 {
            state.run_index += 1;
        }
        if run == left {
            return Ok(left);
        }
    }
    run += bits.get_bits(u32::from(LOG2_RUN[state.run_index]))? as usize;
    if run >= left {
        return Err(jls_error(
            "JPEG-LS run mode aborted run reaches end of line",
        ));
    }
    Ok(run)
}

/// The sample that ends a run of `ra` below `rb`.
fn decode_interruption(
    state: &mut JlsState,
    bits: &mut BitReader<'_>,
    ra: i32,
    rb: i32,
    ri_type: usize,
) -> Result<i32, Error> {
    let limit_add = i32::from(LOG2_RUN[state.run_index]);
    let error = decode_runterm(bits, state, ri_type, limit_add)?;
    let prediction = if ri_type == 1 {
        i64::from(ra) + error
    } else if rb < ra {
        i64::from(rb) - error
    } else {
        i64::from(rb) + error
    };
    Ok(apply_near_and_level(prediction, state))
}

fn decode_line(
    state: &mut JlsState,
    bits: &mut BitReader<'_>,
    previous_row: &[i32],
    current_row: &mut [i32],
    corner: i32,
) -> Result<(), Error> {
    let width = current_row.len();
    let mut x = 0usize;
    while x < width {
        let around = Neighbours::at(x, current_row, previous_row, corner);
        let context = around.context(state);
        if context != 0 {
            current_row[x] = decode_regular_sample(state, bits, around, context)?;
            x += 1;
            continue;
        }
        let ra = around.ra;
        let run = decode_run(state, bits, width - x)?;
        current_row[x..x + run].fill(ra);
        x += run;
        if x < width {
            let rb = previous_row[x];
            let ri_type = usize::from((ra - rb).abs() <= state.near);
            current_row[x] = decode_interruption(state, bits, ra, rb, ri_type)?;
            state.run_index = state.run_index.saturating_sub(1);
            x += 1;
        }
    }
    Ok(())
}

/// A line of several components whose samples come by turns. They have their
/// runs together, and share the contexts.
fn decode_line_by_sample(
    state: &mut JlsState,
    bits: &mut BitReader<'_>,
    rows: &mut [ComponentRows],
) -> Result<(), Error> {
    let width = rows[0].current.len();
    let mut around = Vec::with_capacity(rows.len());
    let mut x = 0usize;
    while x < width {
        around.clear();
        around.extend(rows.iter().map(|row| {
            let around = Neighbours::at(x, &row.current, &row.previous, row.corner);
            (around, around.context(state))
        }));
        if around.iter().any(|&(_, context)| context != 0) {
            for (row, &(around, context)) in rows.iter_mut().zip(&around) {
                row.current[x] = decode_regular_sample(state, bits, around, context)?;
            }
            x += 1;
            continue;
        }
        let run = decode_run(state, bits, width - x)?;
        for (row, (around, _)) in rows.iter_mut().zip(&around) {
            row.current[x..x + run].fill(around.ra);
        }
        x += run;
        if x < width {
            for (row, (around, _)) in rows.iter_mut().zip(&around) {
                let rb = row.previous[x];
                row.current[x] = decode_interruption(state, bits, around.ra, rb, 0)?;
            }
            state.run_index = state.run_index.saturating_sub(1);
            x += 1;
        }
    }
    Ok(())
}

/// What a component keeps from one line to the next.
struct ComponentRows {
    previous: Vec<i32>,
    current: Vec<i32>,
    corner: i32,
    run_index: usize,
}

/// Decodes a scan into its places of `output`, which has the samples of each
/// pixel together, and returns where the marker after it is.
fn decode_scan(
    data: &[u8],
    start: usize,
    frame: &FrameHeader,
    scan: &ScanHeader,
    parameters: LseParameters,
    info: &JpegInfo,
    output: &mut [i32],
) -> Result<usize, Error> {
    let mut state = JlsState::new(frame.precision, scan.near, parameters)?;
    let count = frame.component_ids.len();
    let mut rows: Vec<ComponentRows> = scan
        .components
        .iter()
        .map(|_| ComponentRows {
            previous: vec![0; frame.width],
            current: vec![0; frame.width],
            corner: 0,
            run_index: 0,
        })
        .collect();
    let mut bits = BitReader::new(data, start);
    let output_bits = info.bits_stored.max(u16::from(frame.precision));
    for pixels in output.chunks_exact_mut(frame.width * count) {
        if scan.interleave == Interleave::Sample {
            decode_line_by_sample(&mut state, &mut bits, &mut rows)?;
        } else {
            for row in &mut rows {
                state.run_index = row.run_index;
                decode_line(
                    &mut state,
                    &mut bits,
                    &row.previous,
                    &mut row.current,
                    row.corner,
                )?;
                row.run_index = state.run_index;
            }
        }
        for (row, &index) in rows.iter_mut().zip(&scan.components) {
            for (pixel, &value) in pixels.chunks_exact_mut(count).zip(&row.current) {
                pixel[index] = decode_sample(value as u32, output_bits, info.signed);
            }
            row.corner = row.previous[0];
            std::mem::swap(&mut row.previous, &mut row.current);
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
    let first_marker = Family::Ls.read_marker(data, &mut pos)?;
    if first_marker != MARKER_SOI {
        return Err(jls_error(format!(
            "expected SOI (FFD8) at start of JPEG-LS frame, found marker FF{first_marker:02X}"
        )));
    }
    let mut frame: Option<FrameHeader> = None;
    let mut parameters = LseParameters::default();
    let mut output: Vec<i32> = Vec::new();
    let mut seen: Vec<usize> = Vec::new();

    loop {
        let marker = Family::Ls.read_marker(data, &mut pos)?;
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
                let payload = Family::Ls.read_segment(data, &mut pos, marker)?;
                // Of HP, for RGB images: the samples are not those of the
                // image but differences between its colours.
                if marker == 0xE8
                    && let [b'm', b'r', b'f', b'x', transform, ..] = payload
                    && *transform != 0
                {
                    return Err(jls_unsupported(format!(
                        "JPEG-LS color transform {transform} is not supported"
                    )));
                }
            }
            MARKER_SOF55 => {
                if frame.is_some() {
                    return Err(jls_error("duplicate SOF55 frame header"));
                }
                let payload = Family::Ls.read_segment(data, &mut pos, marker)?;
                let header = parse_sof55(payload, info)?;
                if decode_samples {
                    output = vec![0; header.width * header.height * header.component_ids.len()];
                }
                frame = Some(header);
            }
            MARKER_LSE => {
                let payload = Family::Ls.read_segment(data, &mut pos, marker)?;
                parse_lse(payload, &mut parameters)?;
            }
            MARKER_DRI => {
                let payload = Family::Ls.read_segment(data, &mut pos, marker)?;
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
                let payload = Family::Ls.read_segment(data, &mut pos, marker)?;
                let scan = parse_sos(payload, frame_header, info)?;
                // Validate coding parameters in metadata-only mode too.
                let _ = JlsState::new(frame_header.precision, scan.near, parameters)?;
                for &index in &scan.components {
                    if seen.contains(&index) {
                        return Err(jls_error("a component is in two scans"));
                    }
                    seen.push(index);
                }
                pos = if decode_samples {
                    decode_scan(
                        data,
                        pos,
                        frame_header,
                        &scan,
                        parameters,
                        info,
                        &mut output,
                    )?
                } else {
                    Family::Ls.skip_scan(data, pos)?
                };
                if seen.len() < frame_header.component_ids.len() {
                    continue;
                }
                let marker = Family::Ls.read_marker(data, &mut pos)?;
                if marker != MARKER_EOI {
                    return Err(jls_error(format!(
                        "expected EOI (FFD9) after JPEG-LS scan, found marker FF{marker:02X}"
                    )));
                }
                return Ok((output, pos));
            }
            other => {
                return Err(jls_unsupported(format!(
                    "unsupported JPEG-LS marker FF{other:02X}"
                )));
            }
        }
    }
}
