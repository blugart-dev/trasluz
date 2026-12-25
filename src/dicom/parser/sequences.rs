use crate::error::Error;

use super::primitives::*;
use super::tags::*;
use super::types::Header;

pub(super) fn peek_tag(
    data: &[u8],
    pos: usize,
    bound: usize,
    order: ByteOrder,
) -> Result<Tag, Error> {
    let end = pos
        .checked_add(4)
        .ok_or_else(|| parse_error("tag offset overflow"))?;
    if end > bound || end > data.len() {
        return Err(parse_error("unexpected end of DICOM data (truncated tag)"));
    }
    let bytes = data
        .get(pos..end)
        .ok_or_else(|| parse_error("unexpected end of DICOM data (truncated tag)"))?;
    Ok((
        order.u16([bytes[0], bytes[1]]),
        order.u16([bytes[2], bytes[3]]),
    ))
}

pub(super) fn read_u32(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    order: ByteOrder,
) -> Result<u32, Error> {
    let bytes = read_bytes(data, pos, 4, bound)?;
    Ok(order.u32([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

pub(super) fn checked_item_len(length: u32, what: &str) -> Result<usize, Error> {
    usize::try_from(length)
        .map_err(|_| parse_error(format!("{what} length does not fit in memory")))
}

pub(super) fn skip_dataset_elements(
    data: &[u8],
    pos: &mut usize,
    end: usize,
    implicit: bool,
    depth: usize,
    order: ByteOrder,
) -> Result<(), Error> {
    while *pos < end {
        let tag = peek_tag(data, *pos, end, order)?;
        if tag.0 == 0xFFFE {
            return Err(parse_error(format!(
                "unexpected delimiter/item tag ({:04X},{:04X}) inside a sequence item dataset",
                tag.0, tag.1
            )));
        }
        skip_element(data, pos, end, implicit, depth, order)?;
    }
    Ok(())
}

pub(super) fn skip_undefined_item(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    implicit: bool,
    depth: usize,
    order: ByteOrder,
) -> Result<(), Error> {
    loop {
        if *pos >= bound {
            return Err(parse_error(
                "unterminated undefined-length sequence item: missing item delimitation item (FFFE,E00D)",
            ));
        }
        if bound.saturating_sub(*pos) < 8 {
            return Err(parse_error(
                "truncated undefined-length sequence item: incomplete header",
            ));
        }
        let tag = peek_tag(data, *pos, bound, order)?;
        if tag == TAG_ITEM_DELIM {
            let _ = read_tag(data, pos, bound, order)?;
            let length = read_u32(data, pos, bound, order)?;
            if length != 0 {
                return Err(parse_error(
                    "item delimitation item (FFFE,E00D) must have length 0",
                ));
            }
            return Ok(());
        }
        if tag == TAG_SEQ_DELIM {
            return Err(parse_error(
                "unexpected sequence delimitation item (FFFE,E0DD) inside an undefined-length item",
            ));
        }
        if tag == TAG_ITEM {
            return Err(parse_error(
                "unexpected item tag (FFFE,E000) inside an undefined-length item",
            ));
        }
        skip_element(data, pos, bound, implicit, depth, order)?;
    }
}

pub(super) fn skip_element(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    implicit: bool,
    depth: usize,
    order: ByteOrder,
) -> Result<(), Error> {
    let header = read_header(data, pos, bound, !implicit, order)?;
    if header.tag.0 == 0xFFFE {
        return Err(parse_error(format!(
            "unexpected delimiter/item tag ({:04X},{:04X}) inside a dataset",
            header.tag.0, header.tag.1
        )));
    }
    skip_value_after_header(data, pos, bound, implicit, depth, &header)
}

pub(super) fn skip_value_after_header(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    implicit: bool,
    depth: usize,
    header: &Header,
) -> Result<(), Error> {
    let order = header.order;
    let explicit_sq = !implicit && header.vr == Some(*b"SQ");
    if explicit_sq {
        if header.length == UNDEFINED_LENGTH {
            skip_sequence(data, pos, bound, false, depth + 1, true, order)
        } else {
            let value_len = checked_item_len(header.length, "sequence value")?;
            let value_end = pos
                .checked_add(value_len)
                .ok_or_else(|| parse_error("sequence value length overflow"))?;
            if value_end > bound {
                return Err(parse_error(
                    "sequence value length exceeds enclosing element bounds",
                ));
            }
            skip_sequence(data, pos, value_end, false, depth + 1, false, order)?;
            if *pos != value_end {
                return Err(parse_error(
                    "sequence items do not fill the declared sequence length",
                ));
            }
            Ok(())
        }
    } else if (implicit || header.vr == Some(*b"UN")) && header.length == UNDEFINED_LENGTH {
        skip_sequence(data, pos, bound, true, depth + 1, true, order)
    } else if header.length == UNDEFINED_LENGTH {
        Err(parse_error(format!(
            "undefined length is not allowed for non-sequence element ({:04X},{:04X})",
            header.tag.0, header.tag.1
        )))
    } else {
        let value_len = checked_item_len(header.length, "element value")?;
        let value_end = pos
            .checked_add(value_len)
            .ok_or_else(|| parse_error("element value length overflow"))?;
        if value_end > bound {
            return Err(parse_error("element value length exceeds enclosing bounds"));
        }
        *pos = value_end;
        Ok(())
    }
}

pub(super) fn skip_sequence(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    implicit: bool,
    depth: usize,
    undefined: bool,
    order: ByteOrder,
) -> Result<(), Error> {
    if depth > MAX_SEQUENCE_DEPTH {
        return Err(parse_error(format!(
            "sequence nesting depth exceeds maximum of {MAX_SEQUENCE_DEPTH}"
        )));
    }
    loop {
        if *pos == bound {
            if undefined {
                return Err(parse_error(
                    "unterminated undefined-length sequence: missing sequence delimitation item (FFFE,E0DD)",
                ));
            }
            return Ok(());
        }
        if *pos > bound || bound.saturating_sub(*pos) < 8 {
            return Err(parse_error("truncated sequence: incomplete item header"));
        }
        let tag = peek_tag(data, *pos, bound, order)?;
        if tag == TAG_SEQ_DELIM {
            let _ = read_tag(data, pos, bound, order)?;
            let length = read_u32(data, pos, bound, order)?;
            if !undefined {
                return Err(parse_error(
                    "sequence delimitation item (FFFE,E0DD) is not allowed inside a defined-length sequence",
                ));
            }
            if length != 0 {
                return Err(parse_error(
                    "sequence delimitation item (FFFE,E0DD) must have length 0",
                ));
            }
            return Ok(());
        }
        if tag != TAG_ITEM {
            return Err(parse_error(format!(
                "expected sequence item tag (FFFE,E000), found ({:04X},{:04X})",
                tag.0, tag.1
            )));
        }
        let _ = read_tag(data, pos, bound, order)?;
        let length = read_u32(data, pos, bound, order)?;
        if length == UNDEFINED_LENGTH {
            skip_undefined_item(data, pos, bound, implicit, depth, order)?;
        } else {
            let item_len = checked_item_len(length, "sequence item")?;
            let item_end = pos
                .checked_add(item_len)
                .ok_or_else(|| parse_error("sequence item length overflow"))?;
            if item_end > bound {
                return Err(parse_error(
                    "sequence item length exceeds enclosing sequence bounds",
                ));
            }
            skip_dataset_elements(data, pos, item_end, implicit, depth, order)?;
            if *pos != item_end {
                return Err(parse_error(
                    "item elements do not fill the declared item length",
                ));
            }
        }
    }
}

pub(super) const MAX_NESTED_FG_ITEMS: usize = 16;

#[derive(Debug, Clone, Copy)]
pub(super) struct SequenceContext {
    pub(super) bound: usize,
    pub(super) depth: usize,
    pub(super) implicit: bool,
    pub(super) max_items: usize,
    pub(super) order: ByteOrder,
}

pub(super) fn is_functional_group_field_sequence(tag: Tag) -> bool {
    matches!(
        tag,
        TAG_PIXEL_MEASURES_SEQUENCE
            | TAG_PLANE_POSITION_SEQUENCE
            | TAG_PLANE_ORIENTATION_SEQUENCE
            | TAG_PIXEL_VALUE_TRANSFORMATION_SEQUENCE
            | TAG_FRAME_VOI_LUT_SEQUENCE
            | TAG_FRAME_CONTENT_SEQUENCE
            | TAG_MR_ECHO_SEQUENCE
            | TAG_MR_DIFFUSION_SEQUENCE
            | TAG_MR_IMAGE_FRAME_TYPE_SEQUENCE
    )
}

pub(super) fn is_top_level_sequence_tag(tag: Tag) -> bool {
    matches!(
        tag,
        TAG_SHARED_FUNCTIONAL_GROUPS_SEQUENCE
            | TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE
            | TAG_DIMENSION_INDEX_SEQUENCE
            | TAG_DIMENSION_ORGANIZATION_SEQUENCE
    )
}

pub(super) fn parse_sequence_items<T>(
    data: &[u8],
    pos: &mut usize,
    ctx: SequenceContext,
    undefined: bool,
    mut parse_item: impl FnMut(&[u8], &mut usize, Option<usize>, SequenceContext) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    if ctx.depth > MAX_SEQUENCE_DEPTH {
        return Err(parse_error(format!(
            "sequence nesting depth exceeds maximum of {MAX_SEQUENCE_DEPTH}"
        )));
    }
    let mut items = Vec::new();
    loop {
        if *pos == ctx.bound {
            if undefined {
                return Err(parse_error(
                    "unterminated undefined-length sequence: missing sequence delimitation item (FFFE,E0DD)",
                ));
            }
            return Ok(items);
        }
        if *pos > ctx.bound || ctx.bound.saturating_sub(*pos) < 8 {
            return Err(parse_error("truncated sequence: incomplete item header"));
        }
        let tag = peek_tag(data, *pos, ctx.bound, ctx.order)?;
        if tag == TAG_SEQ_DELIM {
            let _ = read_tag(data, pos, ctx.bound, ctx.order)?;
            let length = read_u32(data, pos, ctx.bound, ctx.order)?;
            if !undefined {
                return Err(parse_error(
                    "sequence delimitation item (FFFE,E0DD) is not allowed inside a defined-length sequence",
                ));
            }
            if length != 0 {
                return Err(parse_error(
                    "sequence delimitation item (FFFE,E0DD) must have length 0",
                ));
            }
            return Ok(items);
        }
        if tag != TAG_ITEM {
            return Err(parse_error(format!(
                "expected sequence item tag (FFFE,E000), found ({:04X},{:04X})",
                tag.0, tag.1
            )));
        }
        let _ = read_tag(data, pos, ctx.bound, ctx.order)?;
        let length = read_u32(data, pos, ctx.bound, ctx.order)?;
        if items.len() >= ctx.max_items {
            return Err(Error::over_limit(format!(
                "sequence item count exceeds the limit of {}",
                ctx.max_items
            )));
        }
        if length == UNDEFINED_LENGTH {
            let item = parse_item(data, pos, None, ctx)?;
            items.push(item);
        } else {
            let item_len = checked_item_len(length, "sequence item")?;
            let item_end = pos
                .checked_add(item_len)
                .ok_or_else(|| parse_error("sequence item length overflow"))?;
            if item_end > ctx.bound || item_end > data.len() {
                return Err(parse_error(
                    "sequence item length exceeds enclosing sequence bounds",
                ));
            }
            let mut item_pos = *pos;
            let item = parse_item(data, &mut item_pos, Some(item_end), ctx)?;
            if item_pos != item_end {
                return Err(parse_error(
                    "item elements do not fill the declared item length",
                ));
            }
            *pos = item_end;
            items.push(item);
        }
    }
}

pub(super) fn parse_sequence_from_header<T>(
    data: &[u8],
    pos: &mut usize,
    header: &Header,
    ctx: SequenceContext,
    parse_item: impl FnMut(&[u8], &mut usize, Option<usize>, SequenceContext) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    let seq_implicit = if ctx.implicit {
        true
    } else {
        match header.vr {
            Some(vr) if vr == *b"SQ" => false,
            Some(vr) if vr == *b"UN" => true,
            Some(vr) => {
                return Err(parse_error(format!(
                    "unexpected VR {} for sequence tag ({:04X},{:04X})",
                    String::from_utf8_lossy(&vr),
                    header.tag.0,
                    header.tag.1
                )));
            }
            None => true,
        }
    };
    let seq_ctx = SequenceContext {
        bound: ctx.bound,
        depth: ctx.depth,
        implicit: seq_implicit,
        max_items: ctx.max_items,
        order: ctx.order,
    };
    if header.length == UNDEFINED_LENGTH {
        parse_sequence_items(data, pos, seq_ctx, true, parse_item)
    } else {
        let len = checked_item_len(header.length, "sequence value")?;
        let value_end = pos
            .checked_add(len)
            .ok_or_else(|| parse_error("sequence value length overflow"))?;
        if value_end > ctx.bound || value_end > data.len() {
            return Err(parse_error(
                "sequence value length exceeds enclosing element bounds",
            ));
        }
        let bounded = SequenceContext {
            bound: value_end,
            ..seq_ctx
        };
        let items = parse_sequence_items(data, pos, bounded, false, parse_item)?;
        if *pos != value_end {
            return Err(parse_error(
                "sequence items do not fill the declared sequence length",
            ));
        }
        Ok(items)
    }
}

pub(super) fn next_item_header(
    data: &[u8],
    pos: &mut usize,
    item_end: Option<usize>,
    ctx: SequenceContext,
    what: &str,
) -> Result<Option<Header>, Error> {
    if let Some(end) = item_end {
        if *pos == end {
            return Ok(None);
        }
        if *pos > end {
            return Err(parse_error(format!(
                "{what} item overran its declared length"
            )));
        }
        if end.saturating_sub(*pos) < 4 {
            return Err(parse_error(format!(
                "truncated element tag inside {what} item"
            )));
        }
        let tag = peek_tag(data, *pos, end, ctx.order)?;
        if tag.0 == 0xFFFE {
            return Err(parse_error(format!(
                "unexpected delimiter/item tag ({:04X},{:04X}) inside {what} item",
                tag.0, tag.1
            )));
        }
        let header = read_header(data, pos, end, !ctx.implicit, ctx.order)?;
        return Ok(Some(header));
    }
    if *pos >= ctx.bound {
        return Err(parse_error(
            "unterminated undefined-length sequence item: missing item delimitation item (FFFE,E00D)",
        ));
    }
    if ctx.bound.saturating_sub(*pos) < 8 {
        return Err(parse_error(
            "truncated undefined-length sequence item: incomplete header",
        ));
    }
    let tag = peek_tag(data, *pos, ctx.bound, ctx.order)?;
    if tag == TAG_ITEM_DELIM {
        let _ = read_tag(data, pos, ctx.bound, ctx.order)?;
        let length = read_u32(data, pos, ctx.bound, ctx.order)?;
        if length != 0 {
            return Err(parse_error(
                "item delimitation item (FFFE,E00D) must have length 0",
            ));
        }
        return Ok(None);
    }
    if tag == TAG_SEQ_DELIM {
        return Err(parse_error(
            "unexpected sequence delimitation item (FFFE,E0DD) inside an undefined-length item",
        ));
    }
    if tag == TAG_ITEM {
        return Err(parse_error(
            "unexpected item tag (FFFE,E000) inside an undefined-length item",
        ));
    }
    let header = read_header(data, pos, ctx.bound, !ctx.implicit, ctx.order)?;
    Ok(Some(header))
}
