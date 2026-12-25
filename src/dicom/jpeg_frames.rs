//! From the items of encapsulated Pixel Data to the frames of an image, for
//! the DCT, lossless and JPEG-LS families.

use std::ops::Range;

use crate::dicom::rle::EncapsulatedFragment;
use crate::dicom::{jpeg_dct, jpeg_lossless, jpeg_ls};
use crate::error::Error;

const MARKER_SOI: u8 = 0xD8;

/// What a transfer syntax allows inside its streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JpegProcess {
    /// .50
    Baseline,
    /// .51
    Extended,
    /// .57 and .70
    Lossless,
    /// .80
    Ls,
    /// .81
    LsNear,
}

impl JpegProcess {
    fn name(self) -> &'static str {
        match self {
            Self::Baseline | Self::Extended => "JPEG DCT",
            Self::Lossless => "JPEG Lossless",
            Self::Ls | Self::LsNear => "JPEG-LS",
        }
    }
}

/// What the file says about its frames.
#[derive(Debug, Clone, Copy)]
pub(crate) struct JpegInfo {
    pub process: JpegProcess,
    pub frames: usize,
    pub rows: usize,
    pub cols: usize,
    /// 1, or 3 for colour.
    pub samples_per_pixel: usize,
    /// Whether the file says that its colours are YBR rather than RGB.
    pub ybr: bool,
    pub bits_allocated: u16,
    pub bits_stored: u16,
    pub signed: bool,
}

impl JpegInfo {
    fn error(&self, message: impl std::fmt::Display) -> Error {
        Error::Parse(format!("{}: {message}", self.process.name()))
    }

    fn in_frame(&self, frame: usize, error: Error) -> Error {
        let place = format!("{} frame {frame}", self.process.name());
        match error {
            Error::Parse(message) => Error::Parse(format!("{place}: {message}")),
            Error::Unsupported(message) => Error::Unsupported(format!("{place}: {message}")),
            other => other,
        }
    }

    /// Decodes the stream that begins at `start`. Returns its samples, with
    /// those of a pixel together, and where it ends. Without `decode` it only
    /// looks at the structure, and there are no samples.
    fn stream(&self, data: &[u8], start: usize, decode: bool) -> Result<(Vec<i32>, usize), Error> {
        match self.process {
            JpegProcess::Baseline | JpegProcess::Extended => {
                jpeg_dct::decode_stream(data, start, self, decode)
            }
            JpegProcess::Lossless => jpeg_lossless::decode_stream(data, start, self, decode),
            JpegProcess::Ls | JpegProcess::LsNear => {
                jpeg_ls::decode_stream(data, start, self, decode)
            }
        }
    }

    /// The fragments of each frame, or `None` if only the streams themselves
    /// can tell where each one ends.
    fn split(
        &self,
        bot: &[u8],
        fragments: &[EncapsulatedFragment],
    ) -> Result<Option<Vec<Range<usize>>>, Error> {
        if fragments.is_empty() {
            return Err(self.error("encapsulated Pixel Data contains no fragments"));
        }
        let starts = if bot.is_empty() {
            // A stream always starts a fragment, and nothing else looks like
            // the start of one.
            let starts: Vec<usize> = (0..fragments.len())
                .filter(|&at| fragments[at].data.starts_with(&[0xFF, MARKER_SOI, 0xFF]))
                .collect();
            if starts.len() != self.frames || starts.first() != Some(&0) {
                return Ok(None);
            }
            starts
        } else {
            self.starts_of_table(bot, fragments)?
        };
        let ends = starts.iter().copied().skip(1).chain([fragments.len()]);
        Ok(Some(
            starts
                .iter()
                .zip(ends)
                .map(|(&start, end)| start..end)
                .collect(),
        ))
    }

