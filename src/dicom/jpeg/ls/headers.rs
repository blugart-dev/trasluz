//! What the segments of a JPEG-LS stream say.

use super::super::{JpegInfo, JpegProcess};
use super::state::LseParameters;
use super::{jls_error, jls_unsupported};
use crate::error::Error;

pub(super) struct FrameHeader {
    pub(super) precision: u8,
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) component_ids: Vec<u8>,
}

pub(super) fn parse_sof55(payload: &[u8], info: &JpegInfo) -> Result<FrameHeader, Error> {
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
    if components != info.samples_per_pixel {
        return Err(jls_unsupported(format!(
            "a JPEG-LS stream with {components} color component(s) in an image with SamplesPerPixel={} is not supported",
            info.samples_per_pixel
        )));
    }
    let mut component_ids: Vec<u8> = Vec::with_capacity(components);
    for &[id, sampling, table] in payload[6..].as_chunks::<3>().0 {
        if sampling != 0x11 {
            return Err(jls_unsupported(format!(
                "JPEG-LS component sampling {}x{} is not supported; only 1x1 sampling is",
                sampling >> 4,
                sampling & 0x0F
            )));
        }
        if table > 3 {
            return Err(jls_error(format!(
                "invalid JPEG-LS component mapping table selector {table}"
            )));
        }
        if component_ids.contains(&id) {
            return Err(jls_error(format!("component {id} is declared twice")));
        }
        component_ids.push(id);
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
        component_ids,
    })
}

pub(super) fn parse_lse(payload: &[u8], parameters: &mut LseParameters) -> Result<(), Error> {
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
                "JPEG-LS palette/mapping tables (LSE type 2/3) are not supported",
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Interleave {
    /// One component per scan.
    None,
    /// A line of each component by turns.
    Line,
    /// A sample of each component by turns.
    Sample,
}

pub(super) struct ScanHeader {
    /// Positions of the components in the frame header.
    pub(super) components: Vec<usize>,
    pub(super) near: u8,
    pub(super) interleave: Interleave,
}

pub(super) fn parse_sos(
    payload: &[u8],
    frame: &FrameHeader,
    info: &JpegInfo,
) -> Result<ScanHeader, Error> {
    let Some(&count) = payload.first() else {
        return Err(jls_error("truncated JPEG-LS SOS scan header"));
    };
    let count = usize::from(count);
    let total = frame.component_ids.len();
    if count == 0 {
        return Err(jls_error("SOS scan header declares zero components"));
    }
    if count != 1 && count != total {
        return Err(jls_unsupported(format!(
            "a JPEG-LS scan of {count} color components in a frame of {total} is not supported"
        )));
    }
    if payload.len() != 4 + 2 * count {
        return Err(jls_error(format!(
            "invalid JPEG-LS SOS segment length {}: expected {} payload bytes for {count} component(s)",
            payload.len(),
            4 + 2 * count
        )));
    }
    let (selectors, parameters) = payload[1..].split_at(2 * count);
    let mut components: Vec<usize> = Vec::with_capacity(count);
    for &[id, table] in selectors.as_chunks::<2>().0 {
        let Some(index) = frame.component_ids.iter().position(|&other| other == id) else {
            return Err(jls_error(format!(
                "SOS component selector {id} does not match any SOF55 component"
            )));
        };
        if components.contains(&index) {
            return Err(jls_error(format!("SOS selects component {id} twice")));
        }
        if table != 0 {
            return Err(jls_unsupported(
                "JPEG-LS mapping table selectors in SOS are not supported",
            ));
        }
        components.push(index);
    }
    let near = parameters[0];
    if near != 0 && info.process != JpegProcess::LsNear {
        return Err(jls_error(format!(
            "JPEG-LS lossless transfer syntax requires NEAR=0, found NEAR={near}"
        )));
    }
    let interleave = match (parameters[1], count) {
        (0, 1) => Interleave::None,
        (1, 2..) => Interleave::Line,
        (2, 2..) => Interleave::Sample,
        (mode, _) => {
            return Err(jls_unsupported(format!(
                "JPEG-LS interleaving mode ILV={mode} in a scan of {count} component(s) is not supported"
            )));
        }
    };
    if parameters[2] != 0 {
        return Err(jls_unsupported(
            "JPEG-LS point transform/successive approximation in SOS is not supported",
        ));
    }
    Ok(ScanHeader {
        components,
        near,
        interleave,
    })
}
