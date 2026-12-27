//! ITU-T T.81 lossless Huffman JPEG (SOF3) decoding for DICOM transfer
//! syntaxes 1.2.840.10008.1.2.4.57 (Process 14) and .70 (Selection Value 1).
//!
//! Supported: grayscale, and three full components in one or several scans,
//! precision 2..=16, predictors 1..=7, point transform, restart intervals
//! aligned to MCU rows, byte stuffing,
//! category-16 differences (no extra bits, modulo-2^16 reconstruction), and
//! frames fragmented across encapsulated Pixel Data items with or without a
//! Basic Offset Table.

use std::fmt::Display;

use super::JpegInfo;
use super::huffman::{BitReader, HuffmanTable, HuffmanTables};
use super::stream::{Family, MARKER_DHT, MARKER_DRI, MARKER_EOI, MARKER_SOI, MARKER_SOS};
use crate::dicom::rle::decode_sample;
use crate::error::Error;

const MARKER_SOF3: u8 = 0xC3;

fn jpeg_parse_error(message: impl Display) -> Error {
    Family::Lossless.damaged(message)
}

fn jpeg_unsupported(message: impl Display) -> Error {
    Family::Lossless.unsupported(message)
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
    tables: &'a HuffmanTables,
) -> Result<Vec<Channel<'a>>, Error> {
    scan.components
        .iter()
        .map(|&(index, table_id)| {
            Ok(Channel {
                index,
                table: tables.dc[table_id].as_ref().ok_or_else(|| {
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
            bits.restart(restart_index)?;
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
                let category = bits.symbol(channel.table)?;
                let difference = bits.difference(category)?;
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
    let first_marker = Family::Lossless.read_marker(data, &mut pos)?;
    if first_marker != MARKER_SOI {
        return Err(jpeg_parse_error(format!(
            "expected SOI (FFD8) at start of JPEG frame, found marker FF{first_marker:02X}"
        )));
    }
    let mut tables = HuffmanTables::default();
    let mut frame: Option<JpegFrameHeader> = None;
    let mut restart_interval = 0u16;
    let mut output: Vec<i32> = Vec::new();
    let mut seen: Vec<usize> = Vec::new();

    loop {
        let marker = Family::Lossless.read_marker(data, &mut pos)?;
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
                let payload = Family::Lossless.read_segment(data, &mut pos, marker)?;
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
                let payload = Family::Lossless.read_segment(data, &mut pos, marker)?;
                tables.read(Family::Lossless, payload)?;
            }
            MARKER_DRI => {
                let payload = Family::Lossless.read_segment(data, &mut pos, marker)?;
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
                let payload = Family::Lossless.read_segment(data, &mut pos, marker)?;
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
                        BitReader::new(Family::Lossless, data, pos),
                        frame_header,
                        &scan,
                        channels,
                        restart_interval,
                        info,
                        &mut output,
                    )?
                } else {
                    Family::Lossless.skip_scan(data, pos)?
                };
                if seen.len() < frame_header.component_ids.len() {
                    continue;
                }
                let marker = Family::Lossless.read_marker(data, &mut pos)?;
                if marker != MARKER_EOI {
                    return Err(jpeg_parse_error(format!(
                        "expected EOI (FFD9) after lossless scan, found marker FF{marker:02X}"
                    )));
                }
                return Ok((output, pos));
            }
            _ => {
                let _ = Family::Lossless.read_segment(data, &mut pos, marker)?;
            }
        }
    }
}
