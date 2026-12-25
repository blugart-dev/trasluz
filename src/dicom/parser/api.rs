use std::borrow::Cow;
use std::fs;
use std::path::Path;

use crate::error::Error;

use super::decode::{decode_compact_frames, decode_frames};
use super::mosaic::{expand_mosaic_frames, extract_mosaic_tile};
use super::pixel_data::parse_dataset;
use super::primitives::{
    configured_decode_memory_budget, decode_text, ensure_decode_memory_budget, is_long_vr,
    is_valid_vr, parse_error, parse_transfer_syntax_uid, read_bytes, read_header,
};
use super::repair::repair;
use super::sequences::{checked_item_len, skip_sequence};
use super::tags::{
    BYTES_PER_COMPACT_SAMPLE, BYTES_PER_PUBLIC_SAMPLE, TAG_PIXEL_DATA, TAG_SERIES_UID,
    UNDEFINED_LENGTH,
};
use super::types::{DicomImage, RawFields, TransferSyntax};
use super::validate::{Geometry, Reading, validate_image_fields};
use crate::dicom::deflate::{InflateLease, inflate_raw_with_progress, lock_inflate};

const DEFLATE_STOP_SENTINEL: &str = "\0voxel-deflate-early-stop";

pub(super) struct ParsedPart10<'a> {
    pub(super) transfer_syntax: TransferSyntax,
    pub(super) fields: RawFields,
    pub(super) dataset: Cow<'a, [u8]>,
    pub(super) dataset_start: usize,
    pub(super) _inflate_lease: Option<InflateLease>,
}

struct DeflatedHeaderScanner {
    pos: usize,
    skip_until: Option<usize>,
    compressed: usize,
    max_output: usize,
    disabled: bool,
}

/// Deflate never makes data smaller than about 1/1032 of its size.
const MAX_DEFLATE_RATIO: usize = 1032;

impl DeflatedHeaderScanner {
    fn new(compressed: usize, max_output: usize) -> Self {
        Self {
            pos: 0,
            skip_until: None,
            compressed,
            max_output,
            disabled: false,
        }
    }

    fn header_error(&self, pos: usize, detail: impl Into<String>) -> Error {
        parse_error(format!(
            "invalid Deflated Explicit VR Little Endian data: dataset header at byte {pos} is unusable ({}); stopped early",
            detail.into()
        ))
    }

