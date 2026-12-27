//! What the DCT, lossless and JPEG-LS families have in common: streams made of
//! markers and segments, with the coded data of the scans between them.

use std::fmt::Display;

use crate::error::Error;

pub(super) const MARKER_SOI: u8 = 0xD8;
pub(super) const MARKER_EOI: u8 = 0xD9;
pub(super) const MARKER_SOS: u8 = 0xDA;
pub(super) const MARKER_DHT: u8 = 0xC4;
pub(super) const MARKER_DRI: u8 = 0xDD;

/// Of which decoder something is: it is said in what is wrong with a stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Family {
    Dct,
    Lossless,
    Ls,
}

impl Family {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Dct => "JPEG DCT",
            Self::Lossless => "JPEG Lossless",
            Self::Ls => "JPEG-LS",
        }
    }

    /// The standard that its markers are of.
    fn standard(self) -> &'static str {
        match self {
            Self::Dct | Self::Lossless => "JPEG",
            Self::Ls => "JPEG-LS",
        }
    }

    pub(super) fn damaged(self, message: impl Display) -> Error {
        Error::Parse(format!("{}: {message}", self.name()))
    }

    pub(super) fn unsupported(self, message: impl Display) -> Error {
        Error::Unsupported(format!("{}: {message}", self.name()))
    }

    /// Whether a byte after FF is part of the coded data and not a marker.
    fn is_data(self, after: u8) -> bool {
        match self {
            Self::Dct | Self::Lossless => after == 0,
            Self::Ls => after < 0x80,
        }
    }

    pub(super) fn stuffing_out_of_place(self) -> Error {
        self.damaged(match self {
            Self::Dct | Self::Lossless => "invalid FF00 stuffing outside entropy-coded data",
            Self::Ls => "invalid FF00 stuffing outside JPEG-LS entropy data",
        })
    }

    /// Reads the marker at `pos`, without its FF.
    pub(super) fn read_marker(self, data: &[u8], pos: &mut usize) -> Result<u8, Error> {
        let first = *data.get(*pos).ok_or_else(|| {
            self.damaged(format!(
                "unexpected end of {} stream: expected marker",
                self.standard()
            ))
        })?;
        if first != 0xFF {
            return Err(self.damaged(format!(
                "expected marker prefix FF at offset {}, found {first:02X}",
                *pos
            )));
        }
        *pos += 1;
        loop {
            let code = *data
                .get(*pos)
                .ok_or_else(|| self.damaged(format!("truncated {} marker", self.standard())))?;
            *pos += 1;
            match code {
                0xFF => continue,
                0x00 => return Err(self.stuffing_out_of_place()),
                other => return Ok(other),
            }
        }
    }

    /// Reads what is in the segment of a marker.
    pub(super) fn read_segment<'a>(
        self,
        data: &'a [u8],
        pos: &mut usize,
        marker: u8,
    ) -> Result<&'a [u8], Error> {
        let length_bytes = data.get(*pos..*pos + 2).ok_or_else(|| {
            self.damaged(format!("truncated marker FF{marker:02X} segment length"))
        })?;
        let length = usize::from(u16::from_be_bytes([length_bytes[0], length_bytes[1]]));
        if length < 2 {
            return Err(self.damaged(format!(
                "invalid segment length {length} for {} marker FF{marker:02X}",
                self.standard()
            )));
        }
        *pos += 2;
        let payload_len = length - 2;
        let end = pos
            .checked_add(payload_len)
            .ok_or_else(|| self.damaged(format!("{} segment length overflow", self.standard())))?;
        let payload = data.get(*pos..end).ok_or_else(|| {
            self.damaged(format!(
                "truncated content of {} marker FF{marker:02X}",
                self.standard()
            ))
        })?;
        *pos = end;
        Ok(payload)
    }

    /// Goes over the coded data of a scan and returns where the marker after it
    /// is.
    pub(super) fn skip_scan(self, data: &[u8], mut pos: usize) -> Result<usize, Error> {
        let truncated = || self.damaged(format!("truncated marker in {} scan", self.standard()));
        loop {
            let byte = *data.get(pos).ok_or_else(|| {
                self.damaged(format!("truncated {} scan: missing EOI", self.standard()))
            })?;
            pos += 1;
            if byte != 0xFF {
                continue;
            }
            let mut code = *data.get(pos).ok_or_else(truncated)?;
            pos += 1;
            if self.is_data(code) {
                continue;
            }
            while code == 0xFF {
                code = *data.get(pos).ok_or_else(truncated)?;
                pos += 1;
            }
            match code {
                0xD0..=0xD7 => continue,
                _ if !self.is_data(code) => return Ok(pos - 2),
                _ if self == Self::Ls => {
                    return Err(self.damaged(format!(
                        "invalid marker FF{code:02X} after JPEG-LS scan fill bytes"
                    )));
                }
                _ => return Err(self.stuffing_out_of_place()),
            }
        }
    }
}
