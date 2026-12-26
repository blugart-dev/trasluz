//! Compressed data sets, read without ever holding them whole.
//!
//! A small file can inflate to gigabytes of elements that nobody looks at. So
//! a compressed data set is read once, from start to end, and only what the
//! parser uses is kept, as a data set of its own. The rest is checked as the
//! parser would, and forgotten.

use crate::dicom::deflate::{Inflater, MAX_RATIO};
use crate::error::Error;
use crate::limits::{INFLATING, Permit};

use super::metadata::is_known_non_image_sop_class;
use super::pixel_data::parse_dataset;
use super::primitives::*;
use super::repair::headerless_syntax;
use super::sequences::is_functional_group_field_sequence;
use super::tags::*;
use super::types::{Header, RawFields, TransferSyntax};

mod whole;

pub(crate) use whole::whole_file;

/// Most data sets keep a few KB. The memory of this many is reserved first,
/// and only if that is not enough, all there is.
const USUAL_COST: usize = 8 * 1024 * 1024;
const LARGEST_COST: usize = 256 * 1024 * 1024;
/// What the parser makes of an element, besides its value.
pub(super) const ELEMENT_COST: usize = 128;
/// The same for each of the texts in a value.
pub(super) const TEXT_COST: usize = 48;
const FRAME_COST: usize = 1024;
const ITEM_COST: usize = 128;
/// Outside of frames there is a place for some 70 elements.
const MAX_KEPT_ELEMENTS: usize = 4096;
const MAX_FILE_META: usize = 1024 * 1024;

/// Bytes of pixels beyond those that the image has a place for that are still
/// kept, as they may be padding.
const SPARE_PIXEL_BYTES: usize = 64 * 1024;
/// A multiple of the sectors of any disc.
const ALIGNMENT: usize = 4096;
/// A private element, just before PixelData.
const TAG_FILLER: Tag = (0x7FDF, 0x1001);

/// What to keep of a data set or of the items of a sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Keep {
    Image,
    /// Only the SeriesInstanceUID, and nothing after it is read.
    SeriesUid,
    /// The records of a DICOMDIR.
    Directory,
    Groups,
    Dimensions,
    Records,
    Nothing,
}

enum Part {
    Items(Keep),
    /// Its value, of at most this size.
    Value(usize),
    /// Only that it is there.
    Presence,
    Unused,
}

impl Keep {
    fn part(self, tag: Tag) -> Part {
        let value = |wanted: bool| {
            if wanted {
                Part::Value(LARGEST_TEXT)
            } else {
                Part::Unused
            }
        };
        match (self, tag) {
            (
                Self::Image,
                TAG_SHARED_FUNCTIONAL_GROUPS_SEQUENCE | TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE,
            ) => Part::Items(Self::Groups),
            (Self::Image, TAG_DIMENSION_INDEX_SEQUENCE | TAG_DIMENSION_ORGANIZATION_SEQUENCE) => {
                Part::Items(Self::Dimensions)
            }
            (Self::Image, TAG_MODALITY_LUT_SEQUENCE) => Part::Presence,
            (Self::Groups, tag) if is_functional_group_field_sequence(tag) => {
                Part::Items(Self::Groups)
            }
            (Self::Image | Self::Groups, tag) => {
                largest_value(tag).map_or(Part::Unused, Part::Value)
            }
            (Self::SeriesUid, tag) => value(tag == TAG_SERIES_UID),
            (Self::Directory, TAG_DIRECTORY_RECORD_SEQUENCE) => Part::Items(Self::Records),
            (Self::Dimensions, tag) => value(is_dimension_element(tag)),
            (Self::Records, tag) => value(is_record_element(tag)),
            _ => Part::Unused,
        }
    }
}

/// How to read a data set.
#[derive(Clone, Copy)]
struct Encoding {
    implicit: bool,
    order: ByteOrder,
}

struct Reducer<'a> {
    source: Inflater<'a>,
    encoding: Encoding,
    keep: Keep,
    /// Of a deflated data set, not of a file in a ZIP: its size as it is, and
    /// the most that it may inflate to.
    deflated: Option<(usize, usize)>,
    kept: Vec<u8>,
    /// Size of what is kept without the element that is being read.
    whole: usize,
    /// Estimated memory of what is kept and what the parser makes of it.
    cost: usize,
    largest_cost: usize,
    too_costly: bool,
    /// Elements kept outside of frames.
    elements: usize,
    /// Known to have no pixels.
    is_document: bool,
    after_pixels: bool,
    /// The data ended inside an element.
    cut: bool,
}