    /// Validate complete explicit-VR element headers as inflation proceeds so
    /// malformed or impossible datasets stop before the whole bomb is inflated.
    fn inspect(&mut self, output: &[u8]) -> Result<(), Error> {
        if self.disabled {
            return Ok(());
        }
        loop {
            if let Some(end) = self.skip_until {
                if output.len() < end {
                    return Ok(());
                }
                self.pos = end;
                self.skip_until = None;
            }
            let pos = self.pos;
            let Some(header_prefix) = output.get(pos..pos.saturating_add(8)) else {
                return Ok(());
            };
            let tag = (
                u16::from_le_bytes([header_prefix[0], header_prefix[1]]),
                u16::from_le_bytes([header_prefix[2], header_prefix[3]]),
            );
            if tag.0 == 0xFFFE {
                return Err(self.header_error(
                    pos,
                    format!(
                        "unexpected delimiter/item tag ({:04X},{:04X}) at top level",
                        tag.0, tag.1
                    ),
                ));
            }
            let vr = [header_prefix[4], header_prefix[5]];
            if !is_valid_vr(&vr) {
                return Err(self.header_error(
                    pos,
                    format!(
                        "invalid explicit VR bytes {vr:?} for tag ({:04X},{:04X})",
                        tag.0, tag.1
                    ),
                ));
            }
            let long = is_long_vr(&vr);
            let header_len = if long { 12usize } else { 8usize };
            let Some(header) = output.get(pos..pos.saturating_add(header_len)) else {
                return Ok(());
            };
            let length = if long {
                u32::from_le_bytes([header[8], header[9], header[10], header[11]])
            } else {
                u32::from(u16::from_le_bytes([header[6], header[7]]))
            };
            if length == UNDEFINED_LENGTH {
                if tag == TAG_PIXEL_DATA {
                    return Err(self.header_error(
                        pos,
                        "PixelData has undefined length under Deflated Explicit VR Little Endian",
                    ));
                }
                let sequence_like = !long || vr == *b"SQ" || vr == *b"UN";
                if sequence_like {
                    // Let the full parser handle sequence contents once the
                    // bounded inflation completes.
                    self.disabled = true;
                    return Ok(());
                }
                return Err(self.header_error(
                    pos,
                    format!(
                        "undefined length is not allowed for non-sequence element ({:04X},{:04X})",
                        tag.0, tag.1
                    ),
                ));
            }
            let value_len = usize::try_from(length).map_err(|_| {
                self.header_error(pos, "dataset element length does not fit in memory")
            })?;
            let next = pos
                .checked_add(header_len)
                .and_then(|value| value.checked_add(value_len))
                .ok_or_else(|| self.header_error(pos, "dataset element length overflow"))?;
            if next > self.compressed.saturating_mul(MAX_DEFLATE_RATIO) {
                return Err(self.header_error(
                    pos,
                    format!(
                        "element ({:04X},{:04X}) declares {value_len} bytes, more than the compressed data can hold",
                        tag.0, tag.1
                    ),
                ));
            }
            if next > self.max_output {
                return Err(Error::over_limit(format!(
                    "the inflated dataset would need at least {next} bytes, over the configured memory budget limit of {} bytes",
                    self.max_output
                )));
            }
            self.pos = next;
            if output.len() < next {
                self.skip_until = Some(next);
                return Ok(());
            }
        }
    }
}

struct DeflatedUidScanner {
    pos: usize,
    pending_uid: Option<(usize, usize)>,
    skip_until: Option<usize>,
    max_output: usize,
    found: Option<String>,
}

fn deflate_stop() -> Error {
    Error::Parse(DEFLATE_STOP_SENTINEL.to_string())
}

impl DeflatedUidScanner {
    fn new(max_output: usize) -> Self {
        Self {
            pos: 0,
            pending_uid: None,
            skip_until: None,
            max_output,
            found: None,
        }
    }

    fn inspect(&mut self, output: &[u8]) -> Result<(), Error> {
        loop {
            if let Some((start, end)) = self.pending_uid {
                if output.len() < end {
                    return Ok(());
                }
                if let Some(value) = output.get(start..end)
                    && let Ok(uid) = decode_text(value)
                    && !uid.is_empty()
                {
                    self.found = Some(uid);
                }
                self.pending_uid = None;
                self.pos = end;
                return Err(deflate_stop());
            }
            if let Some(end) = self.skip_until {
                if output.len() < end {
                    return Ok(());
                }
                self.pos = end;
                self.skip_until = None;
            }
            let pos = self.pos;
            let Some(prefix) = output.get(pos..pos.saturating_add(8)) else {
                return Ok(());
            };
            let tag = (
                u16::from_le_bytes([prefix[0], prefix[1]]),
                u16::from_le_bytes([prefix[2], prefix[3]]),
            );
            if tag.0 == 0xFFFE || tag == TAG_PIXEL_DATA {
                return Err(deflate_stop());
            }
            let vr = [prefix[4], prefix[5]];
            if !is_valid_vr(&vr) {
                return Err(deflate_stop());
            }
            let long = is_long_vr(&vr);
            let header_len = if long { 12usize } else { 8usize };
            let Some(header) = output.get(pos..pos.saturating_add(header_len)) else {
                return Ok(());
            };
            let length = if long {
                u32::from_le_bytes([header[8], header[9], header[10], header[11]])
            } else {
                u32::from(u16::from_le_bytes([header[6], header[7]]))
            };
            if length == UNDEFINED_LENGTH {
                return Err(deflate_stop());
            }
            let value_len = usize::try_from(length).map_err(|_| deflate_stop())?;
            let next = pos
                .checked_add(header_len)
                .and_then(|value| value.checked_add(value_len))
                .ok_or_else(deflate_stop)?;
            if next > self.max_output {
                return Err(deflate_stop());
            }
            if tag == TAG_SERIES_UID {
                self.pending_uid = Some((pos + header_len, next));
                self.pos = next;
                if output.len() < next {
                    self.skip_until = Some(next);
                }
                continue;
            }
            self.pos = next;
            if output.len() < next {
                self.skip_until = Some(next);
                return Ok(());
            }
        }
    }
}

