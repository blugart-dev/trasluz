//! All the slices of a series in memory, to cut them in other directions.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::dicom::DicomImage;
use crate::doctor::{Album, Grid};

use super::images::{Images, Last};

/// Files that are read at once. They go one after another, or nearly: a disc
/// has only one head.
const MOST_THREADS: usize = 4;

/// How the stored values of a slice become the real ones.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Scale {
    signed: bool,
    slope: f64,
    intercept: f64,
}

impl Scale {
    fn value(self, sample: u16) -> f64 {
        let stored = match self.signed {
            true => f64::from(sample as i16),
            false => f64::from(sample),
        };
        stored * self.slope + self.intercept
    }
}

pub(super) struct Solid {
    /// As they are in the files, one image after another.
    samples: Vec<u16>,
    scales: Vec<Scale>,
    /// Which image each layer of the grid is, if it is there.
    images: Vec<Option<usize>>,
    /// In the files, more is darker.
    pub(super) inverted: bool,
}

/// Values of several slices with only one scale.
pub(super) struct Samples {
    pub(super) values: Vec<u16>,
    pub(super) signed: bool,
    pub(super) slope: f64,
    pub(super) intercept: f64,
}

impl Solid {
    /// What it takes in memory.
    pub(super) fn bytes(album: &Album, grid: &Grid) -> usize {
        [grid.image[0], grid.image[1], album.slices.len(), 2]
            .into_iter()
            .fold(1, usize::saturating_mul)
    }

    /// Nothing if a slice cannot be read, or is not the one that was checked: a
    /// cut has something of all of them.
    pub(super) fn load(images: &Images, album: &Album, grid: &Grid) -> Option<Self> {
        let size = grid.image[0] * grid.image[1];
        let count = album.slices.len();
        let mut samples = Vec::new();
        // Better no picture than no program.
        samples.try_reserve_exact(size * count).ok()?;
        samples.resize(size * count, 0u16);
        let mut scales = vec![Scale::default(); count];
        let inverted = AtomicBool::new(false);
        let slots: Vec<_> = samples
            .chunks_exact_mut(size)
            .zip(&mut scales)
            .map(Mutex::new)
            .collect();
        let fill = |image: &DicomImage, frame: usize, samples: &[u16], slot: usize| {
            let metadata = image.frame_metadata.get(frame)?;
            if samples.len() != size || image.is_color() {
                return None;
            }
            let mut slot = slots[slot].lock().ok()?;
            slot.0.copy_from_slice(samples);
            *slot.1 = Scale {
                signed: image.pixel_representation == 1,
                slope: metadata.rescale_slope,
                intercept: metadata.rescale_intercept,
            };
            inverted.store(image.monochrome1, Ordering::Relaxed);
            Some(())
        };
        let next = AtomicUsize::new(0);
        let failed = AtomicBool::new(false);
        let work = || {
            let mut last = Last::default();
            while !failed.load(Ordering::Relaxed) {
                let slice = next.fetch_add(1, Ordering::Relaxed);
                if slice >= count {
                    break;
                }
                let read = images.read(&mut last, album, slice, |image, frame, samples| {
                    fill(image, frame, samples, slice)
                });
                if read.flatten().is_none() {
                    failed.store(true, Ordering::Relaxed);
                }
            }
        };
        // Those of a file with many are read by one, which keeps the file.
        let threads = match album.digests.len() {
            files if files < count => 1,
            _ => {
                std::thread::available_parallelism().map_or(1, |some| some.get().min(MOST_THREADS))
            }
        };
        std::thread::scope(|scope| {
            for _ in 1..threads {
                // Without more threads, this one does it all.
                let _ = std::thread::Builder::new().spawn_scoped(scope, work);
            }
            work();
        });
        drop(slots);
        if failed.into_inner() {
            return None;
        }
        let mut images = vec![None; grid.size[2]];
        for (image, &layer) in grid.layers.iter().enumerate() {
            images[layer] = Some(image);
        }
        Some(Self {
            samples,
            scales,
            images,
            inverted: inverted.into_inner(),
        })
    }

    pub(super) fn image_at(&self, layer: usize) -> Option<usize> {
        self.images[layer]
    }

    /// The stored value at a point of the grid, if there is one, and its scale.
    fn stored(&self, grid: &Grid, [col, row, layer]: [usize; 3]) -> Option<(u16, Scale)> {
        let image = self.images[layer]?;
        let [left, top] = grid.shifts[image];
        let [cols, rows] = grid.image;
        let (col, row) = (col.checked_sub(left)?, row.checked_sub(top)?);
        let inside = col < cols && row < rows;
        inside.then(|| {
            let at = (image * rows + row) * cols + col;
            (self.samples[at], self.scales[image])
        })
    }

    /// The real value there.
    pub(super) fn value(&self, grid: &Grid, point: [usize; 3]) -> Option<f64> {
        let (sample, scale) = self.stored(grid, point)?;
        Some(scale.value(sample))
    }

    /// The values of these points as they are stored, if all the slices have the
    /// same scale. If not, as in many PET, with the finest one that fits them
    /// all: what is lost is under half a step of 65535 between the lowest and the
    /// highest. Where there is nothing, any number: the page is told where.
    pub(super) fn samples(
        &self,
        grid: &Grid,
        points: impl Iterator<Item = [usize; 3]> + Clone,
    ) -> Samples {
        let first = self.scales[0];
        if self.scales.iter().all(|scale| *scale == first) {
            let stored = points.map(|point| self.stored(grid, point));
            return Samples {
                values: stored
                    .map(|one| one.map_or(0, |(sample, _)| sample))
                    .collect(),
                signed: first.signed,
                slope: first.slope,
                intercept: first.intercept,
            };
        }
        let values = points.map(|point| self.value(grid, point));
        pack(values)
    }
}

/// Real values in 16 bits.
pub(super) fn pack(values: impl Iterator<Item = Option<f64>> + Clone) -> Samples {
    let ends = values.clone().flatten().filter(|value| value.is_finite());
    let (low, high) = ends.fold((f64::MAX, f64::MIN), |(low, high), value| {
        (low.min(value), high.max(value))
    });
    let step = match (high - low) / f64::from(u16::MAX) {
        step if step > 0.0 && step.is_finite() => step,
        _ => 1.0,
    };
    let low = if low <= high { low } else { 0.0 };
    let sample =
        |value: Option<f64>| value.map_or(0, |value| ((value - low) / step).round() as u16);
    Samples {
        values: values.map(sample).collect(),
        signed: false,
        slope: step,
        intercept: low,
    }
}
