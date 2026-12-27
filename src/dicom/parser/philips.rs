//! The scale that an MR of Philips has in its private elements, besides the
//! one of the standard. In a file with one image it is outside of sequences, and
//! in one with many, in a private sequence of each frame.

use crate::error::Error;

use super::primitives::*;
use super::sequences::{
    MAX_NESTED_FG_ITEMS, SequenceContext, next_item_header, parse_sequence_from_header,
    skip_value_after_header,
};
use super::tags::*;
use super::types::Header;

/// The private block, with the number that Philips gives it. With another one,
/// which the standard allows, it is not looked for.
const TAG_CREATOR: Tag = (0x2005, 0x0010);
const TAG_INTERCEPT: Tag = (0x2005, 0x100D);
const TAG_SLOPE: Tag = (0x2005, 0x100E);
const CREATOR: &str = "Philips MR Imaging DD 001";
/// In the group of each frame.
pub(super) const TAG_FRAME_SEQUENCE: Tag = (0x2005, 0x140F);

pub(super) const fn is_scale_element(tag: Tag) -> bool {
    matches!(tag, TAG_CREATOR | TAG_INTERCEPT | TAG_SLOPE)
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct MrScale {
    /// Whether these elements are those of Philips: others may use the same
    /// numbers for something else.
    is_theirs: bool,
    slope: Option<f64>,
    intercept: Option<f64>,
}

impl MrScale {
    /// One of its elements. That of the maker goes before the others, as tags are
    /// in order.
    pub(super) fn take(&mut self, header: &Header, value: &[u8]) {
        if header.tag == TAG_CREATOR {
            let creator = decode_optional_text(value, "").ok().flatten();
            self.is_theirs = creator.as_deref() == Some(CREATOR);
        } else if self.is_theirs {
            let number = expect_vr(header, &[*b"FL"])
                .ok()
                .and_then(|()| value.first_chunk::<4>().filter(|_| value.len() == 4))
                .map(|bytes| f64::from(f32::from_bits(header.order.u32(*bytes))))
                .filter(|number| number.is_finite());
            match header.tag {
                TAG_SLOPE => self.slope = number,
                TAG_INTERCEPT => self.intercept = number,
                _ => {}
            }
        }
    }

    /// Slope and intercept, if there are both and they can be used.
    pub(super) fn whole(self) -> Option<[f64; 2]> {
        let slope = self.slope.filter(|slope| *slope > 0.0)?;
        Some([slope, self.intercept?])
    }
}

fn read_item(
    data: &[u8],
    pos: &mut usize,
    item_end: Option<usize>,
    ctx: SequenceContext,
) -> Result<MrScale, Error> {
    let mut scale = MrScale::default();
    let bound = item_end.unwrap_or(ctx.bound);
    while let Some(header) = next_item_header(data, pos, item_end, ctx, "private sequence")? {
        let start = *pos;
        skip_value_after_header(data, pos, bound, ctx.implicit, ctx.depth, &header)?;
        if is_scale_element(header.tag) && header.length != UNDEFINED_LENGTH {
            scale.take(&header, &data[start..*pos]);
        }
    }
    Ok(scale)
}

/// The scale of a frame, in the private sequence that begins at `pos`. What
/// cannot be read is as if it was not there: the image does not need it.
pub(super) fn scale_of_frame(
    data: &[u8],
    mut pos: usize,
    header: &Header,
    ctx: SequenceContext,
) -> Option<[f64; 2]> {
    if !ctx.implicit && header.vr != Some(*b"SQ") {
        return None;
    }
    let inside = SequenceContext {
        depth: ctx.depth + 1,
        max_items: MAX_NESTED_FG_ITEMS,
        ..ctx
    };
    let items = parse_sequence_from_header(data, &mut pos, header, inside, read_item);
    items.ok()?.first()?.whole()
}
