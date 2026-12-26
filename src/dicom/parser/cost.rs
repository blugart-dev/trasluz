//! What the parser will take for a data set that is not deflated, before it
//! reads it. A deflated one is charged while it is inflated (see `reduce`).
//!
//! An image of one pixel may have 65,535 frames, each with a description of a
//! kilobyte. Files like that wait for each other, whatever they come from;
//! those of a usual study never do.

use std::cell::Cell;

use crate::error::Error;
use crate::limits::{INFLATING, Permit};

use super::primitives::*;
use super::reduce::{ELEMENT_COST, TEXT_COST};
use super::sequences::*;
use super::tags::*;
use super::types::{FrameMetadata, FunctionalGroup, Header};

/// Data sets of less than this do not wait: all the threads together take
/// little.
const SMALL: usize = 4 * 1024 * 1024;

/// Memory of the frames that the parser has found so far.
#[derive(Default)]
struct Cost {
    frames: Cell<usize>,
    declared_frames: Cell<usize>,
    values: Cell<usize>,
}

impl Cost {
    fn total(&self) -> usize {
        let groups = self.frames.get() * size_of::<FunctionalGroup>();
        // They are resolved, and then copied for whoever asked.
        let frames = self.frames.get().max(self.declared_frames.get());
        groups + frames * 2 * size_of::<FrameMetadata>() + self.values.get()
    }

    /// Goes over the item of a frame, or over one inside it, as
    /// `parse_fg_item` does.
    fn item(
        &self,
        data: &[u8],
        pos: &mut usize,
        item_end: Option<usize>,
        ctx: SequenceContext,
    ) -> Result<(), Error> {
        while let Some(header) = next_item_header(data, pos, item_end, ctx, "functional group")? {
            if is_functional_group_field_sequence(header.tag) {
                let nested = SequenceContext {
                    depth: ctx.depth + 1,
                    max_items: MAX_NESTED_FG_ITEMS,
                    ..ctx
                };
                parse_sequence_from_header(data, pos, &header, nested, |data, pos, end, ctx| {
                    self.item(data, pos, end, ctx)
                })?;
                continue;
            }
            let start = *pos;
            skip_value_after_header(data, pos, ctx.bound, ctx.implicit, ctx.depth, &header)?;
            if largest_value(header.tag).is_some() {
                let value = &data[start..*pos];
                let texts = value.iter().filter(|byte| **byte == b'\\').count();
                let cost = ELEMENT_COST + value.len() + texts * TEXT_COST;
                self.values.set(self.values.get().saturating_add(cost));
            }
        }
        Ok(())
    }

    fn groups(
        &self,
        data: &[u8],
        pos: &mut usize,
        header: &Header,
        implicit: bool,
    ) -> Result<(), Error> {
        let ctx = SequenceContext {
            bound: data.len(),
            depth: 1,
            implicit,
            max_items: MAX_FRAMES,
            order: header.order,
        };
        parse_sequence_from_header(data, pos, header, ctx, |data, pos, end, ctx| {
            self.frames.set(self.frames.get() + 1);
            self.item(data, pos, end, ctx)
        })?;
        Ok(())
    }

    /// Goes over a data set up to where it can be read, as the parser does.
    fn data_set(
        &self,
        data: &[u8],
        mut pos: usize,
        implicit: bool,
        order: ByteOrder,
    ) -> Result<(), Error> {
        while pos < data.len() {
            let header = read_header(data, &mut pos, data.len(), !implicit, order)?;
            match header.tag {
                TAG_PIXEL_DATA if header.length == UNDEFINED_LENGTH => {
                    skip_fragments(data, &mut pos, order)?;
                }
                TAG_SHARED_FUNCTIONAL_GROUPS_SEQUENCE
                | TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE => {
                    self.groups(data, &mut pos, &header, implicit)?;
                }
                _ => {
                    let start = pos;
                    skip_value_after_header(data, &mut pos, data.len(), implicit, 0, &header)?;
                    if header.tag == TAG_NUMBER_OF_FRAMES
                        && let Ok(text) = decode_text(&data[start..pos])
                        && let Ok(number) = text.parse::<usize>()
                    {
                        self.declared_frames.set(number.min(MAX_FRAMES));
                    }
                }
            }
        }
        Ok(())
    }
}

