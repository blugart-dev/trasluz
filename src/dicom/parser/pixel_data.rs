use crate::dicom::rle::EncapsulatedFragment;
use crate::error::Error;

use super::details::{is_detail_sequence, take_detail_sequence};
use super::elements::parse_defined_element;
use super::functional_groups::{
    parse_dimension_index_item, parse_dimension_organization_item, parse_fg_item,
};
use super::metadata::is_known_non_image_sop_class;
use super::primitives::*;
use super::sequences::{
    SequenceContext, checked_item_len, is_top_level_sequence_tag, parse_sequence_from_header,
    read_u32, skip_sequence,
};
use super::tags::*;
use super::types::{PixelDataRaw, RawFields};

pub(super) fn parse_encapsulated_pixel_data(
    data: &[u8],
    pos: &mut usize,
    order: ByteOrder,
) -> Result<(Vec<u8>, Vec<EncapsulatedFragment>), Error> {
    let bound = data.len();
    let mut bot: Option<Vec<u8>> = None;
    let mut fragments: Vec<EncapsulatedFragment> = Vec::new();
    let mut fragment_region_start: Option<usize> = None;

    loop {
        if *pos >= bound {
            return Err(parse_error(
                "unterminated encapsulated Pixel Data: missing sequence delimitation item (FFFE,E0DD)",
            ));
        }
        if bound.saturating_sub(*pos) < 8 {
            return Err(parse_error(
                "truncated encapsulated Pixel Data: incomplete item header",
            ));
        }
        let item_start = *pos;
        let tag = read_tag(data, pos, bound, order)?;
        let length = read_u32(data, pos, bound, order)?;
        if tag == TAG_SEQ_DELIM {
            if length != 0 {
                return Err(parse_error(
                    "encapsulated Pixel Data sequence delimitation item must have length 0",
                ));
            }
            break;
        }
        if tag != TAG_ITEM {
            return Err(parse_error(format!(
                "expected item tag (FFFE,E000) in encapsulated Pixel Data, found ({:04X},{:04X})",
                tag.0, tag.1
            )));
        }
        if length == UNDEFINED_LENGTH {
            return Err(parse_error(
                "encapsulated Pixel Data items must have defined length",
            ));
        }
        let item_len = checked_item_len(length, "encapsulated Pixel Data item")?;
        let value = read_bytes(data, pos, item_len, bound)?;
        if bot.is_none() {
            if !item_len.is_multiple_of(4) {
                return Err(parse_error(format!(
                    "RLE Basic Offset Table length {item_len} is not a multiple of 4"
                )));
            }
            bot = Some(value.to_vec());
        } else {
            if fragments.len() >= MAX_RLE_FRAGMENTS {
                return Err(Error::over_limit(format!(
                    "encapsulated RLE Pixel Data fragment count exceeds the limit of {MAX_RLE_FRAGMENTS} fragments"
                )));
            }
            let region_start = *fragment_region_start.get_or_insert(item_start);
            let offset = item_start
                .checked_sub(region_start)
                .ok_or_else(|| parse_error("fragment offset underflow"))?;
            fragments.push(EncapsulatedFragment {
                offset,
                position: *pos - item_len,
                data: value.to_vec(),
            });
        }
    }

    let bot = bot.ok_or_else(|| {
        parse_error("encapsulated Pixel Data is missing the Basic Offset Table item")
    })?;
    Ok((bot, fragments))
}

