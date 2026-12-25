use crate::error::Error;

const RLE_HEADER_BYTES: usize = 64;
const RLE_HEADER_WORDS: usize = 16;
const MAX_SEGMENTS: usize = 15;

#[derive(Debug, Clone)]
pub(crate) struct EncapsulatedFragment {
    /// Byte offset of the item tag from the first fragment item tag.
    pub offset: usize,
    /// Byte offset of the data in the whole input.
    pub position: usize,
    pub data: Vec<u8>,
}

fn rle_error(message: impl Into<String>) -> Error {
    Error::Parse(message.into())
}

/// Apply BitsStored masking and PixelRepresentation sign extension.
pub(crate) fn decode_sample(raw: u32, bits_stored: u16, signed: bool) -> i32 {
    let mask = if bits_stored >= 32 {
        u32::MAX
    } else {
        (1u32 << bits_stored) - 1
    };
    let masked = raw & mask;
    if signed {
        let sign_bit = 1u32 << (bits_stored - 1);
        if masked & sign_bit != 0 {
            (masked as i64 - (1i64 << bits_stored)) as i32
        } else {
            masked as i32
        }
    } else {
        masked as i32
    }
}

fn word_at(bytes: &[u8], offset: usize, what: &str) -> Result<u32, Error> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| rle_error(format!("{what} offset overflow")))?;
    let chunk = bytes
        .get(offset..end)
        .ok_or_else(|| rle_error(format!("{what} is truncated")))?;
    Ok(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
}

fn decode_packbits(segment: &[u8], expected: usize) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(expected);
    let mut pos = 0usize;
    while out.len() < expected {
        let Some(&control) = segment.get(pos) else {
            return Err(rle_error(
                "truncated RLE PackBits segment: decoded output is shorter than expected",
            ));
        };
        pos += 1;
        match control {
            0..=127 => {
                let count = usize::from(control) + 1;
                let end = pos
                    .checked_add(count)
                    .ok_or_else(|| rle_error("PackBits literal run length overflow"))?;
                if end > segment.len() {
                    return Err(rle_error(
                        "truncated RLE PackBits literal run: fewer bytes remain than the control byte declares",
                    ));
                }
                let new_len = out
                    .len()
                    .checked_add(count)
                    .ok_or_else(|| rle_error("RLE output length overflow"))?;
                if new_len > expected {
                    return Err(rle_error(format!(
                        "RLE PackBits literal run overruns expected output ({new_len} > {expected})"
                    )));
                }
                let literal = segment
                    .get(pos..end)
                    .ok_or_else(|| rle_error("truncated RLE PackBits literal run"))?;
                out.extend_from_slice(literal);
                pos = end;
            }
            128 => {}
            129..=255 => {
                let count = 257 - usize::from(control);
                let Some(&value) = segment.get(pos) else {
                    return Err(rle_error(
                        "truncated RLE PackBits repeat run: missing repeated byte",
                    ));
                };
                pos += 1;
                let new_len = out
                    .len()
                    .checked_add(count)
                    .ok_or_else(|| rle_error("RLE output length overflow"))?;
                if new_len > expected {
                    return Err(rle_error(format!(
                        "RLE PackBits repeat run overruns expected output ({new_len} > {expected})"
                    )));
                }
                out.resize(new_len, value);
            }
        }
    }
    Ok(out)
}