    fn starts_of_table(
        &self,
        bot: &[u8],
        fragments: &[EncapsulatedFragment],
    ) -> Result<Vec<usize>, Error> {
        let (entries, rest) = bot.as_chunks::<4>();
        if !rest.is_empty() {
            return Err(self.error(format!(
                "Basic Offset Table length {} is not a multiple of 4",
                bot.len()
            )));
        }
        if entries.len() != self.frames {
            return Err(self.error(format!(
                "Basic Offset Table has {} entries, expected {} for NumberOfFrames",
                entries.len(),
                self.frames
            )));
        }
        let mut starts: Vec<usize> = Vec::with_capacity(self.frames);
        for (frame, entry) in entries.iter().enumerate() {
            let entry = u32::from_le_bytes(*entry);
            if frame == 0 && entry != 0 {
                return Err(self.error(format!(
                    "first Basic Offset Table entry must be 0, found {entry}"
                )));
            }
            // Both go forward, so what is before the last one found is not
            // needed again.
            let from = starts.last().map_or(0, |last| last + 1);
            let found = fragments[from..]
                .iter()
                .position(|fragment| usize::try_from(entry) == Ok(fragment.offset));
            let Some(found) = found else {
                return Err(self.error(format!(
                    "Basic Offset Table entry {entry} for frame {frame} does not point to a fragment item start after those of the frames before"
                )));
            };
            starts.push(from + found);
        }
        Ok(starts)
    }

    /// Reads the frames of `requested`, in increasing order, and gives each one
    /// to `emit`, or why it could not be read.
    pub(crate) fn decode(
        &self,
        bot: &[u8],
        fragments: &[EncapsulatedFragment],
        requested: &[usize],
        emit: impl FnMut(usize, Result<Vec<i32>, Error>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.read(bot, fragments, requested, true, emit)
    }

    /// Looks at the structure of every frame without decoding any.
    pub(crate) fn validate(
        &self,
        bot: &[u8],
        fragments: &[EncapsulatedFragment],
    ) -> Result<(), Error> {
        let all: Vec<usize> = (0..self.frames).collect();
        self.read(bot, fragments, &all, false, |_, samples| {
            samples.map(|_| ())
        })
    }

    fn read(
        &self,
        bot: &[u8],
        fragments: &[EncapsulatedFragment],
        requested: &[usize],
        decode: bool,
        mut emit: impl FnMut(usize, Result<Vec<i32>, Error>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if let Some(&bad) = requested.iter().find(|&&frame| frame >= self.frames) {
            return Err(self.error(format!(
                "frame index {bad} is out of range 0..{}",
                self.frames
            )));
        }
        if let Some(frames) = self.split(bot, fragments)? {
            for &frame in requested {
                let data = concat(&fragments[frames[frame].clone()]);
                let samples = self.stream(&data, 0, decode).and_then(|(samples, end)| {
                    if only_padding(&data[end..]) {
                        Ok(samples)
                    } else {
                        Err(self.error("trailing data or extra JPEG frame after EOI"))
                    }
                });
                emit(frame, samples.map_err(|error| self.in_frame(frame, error)))?;
            }
            return Ok(());
        }
        let data = concat(fragments);
        let mut wanted = requested.iter().copied().peekable();
        let mut pos = 0;
        for frame in 0..self.frames {
            while data.get(pos) == Some(&0) {
                pos += 1;
            }
            let is_wanted = wanted.next_if_eq(&frame).is_some();
            let result = self.stream(&data, pos, decode && is_wanted);
            // Without the pixels of this one, the next may still be found.
            let end = match &result {
                Ok((_, end)) => Ok(*end),
                Err(_) => self.stream(&data, pos, false).map(|(_, end)| end),
            };
            if is_wanted {
                let samples = result.map(|(samples, _)| samples);
                emit(frame, samples.map_err(|error| self.in_frame(frame, error)))?;
            }
            let end = end.map_err(|error| self.in_frame(frame, error))?;
            pos = end;
        }
        if !only_padding(&data[pos..]) {
            return Err(self.error(format!(
                "trailing data or more JPEG frames than NumberOfFrames={}",
                self.frames
            )));
        }
        Ok(())
    }
}

fn concat(fragments: &[EncapsulatedFragment]) -> Vec<u8> {
    let mut data = Vec::with_capacity(fragments.iter().map(|fragment| fragment.data.len()).sum());
    for fragment in fragments {
        data.extend_from_slice(&fragment.data);
    }
    data
}

fn only_padding(rest: &[u8]) -> bool {
    rest.iter().all(|byte| matches!(byte, 0x00 | 0xFF))
}
