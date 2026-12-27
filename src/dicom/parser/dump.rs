//! Goes through all the elements of a file, one after another, without knowing
//! what they are for.

use std::borrow::Cow;

use crate::dicom::deflate::inflate_raw;
use crate::error::Error;

use super::primitives::{configured_decode_memory_budget, parse_error, read_bytes, read_header};
use super::sequences::{checked_item_len, peek_tag, read_u32};
use super::tags::{
    ByteOrder, MAX_SEQUENCE_DEPTH, TAG_ITEM, TAG_ITEM_DELIM, TAG_META_TS_UID, TAG_PIXEL_DATA,
    TAG_SEQ_DELIM, Tag, UNDEFINED_LENGTH,
};
use super::types::TransferSyntax;

/// What there is in an element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Content<'a> {
    Value(&'a [u8]),
    /// Its items come next, one level deeper.
    Sequence,
    /// This item of the last sequence, from 1. Its elements come next.
    Item(usize),
    /// Compressed images, in so many pieces with so many bytes.
    Pieces {
        count: usize,
        bytes: usize,
    },
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Element<'a> {
    pub(crate) tag: Tag,
    /// Nothing if the file does not say it.
    pub(crate) vr: Option<[u8; 2]>,
    /// In how many sequences it is.
    pub(crate) depth: usize,
    pub(crate) content: Content<'a>,
    pub(crate) is_big_endian: bool,
}

struct Walker<'w> {
    data: &'w [u8],
    pos: usize,
    order: ByteOrder,
    is_sequence: &'w dyn Fn(Tag) -> bool,
    visit: &'w mut dyn FnMut(&Element<'_>) -> Result<(), Error>,
}

/// How the elements of a data set are written, up to where and how deep.
#[derive(Clone, Copy)]
struct Inside {
    end: usize,
    explicit: bool,
    depth: usize,
}