fn scan_deflated_series_uid(input: &[u8], max_output: usize) -> Option<String> {
    let mut scanner = DeflatedUidScanner::new(max_output);
    match inflate_raw_with_progress(input, max_output, &mut |output| scanner.inspect(output)) {
        Ok(_) => None,
        Err(Error::Parse(message)) if message == DEFLATE_STOP_SENTINEL => scanner.found,
        Err(_) => None,
    }
}

pub(super) fn parse_part10_fields<'a>(
    data: &'a [u8],
    memory_budget_bytes: usize,
) -> Result<ParsedPart10<'a>, Error> {
    if data.len() < 132 {
        return Err(parse_error(
            "not a DICOM Part 10 file: truncated before the 128-byte preamble and DICM magic",
        ));
    }
    let magic = data
        .get(128..132)
        .ok_or_else(|| parse_error("not a DICOM Part 10 file: missing DICM magic"))?;
    if magic != b"DICM" {
        return Err(parse_error(
            "not a DICOM Part 10 file: missing DICM magic at byte offset 128",
        ));
    }
    let mut pos = 132usize;
    let transfer_syntax_uid = parse_transfer_syntax_uid(data, &mut pos)?;
    let transfer_syntax = TransferSyntax::from_uid(&transfer_syntax_uid)?;
    let implicit = transfer_syntax == TransferSyntax::ImplicitVrLittleEndian;
    let order = transfer_syntax.byte_order();
    if transfer_syntax.is_deflated() {
        let lease = lock_inflate();
        let mut scanner = DeflatedHeaderScanner::new(data.len() - pos, memory_budget_bytes);
        let inflated =
            inflate_raw_with_progress(&data[pos..], memory_budget_bytes, &mut |output| {
                scanner.inspect(output)
            })?;
        let fields = parse_dataset(&inflated, 0, false, order)?;
        return Ok(ParsedPart10 {
            transfer_syntax,
            fields,
            dataset: Cow::Owned(inflated),
            dataset_start: 0,
            _inflate_lease: Some(lease),
        });
    }
    let fields = parse_dataset(data, pos, implicit, order)?;
    Ok(ParsedPart10 {
        transfer_syntax,
        fields,
        dataset: Cow::Borrowed(data),
        dataset_start: pos,
        _inflate_lease: None,
    })
}
/// Parse a DICOM Part 10 file from memory using an explicit decoded-sample
/// memory budget in bytes.
pub fn parse_dicom_with_memory_limit(
    data: &[u8],
    memory_budget_bytes: usize,
) -> Result<DicomImage, Error> {
    let parsed = parse_part10_fields(data, memory_budget_bytes)?;
    let dataset = parsed.dataset.as_ref();
    let validated = validate_image_fields(
        parsed.transfer_syntax,
        parsed.fields,
        false,
        Geometry::Required,
        memory_budget_bytes,
        dataset,
    )?;
    let total_samples = validated
        .decoded_samples_per_frame
        .checked_mul(validated.number_of_frames)
        .ok_or_else(|| parse_error("pixel sample count overflow"))?;
    ensure_decode_memory_budget(
        total_samples,
        BYTES_PER_PUBLIC_SAMPLE,
        memory_budget_bytes,
        "the fully decoded image",
    )?;
    let mut image = validated.metadata_image();
    let decoded = decode_frames(&validated, dataset)?;
    image.frames = expand_mosaic_frames(&validated, decoded)?;
    Ok(image)
}

