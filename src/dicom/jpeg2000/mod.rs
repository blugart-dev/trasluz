//! ITU-T T.800 JPEG 2000 Part 1 decoding for DICOM `.90` and `.91`.

mod codestream;
mod decoder;
mod dwt;
mod geometry;
mod jp2;
mod markers;
mod mq;
mod order;
mod packet;
mod packet_bits;
mod tier1;

use crate::dicom::rle::EncapsulatedFragment;
use crate::error::Error;

/// Image-level context supplied by the DICOM parser.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Jpeg2000Info {
    pub frames: usize,
    pub rows: usize,
    pub cols: usize,
    pub samples_per_pixel: usize,
    pub bits_allocated: u16,
    pub signed: bool,
    pub lossless_syntax: bool,
    pub ybr_full: bool,
}

fn j2k_error(message: impl Into<String>) -> Error {
    Error::Parse(format!("JPEG 2000: {}", message.into()))
}

fn j2k_unsupported(message: impl Into<String>) -> Error {
    Error::Unsupported(format!("JPEG 2000: {}", message.into()))
}

fn concat_slices(slices: &[&[u8]]) -> Result<Vec<u8>, Error> {
    let total = slices.iter().try_fold(0usize, |acc, slice| {
        acc.checked_add(slice.len())
            .ok_or_else(|| j2k_error("encapsulated fragment length overflow"))
    })?;
    let mut data = Vec::with_capacity(total);
    for slice in slices {
        data.extend_from_slice(slice);
    }
    Ok(data)
}

/// Elements have an even length, and writers fill them up with either byte.
fn only_padding(rest: &[u8]) -> bool {
    rest.iter().all(|byte| matches!(byte, 0x00 | 0xFF))
}

fn bot_frame_groups<'a>(
    info: &Jpeg2000Info,
    bot: &[u8],
    fragments: &'a [EncapsulatedFragment],
) -> Result<Vec<Vec<&'a [u8]>>, Error> {
    if !bot.len().is_multiple_of(4) {
        return Err(j2k_error(format!(
            "Basic Offset Table length {} is not a multiple of 4",
            bot.len()
        )));
    }
    if fragments.is_empty() {
        return Err(j2k_error(
            "encapsulated JPEG 2000 Pixel Data contains no fragments",
        ));
    }
    let (chunks, _) = bot.as_chunks::<4>();
    let entries: Vec<u32> = chunks
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect();
    if entries.is_empty() {
        if info.frames == 1 {
            return Ok(vec![fragments.iter().map(|f| f.data.as_slice()).collect()]);
        }
        if fragments.len() == info.frames {
            return Ok(fragments.iter().map(|f| vec![f.data.as_slice()]).collect());
        }
        return Err(j2k_error(format!(
            "encapsulated JPEG 2000 Pixel Data has {} fragment(s) for {} frame(s) with an empty Basic Offset Table; expected one fragment per frame or a Basic Offset Table",
            fragments.len(),
            info.frames
        )));
    }
    if entries.len() != info.frames {
        return Err(j2k_error(format!(
            "Basic Offset Table has {} entries, expected {} for NumberOfFrames",
            entries.len(),
            info.frames
        )));
    }
    if entries[0] != 0 {
        return Err(j2k_error(format!(
            "first Basic Offset Table entry must be 0, found {}",
            entries[0]
        )));
    }
    let mut starts = Vec::with_capacity(info.frames);
    for (frame_index, &entry) in entries.iter().enumerate() {
        let wanted = usize::try_from(entry).map_err(|_| j2k_error("offset overflow"))?;
        let Some(fragment_index) = fragments
            .iter()
            .position(|fragment| fragment.offset == wanted)
        else {
            return Err(j2k_error(format!(
                "Basic Offset Table entry {entry} for frame {frame_index} does not point to a fragment item start"
            )));
        };
        if let Some(&previous) = starts.last()
            && fragment_index <= previous
        {
            return Err(j2k_error(
                "Basic Offset Table entries must point to strictly increasing fragments",
            ));
        }
        starts.push(fragment_index);
    }
    let mut groups = Vec::with_capacity(info.frames);
    for frame_index in 0..info.frames {
        let start = starts[frame_index];
        let end = starts
            .get(frame_index + 1)
            .copied()
            .unwrap_or(fragments.len());
        if start >= end {
            return Err(j2k_error(format!("frame {frame_index} has no fragments")));
        }
        groups.push(
            fragments[start..end]
                .iter()
                .map(|f| f.data.as_slice())
                .collect(),
        );
    }
    Ok(groups)
}

fn frame_from_slices(
    slices: &[&[u8]],
    info: &Jpeg2000Info,
    decode_samples: bool,
) -> Result<Vec<i32>, Error> {
    let data = concat_slices(slices)?;
    let end = codestream::codestream_length(&data)?;
    if !only_padding(&data[end..]) {
        return Err(j2k_error("trailing data after JPEG 2000 codestream"));
    }
    let parsed = codestream::parse_codestream(&data[..end])?;
    codestream::validate_against_dicom(&parsed, info)?;
    if !decode_samples {
        return Ok(Vec::new());
    }
    let mut samples = codestream::decode_codestream(&data[..end], &parsed, info)?;
    let component = &parsed.siz.components[0];
    if info.signed && !component.signed {
        // The encoder was not told that they had a sign. PS3.5 leaves the
        // case open; the bits are those of the file, so they read the same.
        let sign = 1i32 << (component.bits - 1);
        for sample in &mut samples {
            *sample = (*sample ^ sign) - sign;
        }
    }
    Ok(samples)
}

fn frame_context(frame_index: usize, error: Error) -> Error {
    match error {
        Error::Parse(message) => Error::Parse(format!("JPEG 2000 frame {frame_index}: {message}")),
        Error::Unsupported(message) => {
            Error::Unsupported(format!("JPEG 2000 frame {frame_index}: {message}"))
        }
        other => other,
    }
}

pub(crate) fn validate_jpeg2000_frames(
    info: &Jpeg2000Info,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
) -> Result<(), Error> {
    for (frame_index, group) in bot_frame_groups(info, bot, fragments)?.iter().enumerate() {
        frame_from_slices(group, info, false).map_err(|err| frame_context(frame_index, err))?;
    }
    Ok(())
}

/// Gives each frame of `requested` to `emit`, or why it could not be read.
pub(crate) fn decode_jpeg2000_frames(
    info: &Jpeg2000Info,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
    requested: &[usize],
    mut emit: impl FnMut(usize, Result<Vec<i32>, Error>) -> Result<(), Error>,
) -> Result<(), Error> {
    if let Some(&bad) = requested.iter().find(|&&index| index >= info.frames) {
        return Err(j2k_error(format!(
            "frame index {bad} is out of range 0..{}",
            info.frames
        )));
    }
    let groups = bot_frame_groups(info, bot, fragments)?;
    for &frame_index in requested {
        let samples = frame_from_slices(&groups[frame_index], info, true);
        emit(
            frame_index,
            samples.map_err(|err| frame_context(frame_index, err)),
        )?;
    }
    Ok(())
}