/// Tells `visit` each element of a DICOM file, in its order. `is_sequence` says
/// it of an element in a file that does not. If the file is broken, what is
/// before has been told.
pub(crate) fn walk(
    file: &[u8],
    is_sequence: &dyn Fn(Tag) -> bool,
    visit: &mut dyn FnMut(&Element<'_>) -> Result<(), Error>,
) -> Result<(), Error> {
    if file.get(128..132) != Some(b"DICM") {
        return Err(parse_error(
            "not a DICOM Part 10 file: missing DICM magic at byte offset 128",
        ));
    }
    let mut syntax = Vec::new();
    let mut meta = Walker {
        data: file,
        pos: 132,
        order: ByteOrder::Little,
        is_sequence,
        visit: &mut |element| {
            if let (TAG_META_TS_UID, Content::Value(value)) = (element.tag, element.content) {
                syntax = value.to_vec();
            }
            visit(element)
        },
    };
    while meta.data[meta.pos..].starts_with(&[0x02, 0x00]) {
        meta.element(Inside {
            end: file.len(),
            explicit: true,
            depth: 0,
        })?;
    }
    let start = meta.pos;
    let uid = String::from_utf8_lossy(&syntax);
    let uid = uid.trim_matches(|ch: char| ch == '\0' || ch.is_whitespace());
    // Any other one is of compressed images, written as the usual one.
    let syntax = TransferSyntax::from_uid(uid).unwrap_or(TransferSyntax::ExplicitVrLittleEndian);
    let data = match syntax.is_deflated() {
        true => Cow::Owned(inflate_raw(
            &file[start..],
            configured_decode_memory_budget()?,
        )?),
        false => Cow::Borrowed(&file[start..]),
    };
    let mut body = Walker {
        data: &data,
        pos: 0,
        order: syntax.byte_order(),
        is_sequence,
        visit,
    };
    let whole = Inside {
        end: data.len(),
        explicit: syntax != TransferSyntax::ImplicitVrLittleEndian,
        depth: 0,
    };
    while body.pos < data.len() {
        // Some copies fill files up to whole sectors.
        if data[body.pos..].iter().all(|byte| *byte == 0) {
            break;
        }
        body.element(whole)?;
    }
    Ok(())
}

impl Walker<'_> {
    fn tell(
        &mut self,
        tag: Tag,
        vr: Option<[u8; 2]>,
        depth: usize,
        content: Content<'_>,
    ) -> Result<(), Error> {
        (self.visit)(&Element {
            tag,
            vr,
            depth,
            content,
            is_big_endian: self.order == ByteOrder::Big,
        })
    }

    fn element(&mut self, inside: Inside) -> Result<(), Error> {
        let Inside {
            end,
            explicit,
            depth,
        } = inside;
        let header = read_header(self.data, &mut self.pos, end, explicit, self.order)?;
        let (tag, vr) = (header.tag, header.vr);
        if tag.0 == 0xFFFE {
            return Err(parse_error(format!(
                "unexpected delimiter/item tag ({:04X},{:04X}) inside a dataset",
                tag.0, tag.1
            )));
        }
        let is_open = header.length == UNDEFINED_LENGTH;
        if is_open && tag == TAG_PIXEL_DATA {
            let content = self.pieces(end)?;
            return self.tell(tag, vr, depth, content);
        }
        let is_sequence = match vr {
            Some(vr) => vr == *b"SQ" || is_open && vr == *b"UN",
            None => is_open || (self.is_sequence)(tag),
        };
        if !is_sequence {
            if is_open {
                return Err(parse_error(format!(
                    "undefined length is not allowed for non-sequence element ({:04X},{:04X})",
                    tag.0, tag.1
                )));
            }
            let length = checked_item_len(header.length, "element value")?;
            let data = self.data;
            let value = read_bytes(data, &mut self.pos, length, end)?;
            return self.tell(tag, vr, depth, Content::Value(value));
        }
        self.tell(tag, vr, depth, Content::Sequence)?;
        let end = self.end_of(header.length, end)?;
        self.items(
            tag,
            is_open,
            Inside {
                end,
                // What a program did not know is written as in Implicit VR.
                explicit: vr == Some(*b"SQ"),
                depth: depth + 1,
            },
        )
    }

    fn end_of(&self, length: u32, end: usize) -> Result<usize, Error> {
        if length == UNDEFINED_LENGTH {
            return Ok(end);
        }
        let length = checked_item_len(length, "sequence")?;
        self.pos
            .checked_add(length)
            .filter(|mine| *mine <= end)
            .ok_or_else(|| parse_error("sequence length exceeds enclosing bounds"))
    }

    /// Whether there is a delimiter here, which is read.
    fn delimiter(&mut self, wanted: Tag, end: usize) -> Result<bool, Error> {
        if peek_tag(self.data, self.pos, end, self.order)? != wanted {
            return Ok(false);
        }
        self.pos += 4;
        read_u32(self.data, &mut self.pos, end, self.order)?;
        Ok(true)
    }

    fn items(&mut self, tag: Tag, is_open: bool, inside: Inside) -> Result<(), Error> {
        if inside.depth > MAX_SEQUENCE_DEPTH {
            return Err(parse_error(format!(
                "sequence nesting depth exceeds maximum of {MAX_SEQUENCE_DEPTH}"
            )));
        }
        let mut number = 0;
        while is_open || self.pos < inside.end {
            if is_open && self.delimiter(TAG_SEQ_DELIM, inside.end)? {
                break;
            }
            let found = peek_tag(self.data, self.pos, inside.end, self.order)?;
            if found != TAG_ITEM {
                return Err(parse_error(format!(
                    "expected sequence item tag (FFFE,E000), found ({:04X},{:04X})",
                    found.0, found.1
                )));
            }
            self.pos += 4;
            let length = read_u32(self.data, &mut self.pos, inside.end, self.order)?;
            let item = Inside {
                end: self.end_of(length, inside.end)?,
                ..inside
            };
            number += 1;
            self.tell(tag, None, inside.depth, Content::Item(number))?;
            if length == UNDEFINED_LENGTH {
                while !self.delimiter(TAG_ITEM_DELIM, item.end)? {
                    self.element(item)?;
                }
            } else {
                while self.pos < item.end {
                    self.element(item)?;
                }
            }
        }
        Ok(())
    }

    /// The pieces of the compressed images, which are only counted. The first
    /// one is a table.
    fn pieces(&mut self, end: usize) -> Result<Content<'static>, Error> {
        let (mut count, mut bytes) = (0, 0);
        while !self.delimiter(TAG_SEQ_DELIM, end)? {
            if peek_tag(self.data, self.pos, end, self.order)? != TAG_ITEM {
                return Err(parse_error("expected an item of the compressed pixel data"));
            }
            self.pos += 4;
            let length = read_u32(self.data, &mut self.pos, end, self.order)?;
            let length = checked_item_len(length, "pixel data fragment")?;
            read_bytes(self.data, &mut self.pos, length, end)?;
            count += 1;
            bytes += length;
        }
        Ok(Content::Pieces { count, bytes })
    }
}
