use std::borrow::Cow;
use std::fs;
use std::path::Path;

use crate::error::Error;
use crate::limits::{DECODING, Permit};

use super::cost::wait_for_room;
use super::decode::{
    decode_compact_frames, decode_frame_bytes, decode_frame_bytes_compact, decode_frames,
};
use super::metadata::Digest;
use super::mosaic::{expand_mosaic_frames, extract_mosaic_tile};
use super::pixel_data::parse_dataset;
use super::primitives::{
    configured_decode_memory_budget, decode_text, ensure_decode_memory_budget, parse_error,
    parse_transfer_syntax_uid, read_bytes, read_header,
};
use super::reduce::{Deflated, Keep, deflated_elements, readable_part};
use super::repair::{is_implicit_unsaid, repair};
use super::sequences::{checked_item_len, skip_sequence};
use super::tags::{
    BYTES_PER_COMPACT_SAMPLE, BYTES_PER_PUBLIC_SAMPLE, ByteOrder, LONGEST_NAME, TAG_PIXEL_DATA,
    TAG_SERIES_UID, UNDEFINED_LENGTH,
};
use super::types::{DicomImage, Frame, RawFields, TransferSyntax, ValidatedImage};
use super::validate::{Geometry, Reading, validate_image_fields};

pub(super) struct ParsedPart10<'a> {
    pub(super) transfer_syntax: TransferSyntax,
    pub(super) fields: RawFields,
    source: Source<'a>,
    /// Room for what was read of a file that is not deflated.
    _permit: Option<Permit<'static>>,
}

/// Where the pixels are.
enum Source<'a> {
    /// The file itself.
    File(&'a [u8]),
    /// Still to be inflated.
    Deflated(Box<Deflated<'a>>),
}

/// The transfer syntax of a file and where its data set starts.
pub(super) fn part10_syntax(data: &[u8]) -> Result<(TransferSyntax, usize), Error> {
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
    Ok((TransferSyntax::from_uid(&transfer_syntax_uid)?, pos))
}

/// A file with its data set and where it starts. If it is deflated, only with
/// what `keep` says.
pub(super) fn data_set_of(
    data: &[u8],
    memory_budget_bytes: usize,
    keep: Keep,
) -> Result<(TransferSyntax, Cow<'_, [u8]>, usize), Error> {
    let (syntax, start) = part10_syntax(data)?;
    if !syntax.is_deflated() {
        return Ok((syntax, Cow::Borrowed(data), start));
    }
    let elements = deflated_elements(&data[start..], memory_budget_bytes, keep)?;
    Ok((syntax, Cow::Owned(elements), 0))
}

/// `lenient` if it may be written in another way than its header says.
pub(super) fn parse_part10_fields(
    data: &[u8],
    memory_budget_bytes: usize,
    lenient: bool,
) -> Result<ParsedPart10<'_>, Error> {
    let (transfer_syntax, start) = part10_syntax(data)?;
    let (fields, source, permit) = if transfer_syntax.is_deflated() {
        let (fields, rest) = Deflated::open(&data[start..], memory_budget_bytes)?;
        (fields, Source::Deflated(Box::new(rest)), None)
    } else {
        let implicit = transfer_syntax == TransferSyntax::ImplicitVrLittleEndian
            || lenient && is_implicit_unsaid(transfer_syntax, &data[start..]);
        let order = transfer_syntax.byte_order();
        let permit = wait_for_room(data, start, implicit, order, memory_budget_bytes)?;
        let fields = parse_dataset(data, start, implicit, order)?;
        (fields, Source::File(data), permit)
    };
    Ok(ParsedPart10 {
        transfer_syntax,
        fields,
        source,
        _permit: permit,
    })
}

impl Source<'_> {
    fn data(&self) -> Option<&[u8]> {
        match self {
            Self::File(data) => Some(data),
            Self::Deflated(_) => None,
        }
    }
}

/// The stored bytes of a frame. They can only be asked for in order.
fn inflate_frame(
    pixels: &mut Deflated<'_>,
    validated: &ValidatedImage,
    frame: usize,
) -> Result<Vec<u8>, Error> {
    let size = validated.expected_frame_bytes;
    let mut bytes = Vec::with_capacity(size);
    pixels.read_pixels(frame * size, size, |piece| bytes.extend_from_slice(piece))?;
    Ok(bytes)
}

/// Reads the rest of the file: a damaged one must not pass for a good one.
fn check_pixels(validated: &mut ValidatedImage, source: Source<'_>) -> Result<(), Error> {
    let Source::Deflated(mut pixels) = source else {
        return Ok(());
    };
    let size = validated.expected_frame_bytes;
    let mut digests = Vec::with_capacity(validated.logical_number_of_frames);
    for frame in 0..validated.number_of_frames {
        if validated.mosaic.is_some() {
            let bytes = inflate_frame(&mut pixels, validated, frame)?;
            digests.extend(validated.digests_in(&bytes)?);
        } else {
            let mut digest = Digest::new(&validated.digest_params);
            pixels.read_pixels(frame * size, size, |piece| digest.add(piece))?;
            digests.push(Some(digest.value()));
        }
    }
    validated.pixel_digests = digests;
    pixels.finish()
}