fn skip_fragments(data: &[u8], pos: &mut usize, order: ByteOrder) -> Result<(), Error> {
    loop {
        let tag = read_tag(data, pos, data.len(), order)?;
        let length = read_u32(data, pos, data.len(), order)?;
        if tag != TAG_ITEM {
            return Ok(());
        }
        let length = checked_item_len(length, "encapsulated Pixel Data item")?;
        read_bytes(data, pos, length, data.len())?;
    }
}

/// Waits until there is room for what the parser makes of a data set. It is
/// to be held while that is in use.
pub(super) fn wait_for_room(
    data: &[u8],
    start: usize,
    implicit: bool,
    order: ByteOrder,
    memory_budget_bytes: usize,
) -> Result<Option<Permit<'static>>, Error> {
    let cost = Cost::default();
    // The parser says what is wrong with it, after reading as much as this.
    let _ = cost.data_set(data, start, implicit, order);
    let total = cost.total();
    if total > memory_budget_bytes {
        return Err(Error::over_limit(format!(
            "what the file says about its frames takes {total} bytes of memory, over the configured memory budget limit of {memory_budget_bytes} bytes"
        )));
    }
    Ok((total > SMALL).then(|| INFLATING.enter(total, memory_budget_bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(tag: Tag, vr: &[u8; 2], value: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for part in [tag.0, tag.1] {
            out.extend(part.to_le_bytes());
        }
        out.extend(vr);
        if is_long_vr(vr) {
            out.extend([0, 0]);
            out.extend((value.len() as u32).to_le_bytes());
        } else {
            out.extend((value.len() as u16).to_le_bytes());
        }
        out.extend(value);
        out
    }

    fn item(content: &[u8]) -> Vec<u8> {
        let length = (content.len() as u32).to_le_bytes();
        [&[0xFE, 0xFF, 0, 0xE0], &length[..], content].concat()
    }

    fn cost(data: &[u8]) -> usize {
        let cost = Cost::default();
        let _ = cost.data_set(data, 0, false, ByteOrder::Little);
        cost.total()
    }

    #[test]
    fn frames_and_their_values_are_counted_wherever_they_are() {
        let frame = 2 * size_of::<FrameMetadata>();
        let group = size_of::<FunctionalGroup>();
        let frames = element(TAG_NUMBER_OF_FRAMES, b"IS", b"30");
        assert_eq!(cost(&frames), 30 * frame);

        let time = element(TAG_CONTENT_TIME, b"TM", b"1200");
        let content = element(TAG_FRAME_CONTENT_SEQUENCE, b"SQ", &item(&time));
        let unused = element((0x0029, 0x1099), b"OB", &[0; 500]);
        let items = [item(&content), item(&unused), item(&[])].concat();
        let groups = element(TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE, b"SQ", &items);
        let expected = 3 * (frame + group) + ELEMENT_COST + 4;
        assert_eq!(cost(&groups), expected);

        // Compressed pixels before the groups do not hide them.
        let mut pixels = element(TAG_PIXEL_DATA, b"OB", &[]);
        pixels.truncate(8);
        pixels.extend(UNDEFINED_LENGTH.to_le_bytes());
        pixels.extend([item(&[]), item(&[1, 2])].concat());
        pixels.extend([0xFE, 0xFF, 0xDD, 0xE0, 0, 0, 0, 0]);
        assert_eq!(cost(&[pixels, groups.clone()].concat()), expected);

        // A cut one counts up to there.
        assert!(cost(&groups[..groups.len() - 8]) < expected);
        assert_eq!(cost(&unused), 0);
    }
}
