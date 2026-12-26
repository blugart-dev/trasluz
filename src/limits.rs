//! Limits of memory that all the threads of the process share.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};

use crate::dicom::{
    DEFAULT_DECODE_MEMORY_BUDGET_BYTES, DicomImage, DicomSummary, configured_decode_memory_budget,
};
use crate::error::Error;

const MIB: usize = 1024 * 1024;

/// What is kept of all the deflated data sets that are being read.
pub(crate) static INFLATING: Gate = Gate::new(256 * MIB);
/// What all decoders together hold: coefficients, samples and pixels.
pub(crate) static DECODING: Gate = Gate::new(768 * MIB);

/// Lets threads in while their total stays under a limit. One is always
/// allowed, so an item larger than the limit is processed alone.
///
/// A thread that is inside a gate may only enter those that come later in
/// this order: files of the study check, `INFLATING`, `DECODING`.
pub(crate) struct Gate {
    held: Mutex<(usize, usize)>,
    ready: Condvar,
    limit: usize,
}

pub(crate) struct Permit<'a> {
    gate: &'a Gate,
    bytes: usize,
}

impl Gate {
    pub(crate) const fn new(limit: usize) -> Self {
        Self {
            held: Mutex::new((0, 0)),
            ready: Condvar::new(),
            limit,
        }
    }

    /// Waits for room. The limit is the memory `budget` if that is lower.
    pub(crate) fn enter(&self, bytes: usize, budget: usize) -> Permit<'_> {
        let limit = self.limit.min(budget);
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        while held.0 > 0 && held.1.saturating_add(bytes) > limit {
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

/// Adds up what is never given back, up to a limit.
pub(crate) struct Tally {
    total: AtomicUsize,
    limit: usize,
}

impl Tally {
    pub(crate) const fn new(limit: usize) -> Self {
        Self {
            total: AtomicUsize::new(0),
            limit,
        }
    }

    /// Whether `amount` still fitted. If not, it is not added.
    pub(crate) fn add(&self, amount: usize) -> bool {
        // A plain compare-exchange loop: the closure helper has a different
        // name from one stable toolchain to the next.
        let mut current = self.total.load(Ordering::Relaxed);
        loop {
            let Some(total) = current
                .checked_add(amount)
                .filter(|total| *total <= self.limit)
            else {
                return false;
            };
            match self.total.compare_exchange_weak(
                current,
                total,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return true,
                Err(now) => current = now,
            }
        }
    }
}

/// For the threads that read many files and decode all that is in them.
pub(crate) struct PixelLimits {
    reading: Gate,
    budget: usize,
    /// Pixels of nearly flat images decoded so far.
    flat_bytes: Tally,
}

impl PixelLimits {
    /// File contents held at once by all workers together.
    const MAX_FILE_BYTES: usize = 256 * MIB;
    /// Images that grow more than this when they are decoded are nearly flat.
    const FLAT_RATIO: usize = 100;
    /// Pixels of flat images that are decoded in one check. A study has few; a
    /// small file made to waste time has thousands.
    const MAX_FLAT_BYTES: usize = 2 * 1024 * MIB;

    pub(crate) fn new() -> Self {
        Self {
            reading: Gate::new(Self::MAX_FILE_BYTES),
            budget: configured_decode_memory_budget().unwrap_or(DEFAULT_DECODE_MEMORY_BUDGET_BYTES),
            flat_bytes: Tally::new(Self::MAX_FLAT_BYTES),
        }
    }

    /// Waits until a file of `bytes` can be held.
    pub(crate) fn enter(&self, bytes: usize) -> Permit<'_> {
        self.reading.enter(bytes, self.budget)
    }

    /// Whether to decode an image that takes `stored` bytes in the copy.
    pub(crate) fn admit(&self, image: &DicomImage, stored: usize) -> Result<(), Error> {
        let channels = if image.is_color() { 3 } else { 1 };
        let pixels = image
            .rows
            .saturating_mul(image.cols)
            .saturating_mul(channels * 2)
            .max(1)
            .saturating_mul(image.number_of_frames.max(1));
        self.admit_pixels(pixels, stored)
    }

    fn admit_pixels(&self, pixels: usize, stored: usize) -> Result<(), Error> {
        if pixels / stored.max(1) <= Self::FLAT_RATIO || self.flat_bytes.add(pixels) {
            return Ok(());
        }
        Err(Error::over_limit(format!(
            "nearly flat images of over {} bytes in total are not decoded",
            Self::MAX_FLAT_BYTES
        )))
    }
}

/// Limits what is kept, while a folder is read, of files that say far more
/// than they hold, as only compressed ones can. The description of a real
/// image is much smaller than its file.
pub(crate) struct KeptTally(Tally);

impl KeptTally {
    const LIMIT: usize = 64 * MIB;
    /// How many times larger than its file a description may be without being
    /// counted.
    const RATIO: usize = 10;
    /// The same for what a file that does not open says of itself: names and
    /// identifiers take a few hundred bytes.
    const USUAL_SUMMARY: usize = 1024;

