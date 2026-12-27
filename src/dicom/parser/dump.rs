//! Goes through all the elements of a file, one after another, without knowing
//! what they are for.

use crate::dicom::deflate::Inflater;
use crate::error::Error;

use super::primitives::{configured_decode_memory_budget, parse_error, read_header};
use super::sequences::{checked_item_len, peek_tag, read_u32};
use super::tags::{
    ByteOrder, MAX_SEQUENCE_DEPTH, TAG_ITEM, TAG_ITEM_DELIM, TAG_META_TS_UID, TAG_PIXEL_DATA,
    TAG_SEQ_DELIM, Tag, UNDEFINED_LENGTH,
};
use super::types::{Header, TransferSyntax};

/// The largest value of a deflated file that is held. 3 MB of one can be 3 GB,
/// and the texts and numbers that somebody reads are far smaller.
const MOST_HELD: usize = 1 << 20;

/// What there is in an element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Content<'a> {
    Value(&'a [u8]),
    /// One of so many bytes that it is only counted.
    Long(usize),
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

/// Where the elements are read from.
enum Source<'a> {
    Whole { data: &'a [u8], pos: usize },
    Deflated(Box<Inflater<'a>>),
}

impl Source<'_> {
    fn position(&self) -> usize {
        match self {
            Self::Whole { pos, .. } => *pos,
            Self::Deflated(inflater) => inflater.position(),
        }
    }

    /// The next bytes, without reading them: `want` or more, or all that are left.
    fn ahead(&mut self, want: usize) -> Result<&[u8], Error> {
        match self {
            Self::Whole { data, pos } => Ok(&data[*pos..]),
            Self::Deflated(inflater) => inflater.ahead(want),
        }
    }

    /// Reads bytes that `ahead` has given.
    fn advance(&mut self, count: usize) {
        match self {
            Self::Whole { pos, .. } => *pos += count,
            Self::Deflated(inflater) => inflater.advance(count),
        }
    }

    /// Whether there are so many bytes, which are read and not looked at.
    fn skip(&mut self, count: usize) -> Result<bool, Error> {
        match self {
            Self::Whole { data, pos } => {
                let is_there = count <= data.len() - *pos;
                if is_there {
                    *pos += count;
                }
                Ok(is_there)
            }
            Self::Deflated(inflater) => Ok(inflater.skip(count)? == count),
        }
    }

    /// Whether there are no more elements. Some copies fill files with zeros up
    /// to whole sectors.
    fn is_at_the_end(&mut self) -> Result<bool, Error> {
        let is_zero = |bytes: &[u8]| bytes.iter().all(|byte| *byte == 0);
        match self {
            Self::Whole { data, pos } => Ok(is_zero(&data[*pos..])),
            Self::Deflated(inflater) => {
                let ahead = inflater.ahead(8)?;
                if !is_zero(&ahead[..ahead.len().min(8)]) {
                    return Ok(false);
                }
                // No element begins like this, so there is no way back to need.
                let mut all = true;
                inflater.read(usize::MAX, |piece| all &= is_zero(piece))?;
                match all {
                    true => Ok(true),
                    false => Err(parse_error("there are zeros where an element should be")),
                }
            }
        }
    }
}

struct Walker<'w> {
    source: Source<'w>,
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
        source: Source::Whole {
            data: file,
            pos: 132,
        },
        order: ByteOrder::Little,
        is_sequence,
        visit: &mut |element| {
            if let (TAG_META_TS_UID, Content::Value(value)) = (element.tag, element.content) {
                syntax = value.to_vec();
            }
            visit(element)
        },
    };
    while meta.source.ahead(2)?.starts_with(&[0x02, 0x00]) {
        meta.element(Inside {
            end: file.len(),
            explicit: true,
            depth: 0,
        })?;
    }
    let start = meta.source.position();
    drop(meta);
    let uid = String::from_utf8_lossy(&syntax);
    let uid = uid.trim_matches(|ch: char| ch == '\0' || ch.is_whitespace());
    // Any other one is of compressed images, written as the usual one.
    let syntax = TransferSyntax::from_uid(uid).unwrap_or(TransferSyntax::ExplicitVrLittleEndian);
    let data = &file[start..];
    let (source, end) = match syntax.is_deflated() {
        // How long it is, is only known at its end.
        true => {
            let inflater = Inflater::new(data, configured_decode_memory_budget()?);
            (Source::Deflated(Box::new(inflater)), usize::MAX)
        }
        false => (Source::Whole { data, pos: 0 }, data.len()),
    };
    let mut body = Walker {
        source,
        order: syntax.byte_order(),
        is_sequence,
        visit,
    };
    let whole = Inside {
        end,
        explicit: syntax != TransferSyntax::ImplicitVrLittleEndian,
        depth: 0,
    };
    while !body.source.is_at_the_end()? {
        body.element(whole)?;
    }
    Ok(())
}

