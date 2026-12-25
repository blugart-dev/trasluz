//! Reads every file once and decodes every image, on all cores, without
//! holding more than a bounded amount of data.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Instant;

use crate::dicom::{
    DEFAULT_DECODE_MEMORY_BUDGET_BYTES, DicomImage, Geometry, Irregularity, Reading,
    TransferSyntax, configured_decode_memory_budget, irregularities, read_frames,
    scan_dicom_summary, starts_with_data_set,
};
use crate::doctor::media::{MediaInput, ReadError};
use crate::doctor::thumbnail::preview;
use crate::doctor::{Language, Progress};
use crate::error::Error;

use super::failures::{FailKind, FailedRecord, is_no_geometry_error};
use super::files::has_dicom_extension;
use super::lost::{Zeros, inspect};

/// File contents held at once by all workers together.
const MAX_FILE_BYTES: usize = 256 * 1024 * 1024;
/// What all decoders together hold at once: coefficients, samples and pixels.
const MAX_DECODING_BYTES: usize = 768 * 1024 * 1024;
/// Images that grow more than this when they are decoded are nearly flat.
const FLAT_RATIO: usize = 100;
/// Pixels of flat images that are decoded in one check. A study has few; a
/// small file made to waste time has thousands.
const MAX_FLAT_BYTES: usize = 2 * 1024 * 1024 * 1024;

pub(super) enum Content {
    Image {
        image: Box<DicomImage>,
        frames: Frames,
        zeros: Option<Zeros>,
        irregularities: Vec<Irregularity>,
    },
    Failed(Box<FailedRecord>),
    /// Not DICOM; the first bytes say what it is.
    Other(Vec<u8>),
}

/// What was seen in the pixels.
#[derive(Debug, Default)]
pub(super) struct Frames {
    /// Those where every pixel has the same value.
    pub(super) blank: Vec<usize>,
    /// Those that cannot be read, although others of the file can.
    pub(super) corrupt: Vec<usize>,
}

/// Lets workers in while their total stays under a limit. One is always
/// allowed, so an item larger than the limit is processed alone.
struct Gate {
    held: Mutex<(usize, usize)>,
    ready: Condvar,
    limit: usize,
}

struct Permit<'a> {
    gate: &'a Gate,
    bytes: usize,
}

impl Gate {
    fn new(limit: usize) -> Self {
        Self {
            held: Mutex::new((0, 0)),
            ready: Condvar::new(),
            limit,
        }
    }

    fn enter(&self, bytes: usize) -> Permit<'_> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        while held.0 > 0 && held.1.saturating_add(bytes) > self.limit {
            held = self
                .ready
                .wait(held)
                .unwrap_or_else(PoisonError::into_inner);
        }
        held.0 += 1;
        held.1 = held.1.saturating_add(bytes);
        Permit { gate: self, bytes }
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let mut held = self
            .gate
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        held.0 -= 1;
        held.1 = held.1.saturating_sub(self.bytes);
        self.gate.ready.notify_all();
    }
}

fn frame_bytes(image: &DicomImage) -> usize {
    let channels = if image.is_color() { 3 } else { 1 };
    image
        .rows
        .saturating_mul(image.cols)
        .saturating_mul(channels * 2)
        .max(1)
}

/// Memory to decode one frame: the pixels and what the decoder works with,
/// as measured with images of 33 million samples.
pub(super) fn frame_memory(image: &DicomImage) -> usize {
    let bytes_per_sample = match image.transfer_syntax {
        TransferSyntax::Jpeg2000 | TransferSyntax::Jpeg2000Lossless => 12,
        syntax if syntax.is_compressed() => 8,
        _ => 2,
    };
    frame_bytes(image) / 2 * bytes_per_sample
}

struct Limits {
    reading: Gate,
    decoding: Gate,
    /// Pixels of nearly flat images decoded so far.
    flat_bytes: AtomicUsize,
}

impl Limits {
    fn new() -> Self {
        let budget =
            configured_decode_memory_budget().unwrap_or(DEFAULT_DECODE_MEMORY_BUDGET_BYTES);
        Self {
            reading: Gate::new(MAX_FILE_BYTES.min(budget)),
            decoding: Gate::new(MAX_DECODING_BYTES.min(budget)),
            flat_bytes: AtomicUsize::new(0),
        }
    }