    pub(crate) const fn new() -> Self {
        Self(Tally::new(Self::LIMIT))
    }

    pub(crate) fn admit(&self, image: &DicomImage, file_bytes: usize) -> Result<(), Error> {
        let size = image.description_memory();
        if size / file_bytes.max(1) < Self::RATIO || self.0.add(size) {
            return Ok(());
        }
        Err(Error::over_limit(format!(
            "files whose descriptions are much larger than themselves are not read past {} bytes in total",
            Self::LIMIT
        )))
    }

    /// What to keep of a file that does not open. Past the limit, without the
    /// texts that are longer than they should be.
    pub(crate) fn admit_summary(&self, mut summary: DicomSummary) -> DicomSummary {
        let size = summary.memory();
        if size > Self::USUAL_SUMMARY && !self.0.add(size) {
            summary.drop_long_texts();
        }
        summary
    }
}

/// The start of a text, enough to know what it is about.
pub(crate) fn shortened(mut text: String) -> String {
    const MOST: usize = 1000;
    if text.len() > MOST {
        text.truncate(text.floor_char_boundary(MOST));
        text.push('…');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gate_keeps_the_total_under_its_limit() {
        let gate = Gate::new(100);
        let held = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for at in 0..64 {
                let (gate, held) = (&gate, &held);
                scope.spawn(move || {
                    // Some do not fit, and go alone.
                    let bytes = [30, 45, 250][at % 3];
                    let _permit = gate.enter(bytes, 80);
                    let now = held.fetch_add(bytes, Ordering::SeqCst) + bytes;
                    assert!(now <= 80 || now == 250, "{now}");
                    std::thread::yield_now();
                    held.fetch_sub(bytes, Ordering::SeqCst);
                });
            }
        });
    }

    #[test]
    fn a_long_text_is_cut_between_characters() {
        assert_eq!(shortened("año".to_string()), "año");
        let cut = shortened("ñ".repeat(600) + "a");
        assert_eq!(cut, "ñ".repeat(500) + "…");
        assert_eq!(shortened("a".to_string() + &"ñ".repeat(600)).len(), 999 + 3);
    }

    #[test]
    fn what_a_broken_file_says_of_itself_is_kept_if_it_is_what_it_should_be() {
        let summary = |letters: usize| DicomSummary {
            series_uid: Some("1.2.3".to_string()),
            patient_name: Some("A".repeat(letters)),
            image_type: vec!["X".to_string(); letters],
            ..DicomSummary::default()
        };
        let kept = KeptTally::new();
        assert!(kept.0.add(KeptTally::LIMIT - 20_000));
        for (letters, name) in [(300, 300), (300, 0), (10, 10)] {
            let summary = kept.admit_summary(summary(letters));
            assert_eq!(summary.series_uid.as_deref(), Some("1.2.3"));
            assert_eq!(summary.patient_name.unwrap_or_default().len(), name);
            assert_eq!(summary.image_type.len(), name);
        }
    }

    #[test]
    fn only_so_many_flat_images_are_decoded() {
        const LARGE: usize = 8192 * 8192 * 2;
        let limits = PixelLimits::new();
        let admitted = |stored: usize| {
            (0..100)
                .filter(|_| limits.admit_pixels(LARGE, stored).is_ok())
                .count()
        };
        // Images with content, as many as there are.
        assert_eq!(admitted(LARGE / 50), 100);
        assert_eq!(admitted(150), PixelLimits::MAX_FLAT_BYTES / LARGE);
        let error = limits.admit_pixels(LARGE, 150).unwrap_err();
        assert!(error.is_over_limit());
        assert_eq!(admitted(LARGE / 50), 100);
    }

    #[test]
    fn a_tally_stops_at_its_limit() {
        let tally = Tally::new(10);
        assert_eq!(
            [6, 5, 4, 1].map(|n| tally.add(n)),
            [true, false, true, false]
        );
        assert!(!tally.add(usize::MAX));
    }
}
