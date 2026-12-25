use std::borrow::Cow;
use std::fs;
use std::path::Path;

use crate::error::Error;

use super::decode::{decode_frames, decode_selected_compact_frames};
use super::mosaic::{expand_mosaic_frames, extract_mosaic_tile};
use super::pixel_data::parse_dataset;
use super::primitives::{
    configured_decode_memory_budget, decode_text, ensure_decode_memory_budget, parse_error,
    parse_transfer_syntax_uid, read_bytes, read_header,
};
use super::sequences::{checked_item_len, skip_sequence};
use super::tags::{
    BYTES_PER_COMPACT_SAMPLE, BYTES_PER_PUBLIC_SAMPLE, TAG_PIXEL_DATA, TAG_SERIES_UID,
    UNDEFINED_LENGTH,
};
use super::types::{DicomImage, RawFields, TransferSyntax};
use super::validate::validate_image_fields;
use crate::dicom::deflate::inflate_raw;

struct ParsedPart10<'a> {
    transfer_syntax: TransferSyntax,
    fields: RawFields,
    dataset: Cow<'a, [u8]>,
}

fn parse_part10_fields<'a>(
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
        let inflated = inflate_raw(&data[pos..], memory_budget_bytes)?;
        let fields = parse_dataset(&inflated, 0, false, order)?;
        return Ok(ParsedPart10 {
            transfer_syntax,
            fields,
            dataset: Cow::Owned(inflated),
        });
    }
    let fields = parse_dataset(data, pos, implicit, order)?;
    Ok(ParsedPart10 {
        transfer_syntax,
        fields,
        dataset: Cow::Borrowed(data),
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
    let memory_budget_bytes = configured_decode_memory_budget()?;
    let parsed = parse_part10_fields(data, memory_budget_bytes)?;
    let dataset = parsed.dataset.as_ref();
    let validated = validate_image_fields(
        parsed.transfer_syntax,
        parsed.fields,
        false,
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
    let frames = if let Some(spec) = &validated.mosaic {
        let stored = decode_selected_compact_frames(&validated, dataset, &[0])?;
        let source = stored
            .first()
            .map(|(_, samples)| samples.as_slice())
            .ok_or_else(|| parse_error("mosaic stored frame was not decoded"))?;
        let mut frames = Vec::with_capacity(sorted.len());
        for &slice_index in &sorted {
            frames.push((
                slice_index,
                extract_mosaic_tile(source, validated.cols, spec, slice_index)?,
            ));
        }
        frames
    } else {
        decode_selected_compact_frames(&validated, dataset, &sorted)?
    };
    Ok((image, frames))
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
    let inflated;
    let scan_data = if syntax.is_deflated() {
        let budget = configured_decode_memory_budget().ok()?;
        inflated = inflate_raw(&data[pos..], budget).ok()?;
        &inflated[..]
    } else {
        data
    };
    let mut scan_pos = if syntax.is_deflated() { 0 } else { pos };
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