    /// Whether to decode an image of `pixels` bytes that takes `stored` in
    /// the copy.
    fn admit(&self, pixels: usize, stored: usize) -> Result<(), Error> {
        if pixels / stored.max(1) <= FLAT_RATIO {
            return Ok(());
        }
        // A plain compare-exchange loop: the closure helper has a different
        // name from one stable toolchain to the next.
        let mut spent = self.flat_bytes.load(Ordering::Relaxed);
        loop {
            let Some(total) = spent
                .checked_add(pixels)
                .filter(|total| *total <= MAX_FLAT_BYTES)
            else {
                return Err(Error::over_limit(format!(
                    "nearly flat images of over {MAX_FLAT_BYTES} bytes in total are not decoded"
                )));
            };
            match self.flat_bytes.compare_exchange_weak(
                spent,
                total,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Ok(()),
                Err(current) => spent = current,
            }
        }
    }
}

/// Decodes every frame, one at a time.
fn decode_all(bytes: &[u8], image: &DicomImage, reading: Reading) -> Result<Frames, Error> {
    let all: Vec<usize> = (0..image.number_of_frames.max(1)).collect();
    let channels = if image.is_color() { 3 } else { 1 };
    let mut frames = Frames::default();
    let mut first_error = None;
    read_frames(bytes, &all, reading, |frame, samples| {
        match samples {
            Ok(samples) => {
                // As long as it is equal to itself one pixel later.
                let shifted = samples.len().saturating_sub(channels);
                if samples.get(channels..) == samples.get(..shifted) {
                    frames.blank.push(frame);
                }
            }
            Err(error @ Error::Parse(_)) if !error.is_over_limit() => {
                frames.corrupt.push(frame);
                first_error.get_or_insert(error);
            }
            Err(error) => return Err(error),
        }
        Ok(())
    })?;
    match first_error {
        Some(error) if frames.corrupt.len() == all.len() => Err(error),
        _ => Ok(frames),
    }
}

/// Metadata in the strictest way that works: with geometry if the file has
/// it, and as the standard says if it follows it.
fn parse_metadata(bytes: &[u8]) -> Result<(DicomImage, Reading), Error> {
    let read = |lenient| {
        let read = |geometry| {
            let reading = Reading { geometry, lenient };
            // The pixels come later, frame by frame.
            let image = read_frames(bytes, &[], reading, |_, _| Ok(()))?;
            Ok((image, reading))
        };
        match read(Geometry::Required) {
            Err(error) if is_no_geometry_error(&error) => read(Geometry::Ignored),
            result => result,
        }
    };
    match read(false) {
        Err(error @ Error::Parse(_)) if !error.is_over_limit() => read(true).map_err(|_| error),
        result => result,
    }
}

fn scan_file(media: &MediaInput, index: usize, limits: &Limits) -> Content {
    let file = &media.files[index];
    let failed = |record: FailedRecord| Content::Failed(Box::new(record));
    let prefix = match media.read_prefix(file, 132) {
        Ok(prefix) => prefix,
        Err(error) => return failed(FailedRecord::unread(index, error)),
    };
    let headerless = prefix.get(128..132) != Some(b"DICM");
    if headerless && !starts_with_data_set(&prefix) {
        if has_dicom_extension(&file.key) {
            let kind = if prefix.len() < 132 {
                FailKind::Truncated
            } else {
                FailKind::Corrupt
            };
            return failed(FailedRecord::of_kind(index, kind));
        }
        return Content::Other(prefix);
    }
    let _file_permit = limits.reading.enter(media.size(file));
    let bytes = match media.read_dicom(file) {
        Ok(bytes) => bytes,
        Err(ReadError::Damaged) => return failed(FailedRecord::of_kind(index, FailKind::Corrupt)),
        Err(error) => return failed(FailedRecord::unread(index, error)),
    };
    let decoded = parse_metadata(&bytes).and_then(|(image, reading)| {
        let total = frame_bytes(&image).saturating_mul(image.number_of_frames.max(1));
        limits.admit(total, media.stored_size(file))?;
        // A mosaic is one large frame that holds all the others. They are
        // grey, and what a grey image says of itself does not tell them apart.
        let pixels = if image.is_color() {
            frame_bytes(&image)
        } else {
            total
        };
        let _pixel_permit = limits
            .decoding
            .enter(pixels.saturating_add(frame_memory(&image)));
        decode_all(&bytes, &image, reading).map(|frames| (image, reading, frames))
    });
    match decoded {
        Ok((image, reading, frames)) => Content::Image {
            irregularities: {
                let mut found = Vec::new();
                if headerless {
                    found.push(Irregularity::NoFileHeader);
                }
                if reading.lenient {
                    found.extend(irregularities(&bytes));
                }
                found
            },
            zeros: inspect(&bytes, image.transfer_syntax.is_compressed()),
            image: Box::new(image),
            frames,
        },
        Err(error) => {
            let summary = scan_dicom_summary(&bytes).unwrap_or_default();
            if headerless
                && !has_dicom_extension(&file.key)
                && summary.study_uid.is_none()
                && summary.series_uid.is_none()
            {
                return Content::Other(prefix);
            }
            failed(FailedRecord::from_error(index, &error, summary))
        }
    }
}