fn decode_rle_frame(
    frame: &[u8],
    samples_per_frame: usize,
    bits_allocated: u16,
    bits_stored: u16,
    signed: bool,
) -> Result<Vec<i32>, Error> {
    if frame.len() < RLE_HEADER_BYTES {
        return Err(rle_error(format!(
            "RLE frame is {} bytes, shorter than the required 64-byte header",
            frame.len()
        )));
    }
    let mut header = [0u32; RLE_HEADER_WORDS];
    for (i, word) in header.iter_mut().enumerate() {
        *word = word_at(frame, i * 4, "RLE frame header")?;
    }
    let declared_segments = header[0] as usize;
    if declared_segments == 0 || declared_segments > MAX_SEGMENTS {
        return Err(rle_error(format!(
            "RLE frame header declares {declared_segments} segments; expected 1..={MAX_SEGMENTS}"
        )));
    }
    let expected_segments = if bits_allocated == 8 { 1 } else { 2 };
    if declared_segments != expected_segments {
        return Err(rle_error(format!(
            "RLE frame declares {declared_segments} segment(s), expected {expected_segments} for grayscale BitsAllocated={bits_allocated}"
        )));
    }
    let mut offsets = Vec::with_capacity(declared_segments);
    for i in 0..declared_segments {
        let offset = header[i + 1] as usize;
        if offset < RLE_HEADER_BYTES {
            return Err(rle_error(format!(
                "RLE segment {i} offset {offset} points inside the 64-byte header"
            )));
        }
        if offset > frame.len() {
            return Err(rle_error(format!(
                "RLE segment {i} offset {offset} is beyond the frame length {}",
                frame.len()
            )));
        }
        if let Some(&previous) = offsets.last()
            && offset <= previous
        {
            return Err(rle_error("RLE segment offsets must be strictly increasing"));
        }
        offsets.push(offset);
    }

    let mut segments: Vec<Vec<u8>> = Vec::with_capacity(declared_segments);
    for i in 0..declared_segments {
        let start = offsets[i];
        let end = offsets.get(i + 1).copied().unwrap_or(frame.len());
        let segment = frame
            .get(start..end)
            .ok_or_else(|| rle_error("RLE segment range is outside the frame"))?;
        segments.push(decode_packbits(segment, samples_per_frame)?);
    }

    let mut samples = Vec::with_capacity(samples_per_frame);
    match bits_allocated {
        8 => {
            let segment = &segments[0];
            for &byte in segment.iter().take(samples_per_frame) {
                samples.push(decode_sample(u32::from(byte), bits_stored, signed));
            }
        }
        16 => {
            let high_segment = &segments[0];
            let low_segment = &segments[1];
            for (&high, &low) in high_segment
                .iter()
                .zip(low_segment.iter())
                .take(samples_per_frame)
            {
                let raw = (u32::from(high) << 8) | u32::from(low);
                samples.push(decode_sample(raw, bits_stored, signed));
            }
        }
        _ => return Err(rle_error("unsupported BitsAllocated for RLE")),
    }
    if samples.len() != samples_per_frame {
        return Err(rle_error(
            "RLE segment decoded sample count does not match the expected frame size",
        ));
    }
    Ok(samples)
}

