//! What the segments of a DCT stream say.

use super::super::{JpegInfo, JpegProcess};
use super::{MARKER_SOF1, jpeg_error, jpeg_unsupported};
use crate::error::Error;

pub(super) const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

pub(super) struct Component {
    pub(super) id: u8,
    /// Blocks per MCU, across and down.
    pub(super) sampling: (usize, usize),
    pub(super) quant_id: usize,
}

pub(super) struct FrameHeader {
    pub(super) precision: u8,
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) components: Vec<Component>,
    /// The largest sampling of all components.
    pub(super) max_sampling: (usize, usize),
}

impl FrameHeader {
    /// Samples of a component, across and down.
    pub(super) fn size(&self, component: &Component) -> (usize, usize) {
        let (h_max, v_max) = self.max_sampling;
        let (h, v) = component.sampling;
        (
            (self.width * h).div_ceil(h_max),
            (self.height * v).div_ceil(v_max),
        )
    }

    /// MCUs of the frame, across and down, if all components are together.
    pub(super) fn mcus(&self) -> (usize, usize) {
        let (h_max, v_max) = self.max_sampling;
        (
            self.width.div_ceil(8 * h_max),
            self.height.div_ceil(8 * v_max),
        )
    }
}

pub(super) struct ScanComponent {
    /// Position in the frame header.
    pub(super) index: usize,
    pub(super) dc_table: usize,
    pub(super) ac_table: usize,
}

pub(super) fn parse_sof(payload: &[u8], marker: u8, info: &JpegInfo) -> Result<FrameHeader, Error> {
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

pub(super) fn parse_sos(payload: &[u8], frame: &FrameHeader) -> Result<Vec<ScanComponent>, Error> {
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

pub(super) fn parse_dqt(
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