pub(super) fn parse_dataset(
    data: &[u8],
    start: usize,
    implicit: bool,
    order: ByteOrder,
) -> Result<RawFields, Error> {
    let mut pos = start;
    let mut fields = RawFields::new();
    while pos < data.len() {
        let rest = &data[pos..];
        // Some copies fill files up to whole sectors. In a document, which
        // has no pixels, zeros in place of its end look almost the same: only
        // they would hardly begin where an element ends.
        let complete = fields.pixel_data.is_some()
            || fields.has_float_pixels
            || fields
                .sop_class_uid
                .as_deref()
                .is_some_and(is_known_non_image_sop_class)
                && !data[start..pos].ends_with(&[0, 0]);
        if complete && rest.iter().all(|byte| *byte == 0) {
            break;
        }
        if rest.starts_with(&[0; 8]) {
            // Implicit VR would take it for empty elements and lose what was
            // there, which may be the patient's name, without a word.
            return Err(parse_error(
                "the dataset has a gap filled with zeros instead of data elements",
            ));
        }
        let header = read_header(data, &mut pos, data.len(), !implicit, order)?;
        if header.tag.0 == 0xFFFE {
            return Err(parse_error(format!(
                "unexpected delimiter/item tag ({:04X},{:04X}) at top level of dataset",
                header.tag.0, header.tag.1
            )));
        }
        if header.tag == TAG_PIXEL_DATA {
            if header.vr.is_some() {
                expect_vr(&header, &[*b"OB", *b"OW"])?;
            }
            fields.pixel_data_ow = header.vr == Some(*b"OW");
            if header.length == UNDEFINED_LENGTH {
                let (bot, fragments) = parse_encapsulated_pixel_data(data, &mut pos, order)?;
                RawFields::set(
                    &mut fields.pixel_data,
                    PixelDataRaw::Encapsulated { bot, fragments },
                    header.tag,
                    "PixelData",
                )?;
                continue;
            }
            let len = checked_item_len(header.length, "PixelData")?;
            let offset = pos;
            let _ = read_bytes(data, &mut pos, len, data.len())?;
            RawFields::set(
                &mut fields.pixel_data,
                PixelDataRaw::Defined { offset, len },
                header.tag,
                "PixelData",
            )?;
            continue;
        }
        if header.tag == TAG_MODALITY_LUT_SEQUENCE {
            fields.has_modality_lut_sequence = true;
        }
        if matches!(
            header.tag,
            TAG_FLOAT_PIXEL_DATA | TAG_DOUBLE_FLOAT_PIXEL_DATA
        ) {
            fields.has_float_pixels = true;
        }
        if header.tag == TAG_SHARED_FUNCTIONAL_GROUPS_SEQUENCE
            || header.tag == TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE
        {
            fields.has_enhanced_functional_groups = true;
        }
        if header.tag == TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE {
            fields.seen_per_frame_functional_groups = true;
        }
        if is_top_level_sequence_tag(header.tag) {
            let (max_items, what) = match header.tag {
                TAG_SHARED_FUNCTIONAL_GROUPS_SEQUENCE => (1, "SharedFunctionalGroupsSequence"),
                TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE => {
                    (MAX_FRAMES, "PerFrameFunctionalGroupsSequence")
                }
                TAG_DIMENSION_INDEX_SEQUENCE => (MAX_DIMENSION_INDICES, "DimensionIndexSequence"),
                _ => (MAX_DIMENSION_INDICES, "DimensionOrganizationSequence"),
            };
            let ctx = SequenceContext {
                bound: data.len(),
                depth: 1,
                implicit,
                max_items,
                order,
            };
            match header.tag {
                TAG_SHARED_FUNCTIONAL_GROUPS_SEQUENCE => {
                    if fields.shared_functional_groups.is_some() {
                        return Err(parse_error(
                            "duplicate SharedFunctionalGroupsSequence (5200,9229)",
                        ));
                    }
                    let mut items =
                        parse_sequence_from_header(data, &mut pos, &header, ctx, parse_fg_item)?;
                    fields.shared_functional_groups = items.pop();
                }
                TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE => {
                    if !fields.per_frame_functional_groups.is_empty() {
                        return Err(parse_error(
                            "duplicate PerFrameFunctionalGroupsSequence (5200,9230)",
                        ));
                    }
                    fields.per_frame_functional_groups =
                        parse_sequence_from_header(data, &mut pos, &header, ctx, parse_fg_item)?;
                }
                TAG_DIMENSION_INDEX_SEQUENCE => {
                    if !fields.dimension_indices.is_empty() {
                        return Err(parse_error("duplicate DimensionIndexSequence (0020,9222)"));
                    }
                    fields.dimension_indices = parse_sequence_from_header(
                        data,
                        &mut pos,
                        &header,
                        ctx,
                        parse_dimension_index_item,
                    )?;
                }
                TAG_DIMENSION_ORGANIZATION_SEQUENCE => {
                    if !fields.dimension_organization_uids.is_empty() {
                        return Err(parse_error(
                            "duplicate DimensionOrganizationSequence (0020,9221)",
                        ));
                    }
                    fields.dimension_organization_uids = parse_sequence_from_header(
                        data,
                        &mut pos,
                        &header,
                        ctx,
                        parse_dimension_organization_item,
                    )?;
                }
                _ => {
                    return Err(parse_error(format!(
                        "internal error: unhandled known sequence {what}"
                    )));
                }
            }
            continue;
        }
        if is_detail_sequence(header.tag)
            && take_detail_sequence(&mut fields, data, &mut pos, &header, implicit)
        {
            continue;
        }
        let explicit_sq = !implicit && header.vr == Some(*b"SQ");
        if explicit_sq {
            if header.length == UNDEFINED_LENGTH {
                skip_sequence(data, &mut pos, data.len(), false, 1, true, order)?;
            } else {
                let len = checked_item_len(header.length, "sequence value")?;
                let value_end = pos
                    .checked_add(len)
                    .ok_or_else(|| parse_error("sequence value length overflow"))?;
                if value_end > data.len() {
                    return Err(parse_error("sequence value length exceeds end of file"));
                }
                skip_sequence(data, &mut pos, value_end, false, 1, false, order)?;
                if pos != value_end {
                    return Err(parse_error(
                        "sequence items do not fill the declared sequence length",
                    ));
                }
            }
            continue;
        }
        if implicit && header.length == UNDEFINED_LENGTH {
            skip_sequence(data, &mut pos, data.len(), true, 1, true, order)?;
            continue;
        }
        if !implicit && header.vr == Some(*b"UN") && header.length == UNDEFINED_LENGTH {
            skip_sequence(data, &mut pos, data.len(), true, 1, true, order)?;
            continue;
        }
        if header.length == UNDEFINED_LENGTH {
            return Err(parse_error(format!(
                "undefined length is not allowed for non-sequence element ({:04X},{:04X})",
                header.tag.0, header.tag.1
            )));
        }
        let len = checked_item_len(header.length, "element")?;
        let value = read_bytes(data, &mut pos, len, data.len())?;
        parse_defined_element(&mut fields, &header, value)?;
    }
    Ok(fields)
}