/// Parse a DICOM Part 10 file from memory.
pub fn parse_dicom(data: &[u8]) -> Result<DicomImage, Error> {
    parse_dicom_with_memory_limit(data, configured_decode_memory_budget()?)
}

/// Decode only the selected frames from a DICOM file into compact 16-bit raw
/// sample storage. Metadata and frame geometry are returned with an empty
/// public `frames` vector; decoded compact frames are keyed by frame index.
pub(crate) type CompactDecodedFrames = Vec<(usize, Vec<u16>)>;

pub(crate) fn parse_dicom_selected_frames(
    data: &[u8],
    requested: &[usize],
) -> Result<(DicomImage, CompactDecodedFrames), Error> {
    parse_selected_frames_with(data, requested, Reading::STRICT)
}

pub(crate) fn parse_selected_frames_with(
    data: &[u8],
    requested: &[usize],
    reading: Reading,
) -> Result<(DicomImage, CompactDecodedFrames), Error> {
    let mut frames = Vec::with_capacity(requested.len());
    let image = read_frames(data, requested, reading, |frame, samples| {
        frames.push((frame, samples?));
        Ok(())
    })?;
    Ok((image, frames))
}

/// Gives each frame of `requested`, in increasing order, to `emit`, or why it
/// could not be read: those next to it may be fine. An error of `emit` stops
/// it. With no frames requested, it only reads the rest of the file.
pub(crate) fn read_frames(
    data: &[u8],
    requested: &[usize],
    reading: Reading,
    mut emit: impl FnMut(usize, Result<Vec<u16>, Error>) -> Result<(), Error>,
) -> Result<DicomImage, Error> {
    let memory_budget_bytes = configured_decode_memory_budget()?;
    let mut parsed = parse_part10_fields(data, memory_budget_bytes)?;
    if reading.lenient {
        repair(&mut parsed.fields, parsed.transfer_syntax);
    }
    let dataset = parsed.dataset.as_ref();
    let validated = validate_image_fields(
        parsed.transfer_syntax,
        parsed.fields,
        false,
        reading.geometry,
        memory_budget_bytes,
        dataset,
    )?;
    let mut sorted = requested.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    for &frame_index in &sorted {
        if frame_index >= validated.logical_number_of_frames {
            return Err(parse_error(format!(
                "frame index {frame_index} is out of range 0..{}",
                validated.logical_number_of_frames
            )));
        }
    }
    let logical_samples_per_frame = validated
        .logical_decoded_samples_per_frame()
        .ok_or_else(|| parse_error("logical frame sample count overflow"))?;
    let decode_samples = logical_samples_per_frame
        .checked_mul(sorted.len())
        .ok_or_else(|| parse_error("selected frame sample count overflow"))?;
    ensure_decode_memory_budget(
        decode_samples,
        BYTES_PER_COMPACT_SAMPLE,
        memory_budget_bytes,
        "selected frames",
    )?;
    let image = validated.metadata_image();
    if sorted.is_empty() {
        return Ok(image);
    }
    let Some(spec) = &validated.mosaic else {
        decode_compact_frames(&validated, dataset, &sorted, emit)?;
        return Ok(image);
    };
    decode_compact_frames(&validated, dataset, &[0], |_, source| {
        let source = source?;
        for &slice_index in &sorted {
            emit(
                slice_index,
                extract_mosaic_tile(&source, validated.cols, spec, slice_index),
            )?;
        }
        Ok(())
    })?;
    Ok(image)
}