fn group_fragments<'a>(
    frames: usize,
    bot: &[u8],
    fragments: &'a [EncapsulatedFragment],
) -> Result<Vec<Vec<&'a [u8]>>, Error> {
    if !bot.len().is_multiple_of(4) {
        return Err(rle_error(format!(
            "RLE Basic Offset Table length {} is not a multiple of 4",
            bot.len()
        )));
    }
    if fragments.is_empty() {
        return Err(rle_error(
            "encapsulated RLE Pixel Data contains no pixel fragments",
        ));
    }
    let (chunks, _) = bot.as_chunks::<4>();
    let entries: Vec<u32> = chunks
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect();

    if entries.is_empty() {
        if frames == 1 {
            let all: Vec<&[u8]> = fragments.iter().map(|f| f.data.as_slice()).collect();
            return Ok(vec![all]);
        }
        if fragments.len() != frames {
            return Err(rle_error(format!(
                "encapsulated RLE Pixel Data has {} fragment(s) for {} frame(s) with an empty Basic Offset Table; expected one fragment per frame",
                fragments.len(),
                frames
            )));
        }
        return Ok(fragments.iter().map(|f| vec![f.data.as_slice()]).collect());
    }

    if entries.len() != frames {
        return Err(rle_error(format!(
            "RLE Basic Offset Table has {} entries, expected {} for NumberOfFrames",
            entries.len(),
            frames
        )));
    }
    if entries[0] != 0 {
        return Err(rle_error(format!(
            "first RLE Basic Offset Table entry must be 0, found {}",
            entries[0]
        )));
    }

    let mut starts: Vec<usize> = Vec::with_capacity(frames);
    for (frame_index, &entry) in entries.iter().enumerate() {
        let wanted = usize::try_from(entry)
            .map_err(|_| rle_error("RLE Basic Offset Table offset does not fit in memory"))?;
        let Some(index) = fragments.iter().position(|f| f.offset == wanted) else {
            return Err(rle_error(format!(
                "RLE Basic Offset Table entry {entry} for frame {frame_index} does not point to the start of a fragment item"
            )));
        };
        if let Some(&previous) = starts.last()
            && index <= previous
        {
            return Err(rle_error(
                "RLE Basic Offset Table entries must point to strictly increasing fragments",
            ));
        }
        starts.push(index);
    }

    let mut grouped: Vec<Vec<&[u8]>> = Vec::with_capacity(frames);
    for f in 0..frames {
        let start = starts[f];
        let end = starts.get(f + 1).copied().unwrap_or(fragments.len());
        if start >= end {
            return Err(rle_error(format!("RLE frame {f} has no fragments")));
        }
        grouped.push(
            fragments[start..end]
                .iter()
                .map(|frag| frag.data.as_slice())
                .collect(),
        );
    }
    Ok(grouped)
}

pub(crate) fn decode_rle_frames(
    frames: usize,
    samples_per_frame: usize,
    bits_allocated: u16,
    bits_stored: u16,
    signed: bool,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
) -> Result<Vec<Vec<i32>>, Error> {
    let grouped = group_fragments(frames, bot, fragments)?;
    let mut decoded = Vec::with_capacity(frames);
    for (frame_index, parts) in grouped.iter().enumerate() {
        let samples = decode_rle_grouped_frame(
            parts,
            samples_per_frame,
            bits_allocated,
            bits_stored,
            signed,
        )
        .map_err(|err| {
            if frames > 1 {
                Error::Parse(format!("RLE frame {frame_index}: {err}"))
            } else {
                err
            }
        })?;
        decoded.push(samples);
    }
    Ok(decoded)
}

fn decode_rle_grouped_frame(
    parts: &[&[u8]],
    samples_per_frame: usize,
    bits_allocated: u16,
    bits_stored: u16,
    signed: bool,
) -> Result<Vec<i32>, Error> {
    let total_len = parts.iter().try_fold(0usize, |acc, part| {
        acc.checked_add(part.len())
            .ok_or_else(|| rle_error("RLE frame fragment length overflow"))
    })?;
    let mut frame = Vec::with_capacity(total_len);
    for part in parts {
        frame.extend_from_slice(part);
    }
    decode_rle_frame(
        &frame,
        samples_per_frame,
        bits_allocated,
        bits_stored,
        signed,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn decode_rle_frames_selected<F>(
    frames: usize,
    samples_per_frame: usize,
    bits_allocated: u16,
    bits_stored: u16,
    signed: bool,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
    requested: &[usize],
    mut emit: F,
) -> Result<(), Error>
where
    F: FnMut(usize, Vec<i32>) -> Result<(), Error>,
{
    let grouped = group_fragments(frames, bot, fragments)?;
    for &frame_index in requested {
        let parts = grouped.get(frame_index).ok_or_else(|| {
            rle_error(format!(
                "RLE frame index {frame_index} is out of range 0..{frames}"
            ))
        })?;
        let samples = decode_rle_grouped_frame(
            parts,
            samples_per_frame,
            bits_allocated,
            bits_stored,
            signed,
        )
        .map_err(|err| {
            if frames > 1 {
                Error::Parse(format!("RLE frame {frame_index}: {err}"))
            } else {
                err
            }
        })?;
        emit(frame_index, samples)?;
    }
    Ok(())
}
