//! Files that a ZIP makes much smaller: a copy without what the parser does not
//! use is judged in their place.

use crate::dicom::parser::repair::{headerless_syntax, is_implicit_unsaid};
use crate::dicom::parser::types::TransferSyntax;

use super::*;

const MAX_FILE_META: usize = 1024 * 1024;
/// A multiple of the sectors of any disc.
const ALIGNMENT: usize = 4096;
/// A private element, just before PixelData.
const TAG_FILLER: Tag = (0x7FDF, 0x1001);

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
            implicit: syntax == TransferSyntax::ImplicitVrLittleEndian
                || is_implicit_unsaid(syntax, self.source.ahead(8)?),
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
