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

use std::fmt::Display;

use super::JpegInfo;
use super::huffman::{BitReader, HuffmanTable, HuffmanTables};
use super::stream::{Family, MARKER_DHT, MARKER_DRI, MARKER_EOI, MARKER_SOI, MARKER_SOS};
use crate::error::Error;

mod colour;
mod headers;
mod idct;

use colour::{ColorMarkers, finish_frame};
use headers::{Component, FrameHeader, ScanComponent, ZIGZAG, parse_dqt, parse_sof, parse_sos};
use idct::idct_islow;

const MARKER_DQT: u8 = 0xDB;
const MARKER_SOF0: u8 = 0xC0;
const MARKER_SOF1: u8 = 0xC1;

fn jpeg_error(message: impl Display) -> Error {
    Family::Dct.damaged(message)
}

fn jpeg_unsupported(message: impl Display) -> Error {
    Family::Dct.unsupported(message)
}

fn decode_block(
    bits: &mut BitReader<'_>,
    dc_table: &HuffmanTable,
    ac_table: &HuffmanTable,
    previous_dc: &mut i32,
) -> Result<[i32; 64], Error> {
    let mut coefficients = [0i32; 64];
    let dc_category = bits.symbol(dc_table)?;
    let difference = bits.difference(dc_category)?;
    let dc = i64::from(*previous_dc) + i64::from(difference);
    if !(-(1i64 << 24)..=(1i64 << 24)).contains(&dc) {
        return Err(jpeg_error("DC predictor out of supported range"));
    }
    *previous_dc = dc as i32;
    coefficients[0] = dc as i32;

    let mut k = 1usize;
    while k < 64 {
        let symbol = bits.symbol(ac_table)?;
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
        let value = bits.difference(size)?;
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
    huffman: HuffmanTables,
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
            dc_table: self.huffman.dc[scan.dc_table]
                .as_ref()
                .ok_or_else(|| table(scan.dc_table, "DC"))?,
            ac_table: self.huffman.ac[scan.ac_table]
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
    let mut bits = BitReader::new(Family::Dct, data, start);
    let mut previous_dc = [0i32; 3];
    let mut done = 0usize;
    let mut restarts = 0usize;
    for mcu_y in 0..down {
        for mcu_x in 0..across {
            if restart_interval > 0 && done > 0 && done.is_multiple_of(restart_interval) {
                bits.restart(restarts)?;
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

/// See `JpegInfo::stream`.
pub(super) fn decode_stream(
    data: &[u8],
    start: usize,
    info: &JpegInfo,
    decode_samples: bool,
) -> Result<(Vec<i32>, usize), Error> {
    let mut pos = start;
    let first_marker = Family::Dct.read_marker(data, &mut pos)?;
    if first_marker != MARKER_SOI {
        return Err(jpeg_error(format!(
            "expected SOI (FFD8) at start of JPEG frame, found marker FF{first_marker:02X}"
        )));
    }
    let mut tables = Tables {
        quant: [[0; 64]; 4],
        quant_defined: [false; 4],
        huffman: HuffmanTables::default(),
    };
    let mut frame: Option<FrameHeader> = None;
    let mut restart_interval = 0u16;
    let mut colors = ColorMarkers::default();
    let mut planes: Vec<Plane> = Vec::new();
    let mut seen: Vec<usize> = Vec::new();

    loop {
        let marker = Family::Dct.read_marker(data, &mut pos)?;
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
                let payload = Family::Dct.read_segment(data, &mut pos, marker)?;
                colors.read(marker, payload);
            }
            MARKER_DQT => {
                let payload = Family::Dct.read_segment(data, &mut pos, marker)?;
                parse_dqt(payload, &mut tables.quant, &mut tables.quant_defined)?;
            }
            MARKER_DHT => {
                let payload = Family::Dct.read_segment(data, &mut pos, marker)?;
                if payload.is_empty() {
                    return Err(jpeg_error("empty DHT segment"));
                }
                tables.huffman.read(Family::Dct, payload)?;
            }
            MARKER_DRI => {
                let payload = Family::Dct.read_segment(data, &mut pos, marker)?;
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
                let payload = Family::Dct.read_segment(data, &mut pos, marker)?;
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
                let payload = Family::Dct.read_segment(data, &mut pos, marker)?;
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
                    Family::Dct.skip_scan(data, pos)?
                };
                if seen.len() < frame_header.components.len() {
                    continue;
                }
                let marker = Family::Dct.read_marker(data, &mut pos)?;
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