/// Parse a DICOM Part 10 file from memory using an explicit decoded-sample
/// memory budget in bytes.
pub fn parse_dicom_with_memory_limit(
    data: &[u8],
    memory_budget_bytes: usize,
) -> Result<DicomImage, Error> {
    let parsed = parse_part10_fields(data, memory_budget_bytes, false)?;
    let mut validated = validate_image_fields(
        parsed.transfer_syntax,
        parsed.fields,
        false,
        Geometry::Required,
        memory_budget_bytes,
        parsed.source.data(),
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
    let decoded = match parsed.source {
        Source::File(data) => decode_frames(&validated, data)?,
        Source::Deflated(mut pixels) => {
            let mut frames = Vec::with_capacity(validated.number_of_frames);
            let mut digests = Vec::with_capacity(validated.logical_number_of_frames);
            for frame in 0..validated.number_of_frames {
                let bytes = inflate_frame(&mut pixels, &validated, frame)?;
                digests.extend(validated.digests_in(&bytes)?);
                let samples = decode_frame_bytes(&bytes, &validated, frame)?;
                frames.push(Frame { samples });
            }
            pixels.finish()?;
            validated.pixel_digests = digests;
            frames
        }
    };
    let mut image = validated.metadata_image();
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
    let mut frames = Vec::with_capacity(requested.len());
    let image = read_frames(data, requested, Reading::STRICT, |_, frame, samples| {
        frames.push((frame, samples?));
        Ok(())
    })?;
    Ok((image, frames))
}

/// Gives each frame of `requested`, in increasing order, to `emit`, with what
/// the file says of it, or why it could not be read: those next to it may be
/// fine. An error of `emit` stops it. With no frames requested, it only reads
/// the rest of the file, and the image has the digests of its pixels: for one
/// frame of many, they would take longer than the frame.
pub(crate) fn read_frames(
    data: &[u8],
    requested: &[usize],
    reading: Reading,
    mut emit: impl FnMut(&DicomImage, usize, Result<Vec<u16>, Error>) -> Result<(), Error>,
) -> Result<DicomImage, Error> {
    let memory_budget_bytes = configured_decode_memory_budget()?;
    let mut parsed = parse_part10_fields(data, memory_budget_bytes, reading.lenient)?;
    if reading.lenient {
        repair(&mut parsed.fields, parsed.transfer_syntax);
    }
    let mut source = parsed.source;
    let mut validated = validate_image_fields(
        parsed.transfer_syntax,
        parsed.fields,
        false,
        reading.geometry,
        memory_budget_bytes,
        source.data().filter(|_| requested.is_empty()),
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
    if sorted.is_empty() {
        check_pixels(&mut validated, source)?;
        return Ok(validated.metadata_image());
    }
    let image = validated.metadata_image();
    let _permit = DECODING.enter(validated.decoding_memory(), memory_budget_bytes);
    let Some(spec) = &validated.mosaic else {
        decode_stored_frames(&validated, &mut source, &sorted, |frame, samples| {
            emit(&image, frame, samples)
        })?;
        return Ok(image);
    };
    decode_stored_frames(&validated, &mut source, &[0], |_, source| {
        let source = source?;
        for &slice_index in &sorted {
            emit(
                &image,
                slice_index,
                extract_mosaic_tile(&source, validated.cols, spec, slice_index),
            )?;
        }
        Ok(())
    })?;
    Ok(image)
}

/// Digests of the values of the pixels of every frame, which do not depend on
/// how they are stored. Those of a `DicomImage` do.
pub(crate) fn decoded_digests(data: &[u8], reading: Reading) -> Result<Vec<Option<u128>>, Error> {
    let image = read_frames(data, &[], reading, |_, _, _| Ok(()))?;
    let params = [
        image.rows as u64,
        image.cols as u64,
        u64::from(image.is_color()),
        u64::from(image.pixel_representation),
    ];
    let all: Vec<usize> = (0..image.number_of_frames).collect();
    let mut digests = Vec::with_capacity(all.len());
    read_frames(data, &all, reading, |_, _, samples| {
        let bytes: Vec<u8> = samples?.into_iter().flat_map(u16::to_le_bytes).collect();
        let mut digest = Digest::new(&params);
        digest.add(&bytes);
        digests.push(Some(digest.value()));
        Ok(())
    })?;
    Ok(digests)
}

/// Gives each stored frame of `requested`, in increasing order, to `emit`.
fn decode_stored_frames(
    validated: &ValidatedImage,
    source: &mut Source<'_>,
    requested: &[usize],
    mut emit: impl FnMut(usize, Result<Vec<u16>, Error>) -> Result<(), Error>,
) -> Result<(), Error> {
    match source {
        Source::File(data) => decode_compact_frames(validated, data, requested, emit),
        Source::Deflated(pixels) => {
            for &frame in requested {
                let bytes = inflate_frame(pixels, validated, frame)?;
                emit(frame, decode_frame_bytes_compact(&bytes, validated, frame))?;
            }
            Ok(())
        }
    }
}

/// Parse and validate DICOM metadata and pixel-payload structure without
/// decoding pixel samples. The returned image has an empty `frames` vector.
pub(crate) fn parse_dicom_metadata(data: &[u8]) -> Result<DicomImage, Error> {
    let memory_budget_bytes = configured_decode_memory_budget()?;
    let parsed = parse_part10_fields(data, memory_budget_bytes, false)?;
    let mut validated = validate_image_fields(
        parsed.transfer_syntax,
        parsed.fields,
        true,
        Geometry::Required,
        memory_budget_bytes,
        parsed.source.data(),
    )?;
    check_pixels(&mut validated, parsed.source)?;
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
        let elements = readable_part(&data[pos..], budget, Keep::SeriesUid);
        return find_series_uid(&elements, 0, false, order);
    }
    find_series_uid(data, pos, implicit, order)
}

fn find_series_uid(
    scan_data: &[u8],
    mut scan_pos: usize,
    implicit: bool,
    order: ByteOrder,
) -> Option<String> {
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
            return if uid.is_empty() || uid.len() > LONGEST_NAME {
                None
            } else {
                Some(uid)
            };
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