/// Parse and validate DICOM metadata and pixel-payload structure without
/// decoding pixel samples. The returned image has an empty `frames` vector.
pub(crate) fn parse_dicom_metadata(data: &[u8]) -> Result<DicomImage, Error> {
    let memory_budget_bytes = configured_decode_memory_budget()?;
    let parsed = parse_part10_fields(data, memory_budget_bytes)?;
    let validated = validate_image_fields(
        parsed.transfer_syntax,
        parsed.fields,
        true,
        Geometry::Required,
        memory_budget_bytes,
        parsed.dataset.as_ref(),
    )?;
    Ok(validated.metadata_image())
}

/// Best-effort extraction of SeriesInstanceUID for reporting *why* a file was
/// skipped when full image parsing fails. Only safe, bounds-checked reads are
/// used; malformed input simply yields `None`.
pub(crate) fn extract_series_uid(data: &[u8]) -> Option<String> {
    if data.len() < 132 {
        return None;
    }
    let magic = data.get(128..132)?;
    if magic != b"DICM" {
        return None;
    }
    let mut pos = 132usize;
    let transfer_syntax_uid = parse_transfer_syntax_uid(data, &mut pos).ok()?;
    let syntax = match TransferSyntax::from_uid(&transfer_syntax_uid) {
        Ok(syntax) => syntax,
        Err(_) => {
            // Standard compressed transfer syntaxes use Explicit VR Little
            // Endian datasets.
            TransferSyntax::ExplicitVrLittleEndian
        }
    };
    let implicit = syntax == TransferSyntax::ImplicitVrLittleEndian;
    let order = syntax.byte_order();
    if syntax.is_deflated() {
        let budget = configured_decode_memory_budget().ok()?;
        let _lease = lock_inflate();
        return scan_deflated_series_uid(&data[pos..], budget);
    }
    let scan_data = data;
    let mut scan_pos = pos;
    while scan_pos < scan_data.len() {
        let header =
            read_header(scan_data, &mut scan_pos, scan_data.len(), !implicit, order).ok()?;
        if header.tag.0 == 0xFFFE {
            return None;
        }
        if header.tag == TAG_SERIES_UID {
            if header.length == UNDEFINED_LENGTH {
                return None;
            }
            let len = checked_item_len(header.length, "SeriesInstanceUID").ok()?;
            let value = read_bytes(scan_data, &mut scan_pos, len, scan_data.len()).ok()?;
            let uid = decode_text(value).ok()?;
            return if uid.is_empty() { None } else { Some(uid) };
        }
        if header.length == UNDEFINED_LENGTH {
            if header.tag == TAG_PIXEL_DATA {
                return None;
            }
            let explicit_sq = !implicit && header.vr == Some(*b"SQ");
            if !explicit_sq && !implicit {
                return None;
            }
            skip_sequence(
                scan_data,
                &mut scan_pos,
                scan_data.len(),
                implicit,
                1,
                true,
                order,
            )
            .ok()?;
            continue;
        }
        let explicit_sq = !implicit && header.vr == Some(*b"SQ");
        if explicit_sq {
            let len = checked_item_len(header.length, "sequence value").ok()?;
            let value_end = scan_pos.checked_add(len)?;
            if value_end > scan_data.len() {
                return None;
            }
            skip_sequence(scan_data, &mut scan_pos, value_end, false, 1, false, order).ok()?;
            if scan_pos != value_end {
                return None;
            }
            continue;
        }
        let len = checked_item_len(header.length, "element").ok()?;
        let _ = read_bytes(scan_data, &mut scan_pos, len, scan_data.len()).ok()?;
    }
    None
}

/// Read and parse a DICOM Part 10 file from disk.
pub fn read_dicom(path: &Path) -> Result<DicomImage, Error> {
    let bytes = fs::read(path).map_err(|err| Error::Io(err).with_path(path))?;
    parse_dicom(&bytes).map_err(|err| err.with_path(path))
}