/// The content of `media.files[index]` for every index in `wanted`, in order.
pub(super) fn scan_files(
    media: &MediaInput,
    wanted: &[usize],
    lang: Language,
    progress: &Progress,
) -> Vec<(usize, Content)> {
    let limits = Limits::new();
    let scan = |position: usize| {
        let index = wanted[position];
        (index, scan_file(media, index, &limits))
    };
    let start = Instant::now();
    in_parallel(wanted.len(), scan, |done| {
        progress.report(lang, done, wanted.len(), start.elapsed());
    })
}

/// Where the preview of a series may come from.
pub(super) struct PreviewSource {
    /// File and frame of the slices worth trying, best first.
    pub(super) slices: Vec<(usize, usize)>,
    /// To decode any of them.
    pub(super) memory: usize,
}

/// One preview per series, from its candidate slices.
pub(super) fn previews(
    media: &MediaInput,
    candidates: &[PreviewSource],
    max_side: usize,
) -> Vec<Option<String>> {
    let limits = Limits::new();
    let make = |position: usize| {
        let PreviewSource { slices, memory } = &candidates[position];
        let largest = slices
            .iter()
            .map(|&(file, _)| media.size(&media.files[file]))
            .max();
        let _file_permit = limits.reading.enter(largest.unwrap_or(0));
        let _pixel_permit = limits.decoding.enter(*memory);
        preview(media, slices, max_side)
    };
    in_parallel(candidates.len(), make, |_| {})
}

/// Runs `work(0..total)` on all cores and returns the results in order.
/// `after` is called with the number of finished items.
fn in_parallel<T: Send>(
    total: usize,
    work: impl Fn(usize) -> T + Sync,
    after: impl Fn(usize) + Sync,
) -> Vec<T> {
    let workers = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .clamp(1, total.max(1));
    let next = AtomicUsize::new(0);
    let done = Mutex::new(0usize);
    let mut results: Vec<(usize, T)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let position = next.fetch_add(1, Ordering::Relaxed);
                        if position >= total {
                            return mine;
                        }
                        mine.push((position, work(position)));
                        let mut done = done.lock().unwrap_or_else(PoisonError::into_inner);
                        *done += 1;
                        after(*done);
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| match handle.join() {
                Ok(mine) => mine,
                Err(panic) => std::panic::resume_unwind(panic),
            })
            .collect()
    });
    results.sort_by_key(|(position, _)| *position);
    results.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_so_many_flat_images_are_decoded() {
        const LARGE: usize = 8192 * 8192 * 2;
        let limits = Limits::new();
        let admitted = |stored: usize| {
            (0..100)
                .filter(|_| limits.admit(LARGE, stored).is_ok())
                .count()
        };
        // Images with content, as many as there are.
        assert_eq!(admitted(LARGE / 50), 100);
        assert_eq!(admitted(150), MAX_FLAT_BYTES / LARGE);
        assert!(limits.admit(LARGE, 150).unwrap_err().is_over_limit());
        assert_eq!(admitted(LARGE / 50), 100);
    }
}
