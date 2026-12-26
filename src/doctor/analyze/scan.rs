//! Reads every file once and decodes every image, on all cores, without
//! holding more than a bounded amount of data.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use crate::dicom::{
    DicomImage, Geometry, Irregularity, Reading, decoded_digests, digest_of, irregularities,
    read_frames, scan_dicom_summary, starts_with_data_set,
};
use crate::doctor::media::{MediaInput, ReadError};
use crate::doctor::thumbnail::previews_of;
use crate::doctor::{Language, Progress};
use crate::error::Error;
use crate::limits::{KeptTally, PixelLimits};

use super::failures::{FailKind, FailedRecord, is_no_geometry_error};
use super::files::has_dicom_extension;
use super::lost::{Zeros, inspect};

pub(super) enum Content {
    Image {
        image: Box<DicomImage>,
        /// Of the whole file.
        digest: u128,
        frames: Frames,
        zeros: Option<Zeros>,
        irregularities: Vec<Irregularity>,
    },
    Failed(Box<FailedRecord>),
    /// Not DICOM; the first bytes say what it is.
    Other(Vec<u8>),
}

/// One for each frame.
pub(super) type PixelDigests = Vec<Option<u128>>;

/// What was seen in the pixels.
#[derive(Debug, Default)]
pub(super) struct Frames {
    /// Those where every pixel has the same value.
    pub(super) blank: Vec<usize>,
    /// Those that cannot be read, although others of the file can.
    pub(super) corrupt: Vec<usize>,
}

struct Limits {
    pixels: PixelLimits,
    kept: KeptTally,
}

/// Decodes every frame, one at a time.
fn decode_all(bytes: &[u8], image: &DicomImage, reading: Reading) -> Result<Frames, Error> {
    let all: Vec<usize> = (0..image.number_of_frames.max(1)).collect();
    let channels = if image.is_color() { 3 } else { 1 };
    let mut frames = Frames::default();
    let mut first_error = None;
    read_frames(bytes, &all, reading, |_, frame, samples| {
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
            let image = read_frames(bytes, &[], reading, |_, _, _| Ok(()))?;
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
    let _file_permit = limits.pixels.enter(media.size(file));
    let bytes = match media.read_dicom(file) {
        Ok(bytes) => bytes,
        Err(ReadError::Damaged) => return failed(FailedRecord::of_kind(index, FailKind::Corrupt)),
        Err(error) => return failed(FailedRecord::unread(index, error)),
    };
    let decoded = parse_metadata(&bytes).and_then(|(image, reading)| {
        let stored = media.stored_size(file);
        limits.pixels.admit(&image, stored)?;
        limits.kept.admit(&image, stored)?;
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
            digest: digest_of(&bytes),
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
            let summary = limits.kept.admit_summary(summary);
            failed(FailedRecord::from_error(index, &error, summary, &bytes))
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
    let limits = Limits {
        pixels: PixelLimits::new(),
        kept: KeptTally::new(),
    };
    let scan = |position: usize| {
        let index = wanted[position];
        (index, scan_file(media, index, &limits))
    };
    let start = Instant::now();
    in_parallel(wanted.len(), scan, |done| {
        progress.report(lang, done, wanted.len(), start.elapsed());
    })
}

/// Files with images that may be the same ones stored in another way: digests of
/// their pixels as they are seen, for each file that gives them.
pub(super) fn compare_pixels(media: &MediaInput, files: &[usize]) -> Vec<Option<PixelDigests>> {
    let limits = PixelLimits::new();
    let digests = |position: usize| {
        let file = &media.files[files[position]];
        let _file_permit = limits.enter(media.size(file));
        let bytes = media.read_dicom(file).ok()?;
        let (image, reading) = parse_metadata(&bytes).ok()?;
        limits.admit(&image, media.stored_size(file)).ok()?;
        decoded_digests(&bytes, reading).ok()
    };
    in_parallel(files.len(), digests, |_| {})
}

/// One preview per series, from its candidate slices: file and frame, best
/// first. The best ones of all the series are tried first, and then the next
/// ones of those that got none: a file with hundreds of series is read a few
/// times and not hundreds.
pub(super) fn previews(
    media: &MediaInput,
    candidates: &[Vec<(usize, usize)>],
    max_side: usize,
) -> Vec<Option<String>> {
    let limits = PixelLimits::new();
    let mut found: Vec<Option<String>> = vec![None; candidates.len()];
    let most = candidates.iter().map(Vec::len).max().unwrap_or(0);
    for round in 0..most {
        // Frame and series of what is wanted of each file.
        let mut wanted: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
        for (series, slices) in candidates.iter().enumerate() {
            if found[series].is_none()
                && let Some(&(file, frame)) = slices.get(round)
            {
                wanted.entry(file).or_default().push((frame, series));
            }
        }
        let wanted: Vec<_> = wanted.into_iter().collect();
        let make = |position: usize| {
            let (file, slices) = &wanted[position];
            let file = &media.files[*file];
            let _file_permit = limits.enter(media.size(file));
            let frames: Vec<usize> = slices.iter().map(|&(frame, _)| frame).collect();
            media
                .read_dicom(file)
                .map(|bytes| previews_of(&bytes, &frames, max_side))
                .unwrap_or_default()
        };
        let made = in_parallel(wanted.len(), make, |_| {});
        for ((_, slices), images) in wanted.iter().zip(made) {
            for (frame, series) in slices {
                found[*series] = images.get(frame).cloned();
            }
        }
    }
    found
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
