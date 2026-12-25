//! Reads every file once and decodes every image, on all cores, without
//! holding more than a bounded amount of data.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Instant;

use crate::dicom::{
    DEFAULT_DECODE_MEMORY_BUDGET_BYTES, DicomImage, Geometry, Irregularity, Reading,
    configured_decode_memory_budget, irregularities, parse_metadata_with,
    parse_selected_frames_with, scan_dicom_summary, starts_with_data_set,
};
use crate::doctor::media::{MediaInput, ReadError};
use crate::doctor::thumbnail::preview;
use crate::doctor::{Language, Progress};
use crate::error::Error;

use super::failures::{FailKind, FailedRecord, is_no_geometry_error};
use super::files::has_dicom_extension;
use super::lost::{Zeros, inspect};

/// Frames of a large multi-frame file are decoded in batches of this size.
const DECODE_BATCH_BYTES: usize = 256 * 1024 * 1024;
/// File contents and decoded pixels held at once by all workers together.
const MAX_HELD_BYTES: usize = 512 * 1024 * 1024;

pub(super) enum Content {
    Image {
        image: Box<DicomImage>,
        /// Frames where every pixel has the same value.
        blank_frames: Vec<usize>,
        zeros: Option<Zeros>,
        irregularities: Vec<Irregularity>,
    },
    Failed(Box<FailedRecord>),
    /// Not DICOM; the first bytes say what it is.
    Other(Vec<u8>),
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

/// Decodes every frame and returns the ones that are a single flat value.
fn decode_all(
    bytes: &[u8],
    image: &DicomImage,
    reading: Reading,
    batch_bytes: usize,
) -> Result<Vec<usize>, Error> {
    let frames: Vec<usize> = (0..image.number_of_frames.max(1)).collect();
    let mut blank = Vec::new();
    for batch in frames.chunks((batch_bytes / frame_bytes(image)).max(1)) {
        let (_, decoded) = parse_selected_frames_with(bytes, batch, reading)?;
        blank.extend(
            decoded
                .iter()
                .filter(|(_, samples)| samples.windows(2).all(|pair| pair[0] == pair[1]))
                .map(|(frame, _)| *frame),
        );
    }
    Ok(blank)
}

/// Metadata in the strictest way that works: with geometry if the file has
/// it, and as the standard says if it follows it.
fn parse_metadata(bytes: &[u8]) -> Result<(DicomImage, Reading), Error> {
    let read = |lenient| {
        let read = |geometry| {
            let reading = Reading { geometry, lenient };
            parse_metadata_with(bytes, reading).map(|image| (image, reading))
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

fn scan_file(media: &MediaInput, index: usize, reading: &Gate, decoding: &Gate) -> Content {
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
    let _file_permit = reading.enter(media.size(file));
    let bytes = match media.read_dicom(file) {
        Ok(bytes) => bytes,
        Err(ReadError::Damaged) => return failed(FailedRecord::of_kind(index, FailKind::Corrupt)),
        Err(error) => return failed(FailedRecord::unread(index, error)),
    };
    let decoded = parse_metadata(&bytes).and_then(|(image, reading)| {
        let total = frame_bytes(&image).saturating_mul(image.number_of_frames.max(1));
        let batch = DECODE_BATCH_BYTES.min(decoding.limit);
        let _pixel_permit = decoding.enter(total.min(batch.max(frame_bytes(&image))));
        decode_all(&bytes, &image, reading, batch).map(|blank| (image, reading, blank))
    });
    match decoded {
        Ok((image, reading, blank_frames)) => Content::Image {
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
            blank_frames,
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
    let budget = configured_decode_memory_budget().unwrap_or(DEFAULT_DECODE_MEMORY_BUDGET_BYTES);
    let reading = Gate::new(MAX_HELD_BYTES.min(budget) / 2);
    let decoding = Gate::new(MAX_HELD_BYTES.min(budget) / 2);
    let scan = |position: usize| {
        let index = wanted[position];
        (index, scan_file(media, index, &reading, &decoding))
    };
    let start = Instant::now();
    in_parallel(wanted.len(), scan, |done| {
        progress.report(lang, done, wanted.len(), start.elapsed());
    })
}

/// One preview per series, from its candidate slices.
pub(super) fn previews(
    media: &MediaInput,
    candidates: &[Vec<(usize, usize)>],
    max_side: usize,
) -> Vec<Option<String>> {
    let budget = configured_decode_memory_budget().unwrap_or(DEFAULT_DECODE_MEMORY_BUDGET_BYTES);
    let reading = Gate::new(MAX_HELD_BYTES.min(budget));
    let make = |position: usize| {
        let slices = &candidates[position];
        let largest = slices
            .iter()
            .map(|&(file, _)| media.size(&media.files[file]))
            .max();
        let _permit = reading.enter(largest.unwrap_or(0));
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