impl<'a> Reducer<'a> {
    fn new(source: Inflater<'a>, encoding: Encoding, keep: Keep, largest_cost: usize) -> Self {
        Self {
            source,
            encoding,
            keep,
            deflated: None,
            kept: Vec::new(),
            whole: 0,
            cost: 0,
            largest_cost,
            too_costly: false,
            elements: 0,
            is_document: false,
            after_pixels: false,
            cut: false,
        }
    }

    /// An error in the header of an element.
    fn unusable(&self, at: usize, detail: String) -> Error {
        parse_error(match self.deflated {
            Some(_) => format!(
                "invalid Deflated Explicit VR Little Endian data: dataset header at byte {at} is unusable ({detail}); stopped early"
            ),
            None => detail,
        })
    }

    fn cut_short(&mut self) -> Error {
        self.cut = true;
        parse_error("unexpected end of DICOM data (truncated element)")
    }

    /// The next `N` bytes, which must not go beyond `end`.
    fn take<const N: usize>(&mut self, end: usize) -> Result<[u8; N], Error> {
        if end.saturating_sub(self.source.position()) < N {
            return Err(parse_error("element header exceeds enclosing bounds"));
        }
        let Some(bytes) = self.source.ahead(N)?.first_chunk::<N>().copied() else {
            return Err(self.cut_short());
        };
        self.source.advance(N);
        Ok(bytes)
    }

    fn tag_and_length(&mut self, end: usize) -> Result<(Tag, u32), Error> {
        let order = self.encoding.order;
        let [a, b, c, d, e, f, g, h] = self.take::<8>(end)?;
        Ok((
            (order.u16([a, b]), order.u16([c, d])),
            order.u32([e, f, g, h]),
        ))
    }

    fn header(&mut self, end: usize, implicit: bool) -> Result<Header, Error> {
        let order = self.encoding.order;
        let at = self.source.position();
        let start = self.take::<8>(end)?;
        let tag = (
            order.u16([start[0], start[1]]),
            order.u16([start[2], start[3]]),
        );
        if tag.0 == 0xFFFE {
            return Err(self.unusable(
                at,
                format!(
                    "unexpected delimiter/item tag ({:04X},{:04X})",
                    tag.0, tag.1
                ),
            ));
        }
        let [.., v, r, x, y] = start;
        if implicit {
            return Ok(Header {
                tag,
                vr: None,
                length: order.u32([v, r, x, y]),
                order,
            });
        }
        let vr = [v, r];
        if !is_valid_vr(&vr) {
            return Err(self.unusable(
                at,
                format!(
                    "invalid explicit VR bytes {vr:?} for tag ({:04X},{:04X})",
                    tag.0, tag.1
                ),
            ));
        }
        let length = if is_long_vr(&vr) {
            order.u32(self.take::<4>(end)?)
        } else {
            u32::from(order.u16([x, y]))
        };
        Ok(Header {
            tag,
            vr: Some(vr),
            length,
            order,
        })
    }

    /// Where a value of this length ends, if it can.
    fn value_end(&mut self, tag: Tag, length: u32, end: usize) -> Result<usize, Error> {
        let at = self.source.position();
        let value_end = usize::try_from(length)
            .ok()
            .and_then(|length| at.checked_add(length))
            .ok_or_else(|| parse_error("element value length overflow"))?;
        if value_end > end {
            return Err(parse_error("element value length exceeds enclosing bounds"));
        }
        if self.source.size().is_some_and(|size| value_end > size) {
            return Err(self.cut_short());
        }
        if let Some((compressed, budget)) = self.deflated {
            if value_end > compressed.saturating_mul(MAX_RATIO) {
                return Err(self.unusable(
                    at,
                    format!(
                        "element ({:04X},{:04X}) declares {length} bytes, more than the compressed data can hold",
                        tag.0, tag.1
                    ),
                ));
            }
            if value_end > budget {
                return Err(Error::over_limit(format!(
                    "the inflated dataset would need at least {value_end} bytes, over the configured memory budget limit of {budget} bytes"
                )));
            }
        }
        Ok(value_end)
    }

