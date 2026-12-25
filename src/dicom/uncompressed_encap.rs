//! Encapsulated Uncompressed Explicit VR Little Endian frame assembly.

use crate::dicom::rle::EncapsulatedFragment;
use crate::error::Error;

fn encap_error(message: impl Into<String>) -> Error {
    Error::Parse(format!(
        "invalid Encapsulated Uncompressed Explicit VR Little Endian Pixel Data: {}",
        message.into()
    ))
}

fn group_fragments<'a>(
    frames: usize,
    bot: &[u8],
    fragments: &'a [EncapsulatedFragment],
) -> Result<Vec<Vec<&'a [u8]>>, Error> {
    if frames == 0 {
        return Err(encap_error("NumberOfFrames is zero"));
    }
    if fragments.is_empty() {
        return Err(encap_error("contains no pixel fragments"));
    }
    if !bot.len().is_multiple_of(4) {
        return Err(encap_error(format!(
            "Basic Offset Table length {} is not a multiple of 4",
            bot.len()
        )));
    }
    if bot.is_empty() {
        if frames == 1 {
            return Ok(vec![
                fragments
                    .iter()
                    .map(|fragment| fragment.data.as_slice())
                    .collect(),
            ]);
        }
        if fragments.len() != frames {
            return Err(encap_error(format!(
                "has {} fragment(s) for {} frame(s) with an empty Basic Offset Table; expected one fragment per frame",
                fragments.len(),
                frames
            )));
        }
        return Ok(fragments
            .iter()
            .map(|fragment| vec![fragment.data.as_slice()])
            .collect());
    }
    if bot.len() / 4 != frames {
        return Err(encap_error(format!(
            "Basic Offset Table has {} entries, expected {} for NumberOfFrames",
            bot.len() / 4,
            frames
        )));
    }
    let (chunks, _) = bot.as_chunks::<4>();
    let entries: Vec<u32> = chunks
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect();
    if entries[0] != 0 {
        return Err(encap_error(format!(
            "first Basic Offset Table entry must be 0, found {}",
            entries[0]
        )));
    }
    let mut starts = Vec::with_capacity(frames);
    for (frame_index, &entry) in entries.iter().enumerate() {
        let wanted = usize::try_from(entry)
            .map_err(|_| encap_error("Basic Offset Table offset overflow"))?;
        let Some(fragment_index) = fragments
            .iter()
            .position(|fragment| fragment.offset == wanted)
        else {
            return Err(encap_error(format!(
                "Basic Offset Table entry {entry} for frame {frame_index} does not point to a fragment item start"
            )));
        };
        if let Some(&previous) = starts.last()
            && fragment_index <= previous
        {
            return Err(encap_error(
                "Basic Offset Table entries must point to strictly increasing fragments",
            ));
        }
        starts.push(fragment_index);
    }
    let mut grouped = Vec::with_capacity(frames);
    for frame_index in 0..frames {
        let start = starts[frame_index];
        let end = starts
            .get(frame_index + 1)
            .copied()
            .unwrap_or(fragments.len());
        if start >= end {
            return Err(encap_error(format!(
                "frame {frame_index} has no pixel fragments"
            )));
        }
        grouped.push(
            fragments[start..end]
                .iter()
                .map(|fragment| fragment.data.as_slice())
                .collect(),
        );
    }
    Ok(grouped)
}

fn frame_length_allowed(actual: usize, expected: usize) -> bool {
    actual == expected || (expected % 2 == 1 && actual == expected + 1 && actual.is_multiple_of(2))
}

fn validate_grouped_frames(
    grouped: &[Vec<&[u8]>],
    expected_frame_bytes: usize,
) -> Result<(), Error> {
    for (frame_index, parts) in grouped.iter().enumerate() {
        let actual = parts.iter().try_fold(0usize, |total, part| {
            total
                .checked_add(part.len())
                .ok_or_else(|| encap_error("frame fragment length overflow"))
        })?;
        if !frame_length_allowed(actual, expected_frame_bytes) {
            return Err(encap_error(format!(
                "frame {frame_index} PixelData length {actual} does not match expected {expected_frame_bytes} bytes"
            )));
        }
    }
    Ok(())
}

pub(crate) fn validate_uncompressed_encapsulated_frames(
    frames: usize,
    expected_frame_bytes: usize,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
) -> Result<(), Error> {
    let grouped = group_fragments(frames, bot, fragments)?;
    validate_grouped_frames(&grouped, expected_frame_bytes)
}

fn concat_frame(parts: &[&[u8]], expected: usize) -> Result<Vec<u8>, Error> {
    let actual = parts.iter().try_fold(0usize, |total, part| {
        total
            .checked_add(part.len())
            .ok_or_else(|| encap_error("frame fragment length overflow"))
    })?;
    if !frame_length_allowed(actual, expected) {
        return Err(encap_error(format!(
            "frame PixelData length {actual} does not match expected {expected} bytes"
        )));
    }
    let mut frame = Vec::with_capacity(expected);
    for part in parts {
        let take = (expected - frame.len()).min(part.len());
        frame.extend_from_slice(&part[..take]);
    }
    Ok(frame)
}

pub(crate) fn decode_uncompressed_encapsulated_frames(
    frames: usize,
    expected_frame_bytes: usize,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
) -> Result<Vec<Vec<u8>>, Error> {
    let grouped = group_fragments(frames, bot, fragments)?;
    validate_grouped_frames(&grouped, expected_frame_bytes)?;
    grouped
        .iter()
        .enumerate()
        .map(|(frame_index, parts)| {
            concat_frame(parts, expected_frame_bytes)
                .map_err(|err| encap_error(format!("frame {frame_index}: {err}")))
        })
        .collect()
}

pub(crate) fn decode_uncompressed_encapsulated_selected<F>(
    frames: usize,
    expected_frame_bytes: usize,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
    requested: &[usize],
    mut emit: F,
) -> Result<(), Error>
where
    F: FnMut(usize, Vec<u8>) -> Result<(), Error>,
{
    let grouped = group_fragments(frames, bot, fragments)?;
    for &frame_index in requested {
        let parts = grouped.get(frame_index).ok_or_else(|| {
            encap_error(format!(
                "frame index {frame_index} is out of range 0..{}",
                frames.saturating_sub(1)
            ))
        })?;
        let frame = concat_frame(parts, expected_frame_bytes)
            .map_err(|err| encap_error(format!("frame {frame_index}: {err}")))?;
        emit(frame_index, frame)?;
    }
    Ok(())
}