fn truncated() -> Error {
    parse_error("unexpected end of DICOM data (truncated element)")
}

impl Walker<'_> {
    /// The next bytes before `end`: `want` or more, or all that are left.
    fn ahead(&mut self, want: usize, end: usize) -> Result<&[u8], Error> {
        let room = end.saturating_sub(self.source.position());
        let ahead = self.source.ahead(want.min(room))?;
        Ok(&ahead[..ahead.len().min(room)])
    }

    fn header(&mut self, end: usize, explicit: bool) -> Result<Header, Error> {
        let order = self.order;
        // The longest one has twelve bytes.
        let ahead = self.ahead(12, end)?;
        let mut size = 0;
        let header = read_header(ahead, &mut size, ahead.len(), explicit, order)?;
        self.source.advance(size);
        Ok(header)
    }

    fn next_tag(&mut self, end: usize) -> Result<Tag, Error> {
        let order = self.order;
        let ahead = self.ahead(4, end)?;
        peek_tag(ahead, 0, ahead.len(), order)
    }

    /// The length after a tag that has been looked at, which is read too.
    fn item_length(&mut self, end: usize) -> Result<u32, Error> {
        let order = self.order;
        let ahead = self.ahead(8, end)?;
        let mut size = 4;
        let length = read_u32(ahead, &mut size, ahead.len(), order)?;
        self.source.advance(size);
        Ok(length)
    }

    /// Reads so many bytes, which are not looked at.
    fn skip(&mut self, length: usize, end: usize) -> Result<(), Error> {
        let fits = length <= end.saturating_sub(self.source.position());
        match fits && self.source.skip(length)? {
            true => Ok(()),
            false => Err(truncated()),
        }
    }

    /// Tells the value of an element, which is read.
    fn value(
        &mut self,
        tag: Tag,
        vr: Option<[u8; 2]>,
        length: usize,
        inside: Inside,
    ) -> Result<(), Error> {
        let Inside { end, depth, .. } = inside;
        if matches!(self.source, Source::Deflated(_)) && length > MOST_HELD {
            self.skip(length, end)?;
            return self.tell(tag, vr, depth, Content::Long(length));
        }
        if length > end.saturating_sub(self.source.position()) {
            return Err(truncated());
        }
        let ahead = self.source.ahead(length)?;
        (self.visit)(&Element {
            tag,
            vr,
            depth,
            content: Content::Value(ahead.get(..length).ok_or_else(truncated)?),
            is_big_endian: self.order == ByteOrder::Big,
        })?;
        self.source.advance(length);
        Ok(())
    }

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
        let header = self.header(end, explicit)?;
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
            return self.value(tag, vr, length, inside);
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
        self.source
            .position()
            .checked_add(length)
            .filter(|mine| *mine <= end)
            .ok_or_else(|| parse_error("sequence length exceeds enclosing bounds"))
    }

    /// Whether there is a delimiter here, which is read.
    fn delimiter(&mut self, wanted: Tag, end: usize) -> Result<bool, Error> {
        if self.next_tag(end)? != wanted {
            return Ok(false);
        }
        self.item_length(end)?;
        Ok(true)
    }

    fn items(&mut self, tag: Tag, is_open: bool, inside: Inside) -> Result<(), Error> {
        if inside.depth > MAX_SEQUENCE_DEPTH {
            return Err(parse_error(format!(
                "sequence nesting depth exceeds maximum of {MAX_SEQUENCE_DEPTH}"
            )));
        }
        let mut number = 0;
        while is_open || self.source.position() < inside.end {
            if is_open && self.delimiter(TAG_SEQ_DELIM, inside.end)? {
                break;
            }
            let found = self.next_tag(inside.end)?;
            if found != TAG_ITEM {
                return Err(parse_error(format!(
                    "expected sequence item tag (FFFE,E000), found ({:04X},{:04X})",
                    found.0, found.1
                )));
            }
            let length = self.item_length(inside.end)?;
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
                while self.source.position() < item.end {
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
            if self.next_tag(end)? != TAG_ITEM {
                return Err(parse_error("expected an item of the compressed pixel data"));
            }
            let length = self.item_length(end)?;
            let length = checked_item_len(length, "pixel data fragment")?;
            self.skip(length, end)?;

            count += 1;
            bytes += length;
        }
        Ok(Content::Pieces { count, bytes })
    }
}