    fn skip(&mut self, count: usize) -> Result<(), Error> {
        if self.source.skip(count)? < count {
            return Err(self.cut_short());
        }
        Ok(())
    }

    fn copy(&mut self, count: usize) -> Result<(), Error> {
        let kept = &mut self.kept;
        if self
            .source
            .read(count, |piece| kept.extend_from_slice(piece))?
            < count
        {
            return Err(self.cut_short());
        }
        Ok(())
    }

    fn charge(&mut self, cost: usize) -> Result<(), Error> {
        self.cost = self.cost.saturating_add(cost);
        if self.cost > self.largest_cost {
            self.too_costly = true;
            return Err(Error::over_limit(format!(
                "what the file says about its images takes over {} bytes of memory",
                self.largest_cost
            )));
        }
        Ok(())
    }

    /// For every element that leaves something, even if it has no value.
    fn charge_element(&mut self, keep: Keep) -> Result<(), Error> {
        if keep == Keep::Image || keep == Keep::Dimensions {
            self.elements += 1;
            if self.elements > MAX_KEPT_ELEMENTS {
                return Err(Error::over_limit(format!(
                    "the elements that describe the image are over the limit of {MAX_KEPT_ELEMENTS}"
                )));
            }
        }
        self.charge(ELEMENT_COST)
    }

    fn put_tag(&mut self, tag: Tag) {
        for part in [tag.0, tag.1] {
            self.kept.extend(match self.encoding.order {
                ByteOrder::Little => part.to_le_bytes(),
                ByteOrder::Big => part.to_be_bytes(),
            });
        }
    }

    fn put_length(&mut self, length: u32) {
        self.kept.extend(match self.encoding.order {
            ByteOrder::Little => length.to_le_bytes(),
            ByteOrder::Big => length.to_be_bytes(),
        });
    }

    fn put_header(&mut self, tag: Tag, vr: Option<[u8; 2]>, length: u32) {
        self.put_tag(tag);
        match vr {
            Some(vr) if is_long_vr(&vr) => {
                self.kept.extend([vr[0], vr[1], 0, 0]);
                self.put_length(length);
            }
            Some(vr) => {
                self.kept.extend(vr);
                self.kept.extend(match self.encoding.order {
                    ByteOrder::Little => (length as u16).to_le_bytes(),
                    ByteOrder::Big => (length as u16).to_be_bytes(),
                });
            }
            None => self.put_length(length),
        }
    }

    fn put_item(&mut self, tag: Tag, length: u32) {
        self.put_tag(tag);
        self.put_length(length);
    }

    /// Reads the value of an element, and keeps what `keep` says.
    fn element(
        &mut self,
        header: &Header,
        end: usize,
        implicit: bool,
        keep: Keep,
        depth: usize,
    ) -> Result<(), Error> {
        let undefined = header.length == UNDEFINED_LENGTH;
        let part = keep.part(header.tag);
        if !matches!(part, Part::Unused) {
            self.charge_element(keep)?;
        }
        // If it is a sequence, whether its items have implicit VR.
        let skipped_implicit = match header.vr {
            _ if implicit => undefined.then_some(true),
            Some([b'S', b'Q']) => Some(false),
            Some([b'U', b'N']) if undefined => Some(true),
            _ => None,
        };
        if let Part::Items(keep) = part {
            let items_implicit = match header.vr {
                Some([b'S', b'Q']) if !implicit => false,
                None | Some([b'U', b'N']) => true,
                Some(vr) => {
                    return Err(parse_error(format!(
                        "unexpected VR {} for sequence tag ({:04X},{:04X})",
                        String::from_utf8_lossy(&vr),
                        header.tag.0,
                        header.tag.1
                    )));
                }
            };
            // Without lengths, as they are not known yet.
            self.put_header(header.tag, header.vr, UNDEFINED_LENGTH);
            self.sequence(header, end, items_implicit, keep, depth + 1)?;
            self.put_item(TAG_SEQ_DELIM, 0);
            return Ok(());
        }
        if matches!(part, Part::Presence) {
            self.put_header(header.tag, header.vr, 0);
        }
        if let Some(items_implicit) = skipped_implicit {
            return self.sequence(header, end, items_implicit, Keep::Nothing, depth + 1);
        }
        if undefined {
            return Err(self.unusable(
                self.source.position(),
                format!(
                    "undefined length is not allowed for non-sequence element ({:04X},{:04X})",
                    header.tag.0, header.tag.1
                ),
            ));
        }
        let count = self.value_end(header.tag, header.length, end)? - self.source.position();
        let Part::Value(largest) = part else {
            return self.skip(count);
        };
        if count > largest {
            return Err(Error::over_limit(format!(
                "element ({:04X},{:04X}) holds {count} bytes, more than the {largest} that are read",
                header.tag.0, header.tag.1
            )));
        }
        self.charge(count)?;
        self.put_header(header.tag, header.vr, header.length);
        let start = self.kept.len();
        self.copy(count)?;
        let value = &self.kept[start..];
        let texts = value.iter().filter(|byte| **byte == b'\\').count();
        if header.tag == TAG_SOP_CLASS_UID && keep == Keep::Image {
            self.is_document =
                decode_text(value).is_ok_and(|uid| is_known_non_image_sop_class(&uid));
        }
        self.charge(texts * TEXT_COST)
    }

