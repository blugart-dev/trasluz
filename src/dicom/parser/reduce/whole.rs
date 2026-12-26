//! Deflated files of many frames, for who wants them one by one in any order.
//!
//! What is deflated can only be read from its start: each frame would cost
//! those before it.

use crate::dicom::parser::api::part10_syntax;
use crate::dicom::parser::types::TransferSyntax;

use super::*;

/// Larger ones are read from the start each time.
const LARGEST_WHOLE: usize = 512 * 1024 * 1024;

/// The same images in a file that is not deflated. `None` if `file` is not
/// deflated, has only one frame, or has anything odd: then it is read as it is,
/// and the error is the one of always.
pub(crate) fn whole_file(file: &[u8]) -> Option<Vec<u8>> {
    let (syntax, start) = part10_syntax(file).ok()?;
    if !syntax.is_deflated() {
        return None;
    }
    let budget = configured_decode_memory_budget().ok()?;
    let (mut reducer, pixels, _permit) = read_deflated(&file[start..], budget, Keep::Image);
    let (header, _) = pixels.ok()??;
    let end = reducer
        .value_end(header.tag, header.length, usize::MAX)
        .ok()?;
    let length = end - reducer.source.position();
    let elements = std::mem::take(&mut reducer.kept);
    let fields = parse_dataset(&elements, 0, false, ByteOrder::Little).ok()?;
    let has_place = length <= fields.most_pixel_bytes()?.checked_add(SPARE_PIXEL_BYTES)?;
    if fields.number_of_frames.unwrap_or(1) < 2 || !has_place || length > LARGEST_WHOLE {
        return None;
    }

    let syntax = TransferSyntax::ExplicitVrLittleEndian.uid();
    reducer.kept = Vec::with_capacity(256 + elements.len() + length);
    reducer.kept.resize(128, 0);
    reducer.kept.extend(b"DICM");
    let padded = syntax.len().next_multiple_of(2);
    reducer.put_header(TAG_META_TS_UID, Some(*b"UI"), padded as u32);
    reducer.kept.extend(syntax.bytes());
    reducer.kept.resize(132 + 8 + padded, 0);
    reducer.kept.extend(elements);
    reducer.put_header(header.tag, header.vr, header.length);
    reducer.copy(length).ok()?;
    Some(reducer.kept)
}