    /// Reads the items of the sequence that `header` begins.
    fn sequence(
        &mut self,
        header: &Header,
        end: usize,
        implicit: bool,
        keep: Keep,
        depth: usize,
    ) -> Result<(), Error> {
        if depth > MAX_SEQUENCE_DEPTH {
            return Err(parse_error(format!(
                "sequence nesting depth exceeds maximum of {MAX_SEQUENCE_DEPTH}"
            )));
        }
        let defined = header.length != UNDEFINED_LENGTH;
        let end = if defined {
            self.value_end(header.tag, header.length, end)?
        } else {
            end
        };
        while !defined || self.source.position() < end {
            let (tag, length) = self.tag_and_length(end)?;
            if tag == TAG_SEQ_DELIM && !defined && length == 0 {
                return Ok(());
            }
            if tag != TAG_ITEM {
                return Err(parse_error(format!(
                    "expected sequence item tag (FFFE,E000), found ({:04X},{:04X})",
                    tag.0, tag.1
                )));
            }
            let item_end = if length == UNDEFINED_LENGTH {
                None
            } else {
                let end = end.min(self.source.size().unwrap_or(usize::MAX));
                if length as usize > end.saturating_sub(self.source.position()) {
                    return Err(parse_error(
                        "sequence item length exceeds enclosing sequence bounds",
                    ));
                }
                Some(self.value_end(tag, length, end)?)
            };
            if keep == Keep::Nothing {
                self.item(item_end, end, implicit, keep, depth)?;
                continue;
            }
            let is_frame = keep == Keep::Groups && depth == 1;
            self.charge(if is_frame { FRAME_COST } else { ITEM_COST })?;
            self.put_item(TAG_ITEM, UNDEFINED_LENGTH);
            self.item(item_end, end, implicit, keep, depth)?;
            self.put_item(TAG_ITEM_DELIM, 0);
        }
        Ok(())
    }

    /// Reads the elements of an item, up to its end or to its delimiter.
    fn item(
        &mut self,
        item_end: Option<usize>,
        sequence_end: usize,
        implicit: bool,
        keep: Keep,
        depth: usize,
    ) -> Result<(), Error> {
        let order = self.encoding.order;
        let end = item_end.unwrap_or(sequence_end);
        let (mut elements, mut sequences) = (0, 0);
        while item_end.is_none_or(|end| self.source.position() < end) {
            if item_end.is_none()
                && let Some(&[a, b, c, d]) = self.source.ahead(4)?.first_chunk::<4>()
                && (order.u16([a, b]), order.u16([c, d])) == TAG_ITEM_DELIM
            {
                let (_, length) = self.tag_and_length(end)?;
                if length != 0 {
                    return Err(parse_error(
                        "item delimitation item (FFFE,E00D) must have length 0",
                    ));
                }
                return Ok(());
            }
            let header = self.header(end, implicit)?;
            elements += 1;
            if keep == Keep::Groups && elements > MAX_FG_ELEMENTS_PER_ITEM {
                return Err(Error::over_limit(format!(
                    "functional group item exceeds the limit of {MAX_FG_ELEMENTS_PER_ITEM} elements"
                )));
            }
            if keep == Keep::Groups && is_functional_group_field_sequence(header.tag) {
                sequences += 1;
                if sequences > MAX_FG_SEQUENCES_PER_ITEM {
                    return Err(Error::over_limit(format!(
                        "functional group item exceeds the limit of {MAX_FG_SEQUENCES_PER_ITEM} sequences"
                    )));
                }
            }
            self.element(&header, end, implicit, keep, depth)?;
        }
        Ok(())
    }

    /// Reads up to the value of PixelData, and returns its header and where
    /// it starts, or up to the end if there is none.
    fn up_to_pixels(&mut self) -> Result<Option<(Header, usize)>, Error> {
        loop {
            self.whole = self.kept.len();
            let ahead = self.source.ahead(8)?;
            if ahead.is_empty() {
                return Ok(None);
            }
            let long = ahead.len() >= 8;
            if ahead.iter().take(8).all(|byte| *byte == 0) {
                // The same that the parser says of zeros.
                let complete = self.after_pixels
                    || self.is_document && !self.source.behind().ends_with(&[0, 0]);
                if complete && self.only_zeros_left()? {
                    return Ok(None);
                }
                if long {
                    let detail = "the dataset has a gap filled with zeros instead of data elements";
                    return Err(self.unusable(self.source.position(), detail.to_string()));
                }
            }
            let at = self.source.position();
            let Encoding { implicit, .. } = self.encoding;
            let header = self.header(usize::MAX, implicit)?;
            if header.tag == TAG_PIXEL_DATA {
                if self.after_pixels {
                    return Err(parse_error("duplicate PixelData tag (7FE0,0010)"));
                }
                expect_vr(&header, &[*b"OB", *b"OW"])?;
                return Ok(Some((header, at)));
            }
            self.element(&header, usize::MAX, implicit, self.keep, 0)?;
            if self.keep == Keep::SeriesUid && header.tag == TAG_SERIES_UID {
                return Ok(None);
            }
        }
    }

    fn only_zeros_left(&mut self) -> Result<bool, Error> {
        let mut zeros = true;
        self.source.read(usize::MAX, |piece| {
            zeros &= piece.iter().all(|byte| *byte == 0);
        })?;
        Ok(zeros)
    }
}

/// A deflated data set that has been read up to its pixels.
pub(super) struct Deflated<'a> {
    reducer: Reducer<'a>,
    /// Length of PixelData and how much of it has been read.
    length: usize,
    read: usize,
    _permit: Permit<'static>,
}

type PixelHeader = Option<(Header, usize)>;

/// Reads a deflated data set up to its pixels, waiting for memory if others
/// are being read.
fn read_deflated(
    input: &[u8],
    budget: usize,
    keep: Keep,
) -> (Reducer<'_>, Result<PixelHeader, Error>, Permit<'static>) {
    let encoding = Encoding {
        implicit: false,
        order: ByteOrder::Little,
    };
    let read = |cost: usize| {
        let permit = INFLATING.enter(cost, budget);
        let source = Inflater::new(input, budget);
        let mut reducer = Reducer::new(source, encoding, keep, cost.min(budget));
        reducer.deflated = Some((input.len(), budget));
        let result = reducer.up_to_pixels();
        (reducer, result, permit)
    };
    let first = read(USUAL_COST);
    if !first.0.too_costly {
        return first;
    }
    // Others may be waiting for what this one holds.
    drop(first);
    read(LARGEST_COST)
}

/// What could be read of a deflated data set before its pixels, even if the
/// rest is broken.
pub(super) fn readable_part(input: &[u8], budget: usize, keep: Keep) -> Vec<u8> {
    let (mut reducer, result, _permit) = read_deflated(input, budget, keep);
    if result.is_err() {
        reducer.kept.truncate(reducer.whole);
    }
    reducer.kept
}

/// The elements of a deflated data set, without its pixels.
pub(super) fn deflated_elements(input: &[u8], budget: usize, keep: Keep) -> Result<Vec<u8>, Error> {
    let (reducer, result, _permit) = read_deflated(input, budget, keep);
    result?;
    Ok(reducer.kept)
}

impl<'a> Deflated<'a> {
    /// The fields of the image, and the rest of the data to read its pixels.
    pub(super) fn open(input: &'a [u8], budget: usize) -> Result<(RawFields, Self), Error> {
        let (mut reducer, result, permit) = read_deflated(input, budget, Keep::Image);
        let pixels = result?;
        let kept = std::mem::take(&mut reducer.kept);
        let mut fields = parse_dataset(&kept, 0, false, ByteOrder::Little)?;
        let mut length = 0;
        if let Some((header, at)) = pixels {
            if header.length == UNDEFINED_LENGTH {
                return Err(reducer.unusable(
                    at,
                    "PixelData has undefined length under Deflated Explicit VR Little Endian"
                        .to_string(),
                ));
            }
            length = reducer.value_end(header.tag, header.length, usize::MAX)?
                - reducer.source.position();
            fields.set_pixel_length(&header, length);
        }
        let rest = Self {
            reducer,
            length,
            read: 0,
            _permit: permit,
        };
        Ok((fields, rest))
    }

    /// Gives `count` bytes of the pixels, from `start` on, to `sink`, in
    /// pieces whose size is a multiple of 8 except for the last one. What is
    /// before `start` cannot be read any more.
    pub(super) fn read_pixels(
        &mut self,
        start: usize,
        count: usize,
        sink: impl FnMut(&[u8]),
    ) -> Result<(), Error> {
        let before = start
            .checked_sub(self.read)
            .filter(|_| self.length.saturating_sub(start) >= count)
            .ok_or_else(|| parse_error("internal error: pixels read out of order"))?;
        self.reducer.skip(before)?;
        if self.reducer.source.read(count, sink)? < count {
            return Err(self.reducer.cut_short());
        }
        self.read = start + count;
        Ok(())
    }

    /// Checks everything after what has been read, up to the end.
    pub(super) fn finish(mut self) -> Result<(), Error> {
        self.reducer.skip(self.length - self.read)?;
        self.reducer.after_pixels = true;
        self.reducer.up_to_pixels()?;
        if !self.reducer.kept.is_empty() {
            return Err(parse_error(
                "elements that describe the image come after PixelData, out of order",
            ));
        }
        Ok(())
    }
}

/// What a file in a ZIP is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileKind {
    Image,
    Directory,
}

/// A much smaller file that says the same as the one that `source` holds,
/// with the same pixels at the same place of a sector. If that one is
/// damaged, so is this one, in the same way. An error means that it asks for
/// too much. Also returns the rest of the source, not read yet.
pub(crate) fn reduce_file(
    source: Inflater<'_>,
    kind: FileKind,
) -> Result<(Vec<u8>, Inflater<'_>), Error> {
    let encoding = Encoding {
        implicit: false,
        order: ByteOrder::Little,
    };
    let keep = match kind {
        FileKind::Image => Keep::Image,
        FileKind::Directory => Keep::Directory,
    };
    let mut reducer = Reducer::new(source, encoding, keep, LARGEST_COST);
    match reducer.file() {
        Ok(()) => {}
        Err(error) if error.is_over_limit() => return Err(error),
        Err(_) => {
            reducer.kept.truncate(reducer.whole);
            reducer.leave_defect();
        }
    }
    Ok((reducer.kept, reducer.source))
}

impl Reducer<'_> {
    fn file(&mut self) -> Result<(), Error> {
        let start = self.source.ahead(132)?;
        let syntax = if start.get(128..132) == Some(b"DICM") {
            self.copy(132)?;
            self.file_meta()?
        } else {
            let syntax = headerless_syntax(start).ok_or_else(|| {
                Error::over_limit("a file that is not DICOM is not read in parts")
            })?;
            Some(syntax)
        };
        // The parser says the same of a header without a syntax.
        let Some(syntax) = syntax else { return Ok(()) };
        if syntax.is_deflated() {
            return Err(Error::over_limit(
                "a deflated file that a ZIP makes much smaller is not read",
            ));
        }
        self.encoding = Encoding {
            implicit: syntax == TransferSyntax::ImplicitVrLittleEndian,
            order: syntax.byte_order(),
        };
        let data_set = self.kept.len();
        if data_set == 0 {
            // It is what tells that this is DICOM.
            let Encoding { implicit, .. } = self.encoding;
            let header = self.header(usize::MAX, implicit)?;
            self.put_header(header.tag, header.vr, header.length);
            self.copy(header.length as usize)?;
        }
        while let Some((header, at)) = self.up_to_pixels()? {
            if !self.pixels(&header, at, data_set)? {
                return Ok(());
            }
            self.after_pixels = true;
        }
        Ok(())
    }

    /// Copies the header of the file. `None` if it does not say the syntax.
    fn file_meta(&mut self) -> Result<Option<TransferSyntax>, Error> {
        loop {
            self.whole = self.kept.len();
            if !self.source.ahead(2)?.starts_with(&[2, 0]) {
                break;
            }
            let header = self.header(usize::MAX, false)?;
            if self.kept.len().saturating_add(header.length as usize) > MAX_FILE_META {
                return Err(Error::over_limit(format!(
                    "the header of the file takes over {MAX_FILE_META} bytes"
                )));
            }
            self.put_header(header.tag, header.vr, header.length);
            self.copy(header.length as usize)?;
        }
        let Ok(uid) = parse_transfer_syntax_uid(&self.kept, &mut 132) else {
            return Ok(None);
        };
        // The parser refuses the others, and only looks for who it is.
        Ok(Some(
            TransferSyntax::from_uid(&uid).unwrap_or(TransferSyntax::ExplicitVrLittleEndian),
        ))
    }

    /// Copies as much of PixelData as the image has a place for. Returns
    /// whether it goes on after it: if not, the parser finds out why.
    fn pixels(&mut self, header: &Header, at: usize, data_set: usize) -> Result<bool, Error> {
        let Encoding { implicit, order } = self.encoding;
        let image_bytes = parse_dataset(&self.kept[data_set..], 0, implicit, order)
            .ok()
            .and_then(|fields| fields.most_pixel_bytes());
        // Lost data are told by where in a sector they are.
        let filler = (!implicit).then_some(*b"OB");
        self.put_header(TAG_FILLER, filler, 0);
        let filling = (ALIGNMENT + at % ALIGNMENT - self.kept.len() % ALIGNMENT) % ALIGNMENT;
        let length_at = self.kept.len() - 4;
        self.kept.truncate(length_at);
        self.put_length(filling as u32);
        self.kept.resize(length_at + 4 + filling, b' ');

        if header.length == UNDEFINED_LENGTH {
            self.put_header(header.tag, header.vr, header.length);
            // Compression may make noise larger, but not this much.
            let most = image_bytes
                .unwrap_or(0)
                .saturating_mul(4)
                .saturating_add(256 * SPARE_PIXEL_BYTES);
            return self.fragments(most);
        }
        let count = header.length as usize;
        let fits = image_bytes.is_some_and(|bytes| count <= bytes + SPARE_PIXEL_BYTES);
        if !fits {
            // Empty is as wrong as too large.
            self.put_header(header.tag, header.vr, 0);
            self.skip(count)?;
            return Ok(true);
        }
        self.put_header(header.tag, header.vr, header.length);
        // What it says to have may not be there.
        let left = self.source.size().unwrap_or(0);
        let left = left.saturating_sub(self.source.position());
        self.kept.reserve_exact(count.min(left));
        match self.copy(count) {
            Err(_) if self.cut => Ok(false),
            result => result.map(|()| true),
        }
    }

    /// Copies the items of compressed pixels.
    fn fragments(&mut self, most: usize) -> Result<bool, Error> {
        let start = self.kept.len();
        loop {
            let (tag, length) = match self.tag_and_length(usize::MAX) {
                Err(_) if self.cut => return Ok(false),
                result => result?,
            };
            self.put_item(tag, length);
            if tag == TAG_SEQ_DELIM && length == 0 {
                return Ok(true);
            }
            if tag != TAG_ITEM || length == UNDEFINED_LENGTH {
                return Ok(false);
            }
            let count = length as usize;
            if self.kept.len() - start + count.min(most + 1) > most {
                return Err(Error::over_limit(format!(
                    "compressed pixels take over {most} bytes, much more than their image"
                )));
            }
            match self.copy(count) {
                Err(_) if self.cut => return Ok(false),
                result => result?,
            }
        }
    }

    /// Something that the parser finds wrong as it would the original.
    fn leave_defect(&mut self) {
        if self.cut {
            let vr = (!self.encoding.implicit).then_some(*b"OB");
            self.put_header(TAG_FILLER, vr, UNDEFINED_LENGTH - 1);
        } else {
            // A gap with zeros.
            self.kept.extend([0, 0, 0, 0, 0, 0, 0, 0, 1]);
        }
    }
}
