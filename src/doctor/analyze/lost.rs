//! Parts of an image that the copy lost.
//!
//! A copy that was interrupted, or made from a bad disc, often leaves files
//! of the right size with zeros where the data should be. Such images open.
//! DICOM has no checksums, so the only trace is the zeros themselves, and
//! black areas are zeros too. A run of zeros is taken for lost data only if
//! its ends are where storage devices cut, not where images do, or if the
//! slices on both sides have content exactly there. A band across the picture is
//! one of these, wherever it is.

use std::ops::Range;

use crate::dicom::{StoredPixels, stored_pixels};

/// Everything is stored in multiples of this.
const SECTOR: usize = 512;
/// Optical discs, and the least that current hard disks lose.
const DISC_SECTOR: usize = 2048;
/// Frames are compared in blocks of this many bytes.
const BLOCK: usize = 128;
/// Neighbours lost in the same way are skipped, up to this distance.
const MAX_REACH: usize = 8;
/// Rows of zeros that make a band across a picture, not a part of one.
const BAND_ROWS: usize = 8;
/// Blocks next to a cut that must have content in the neighbours.
const NEAR_CUT: usize = 3;
const NEAR_LONE_CUT: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    /// At a multiple of the sector size, counting from the start of the file.
    Cut,
    /// Where the frame starts or ends.
    Frame,
    Other,
}

/// A run of zeros in a frame that may be lost data. Bytes from its start.
#[derive(Debug)]
struct Gap {
    bytes: Range<usize>,
    start: Edge,
    end: Edge,
    /// Only one of its ends is that of a row, inside the frame, as in the
    /// background at the side of a picture. In some files every row ends at a
    /// sector: that it is a cut too says nothing.
    beside: bool,
}

impl Gap {
    fn blocks(&self) -> Range<usize> {
        self.bytes.start.div_ceil(BLOCK)..self.bytes.end / BLOCK
    }
}

#[derive(Debug, Default)]
struct FrameZeros {
    /// One bit per block, set if at least half of its samples are not zero.
    /// `None` if all are set.
    filled: Option<Vec<u64>>,
    gaps: Vec<Gap>,
    all_zero: bool,
}

impl FrameZeros {
    fn is_filled(&self, block: usize) -> bool {
        self.filled.as_ref().is_none_or(|bits| {
            bits.get(block / 64)
                .is_some_and(|word| word >> (block % 64) & 1 == 1)
        })
    }

    /// Whether this frame may have lost the same part.
    fn has_gap_at(&self, blocks: &Range<usize>) -> bool {
        self.all_zero
            || self.gaps.iter().any(|gap| {
                let own = gap.blocks();
                let shared = own
                    .end
                    .min(blocks.end)
                    .saturating_sub(own.start.max(blocks.start));
                shared > 0 && shared * 2 >= blocks.len()
            })
    }
}

/// What the zeros of a file say about it.
#[derive(Debug)]
pub(super) struct Zeros {
    /// Size of a frame and of a row, if the samples are stored as they are.
    shape: (usize, usize),
    frames: Vec<FrameZeros>,
    /// Frames that lost data for sure, whatever their neighbours say.
    lost: Vec<usize>,
}

impl Zeros {
    /// Number of frames as stored, which for mosaics is not that of slices.
    pub(super) fn stored_frames(&self) -> usize {
        self.frames.len()
    }
}

/// Runs of at least `min` zero bytes.
fn zero_runs(bytes: &[u8], min: usize) -> Vec<Range<usize>> {
    let mut runs = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        // A run this long always has a zero at one of these places.
        if bytes[at] != 0 {
            at += min;
            continue;
        }
        let before = bytes[..at].iter().rev().take_while(|byte| **byte == 0);
        let start = at - before.count();
        let end = at + bytes[at..].iter().take_while(|byte| **byte == 0).count();
        if end - start >= min {
            runs.push(start..end);
        }
        at = end.next_multiple_of(min).max(at + min);
    }
    runs
}

/// Whether a run at these places of the file starts and ends at multiples of
/// `sector`, give or take the few bytes around it that happen to be zero.
fn cuts(run: &Range<usize>, sector: usize, slack: usize) -> (bool, bool) {
    (
        run.start.next_multiple_of(sector) - run.start <= slack,
        run.end % sector <= slack,
    )
}

/// Whether this place of a frame is where a row starts, give or take the same.
fn is_at_row(place: usize, row_bytes: usize, slack: usize) -> bool {
    let over = place % row_bytes;
    over <= slack || row_bytes - over <= slack
}

fn filled_blocks(frame: &[u8], sample_bytes: usize) -> (Option<Vec<u64>>, usize) {
    let mut bits = vec![0u64; frame.len().div_ceil(BLOCK).div_ceil(64)];
    let mut zeros = 0;
    let mut all = true;
    for (index, block) in frame.chunks(BLOCK).enumerate() {
        let samples = block.len() / sample_bytes;
        let empty = if sample_bytes == 2 {
            let (pairs, _) = block.as_chunks::<2>();
            pairs.iter().filter(|pair| **pair == [0, 0]).count()
        } else {
            block.iter().filter(|byte| **byte == 0).count()
        };
        zeros += empty;
        if empty * 2 <= samples {
            bits[index / 64] |= 1 << (index % 64);
        } else {
            all = false;
        }
    }
    ((!all).then_some(bits), zeros)
}

/// The frames that lost data in a run of zeros that goes over whole frames
/// and starts inside one, not at a row but at a sector. Frames that are black
/// start where frames do.
fn lost_with_next(
    run: &Range<usize>,
    pixels: usize,
    start: usize,
    (frame_bytes, row_bytes): (usize, usize),
) -> Range<usize> {
    let (cut_start, cut_end) = cuts(&(start + run.start..start + run.end), SECTOR, 2);
    let first = run.start / frame_bytes;
    let next = (first + 1) * frame_bytes;
    let at_row = run.start % frame_bytes % row_bytes < 2 || row_bytes - run.start % row_bytes < 2;
    let whole = run.end >= next + frame_bytes;
    if whole && cut_start && !at_row && (cut_end || run.end == pixels) {
        first..run.end.div_ceil(frame_bytes)
    } else {
        0..0
    }
}

fn plain_zeros(
    pixels: &[u8],
    start: usize,
    frame_bytes: usize,
    row_bytes: usize,
    sample_bytes: usize,
) -> Zeros {
    let runs = zero_runs(pixels, SECTOR);
    let mut lost: Vec<usize> = runs
        .iter()
        .flat_map(|run| lost_with_next(run, pixels.len(), start, (frame_bytes, row_bytes)))
        .collect();
    let mut next_run = 0;
    let frames = pixels
        .chunks_exact(frame_bytes)
        .enumerate()
        .map(|(index, frame)| {
            let span = index * frame_bytes..(index + 1) * frame_bytes;
            while runs.get(next_run).is_some_and(|run| run.end <= span.start) {
                next_run += 1;
            }
            let (filled, zeros) = filled_blocks(frame, sample_bytes);
            let mut gaps = Vec::new();
            let mut natural = false;
            let mut in_gaps = 0;
            for run in runs[next_run..].iter().take_while(|r| r.start < span.end) {
                let bytes =
                    run.start.max(span.start) - span.start..run.end.min(span.end) - span.start;
                if bytes.len() < SECTOR || bytes.len() == frame_bytes {
                    continue;
                }
                let place = start + run.start..start + run.end;
                let (cut_start, cut_end) = cuts(&place, SECTOR, sample_bytes);
                let edge = |at_frame: bool, cut: bool| match (at_frame, cut) {
                    (true, _) => Edge::Frame,
                    (_, true) => Edge::Cut,
                    _ => Edge::Other,
                };
                let at_row = |place: usize| {
                    0 < place && place < frame_bytes && is_at_row(place, row_bytes, sample_bytes)
                };
                let gap = Gap {
                    beside: at_row(bytes.start) != at_row(bytes.end),
                    start: edge(bytes.start == 0, cut_start),
                    end: edge(bytes.end == frame_bytes, cut_end),
                    bytes,
                };
                let cut = gap.start == Edge::Cut || gap.end == Edge::Cut;
                let band = is_band(&gap, row_bytes) || is_top(&gap, row_bytes);
                if cut && gap.start != Edge::Other && gap.end != Edge::Other {
                    in_gaps += gap.bytes.len() / sample_bytes;
                } else {
                    natural = true;
                }
                if cut || band || gap.end == Edge::Frame {
                    gaps.push(gap);
                }
            }
            // Zeros that are nowhere else in the image, cut like a disc does
            // and not like a picture does.
            let samples = frame_bytes / sample_bytes;
            let alone = !natural && (zeros - in_gaps.min(zeros)) * 100 < samples;
            let whole_rows = |gap: &Gap| {
                gap.bytes.start % row_bytes < sample_bytes
                    && gap.bytes.end % row_bytes < sample_bytes
            };
            let is_loss = |gap: &Gap| !gap.beside && !whole_rows(gap);
            if alone && gaps.iter().any(is_loss) && !lost.contains(&index) {
                lost.push(index);
            }
            FrameZeros {
                all_zero: zeros == samples,
                filled,
                gaps,
            }
        })
        .collect();
    Zeros {
        shape: (frame_bytes, row_bytes),
        frames,
        lost,
    }
}

/// Whether the zeros go from side to side, with something above and below.
fn is_band(gap: &Gap, row_bytes: usize) -> bool {
    let rows = gap.bytes.start.div_ceil(row_bytes)..gap.bytes.end / row_bytes;
    rows.len() >= BAND_ROWS && gap.start != Edge::Frame && gap.end != Edge::Frame
}

/// Whether they go from the top to the end of a row, and no further. Half of
/// the first sample after them may be zero too, as in the usual -1024 of the
/// air: `FC00`.
fn is_top(gap: &Gap, row_bytes: usize) -> bool {
    gap.start == Edge::Frame
        && gap.end != Edge::Frame
        && gap.bytes.end >= BAND_ROWS * row_bytes
        && gap.bytes.end % row_bytes < 2
}

/// Compressed data are never zero for long, except where they end and where
/// Huffman codes describe a flat area, which has no reason to end at sectors.
fn holes(file: &[u8], frames: usize, fragments: &[(usize, usize)], huffman: bool) -> Zeros {
    let (sector, slack) = if huffman {
        (DISC_SECTOR, 1)
    } else {
        (SECTOR, 3)
    };
    let mut lost = Vec::new();
    for (index, &(start, len)) in fragments.iter().enumerate() {
        let data = &file[start..start + len];
        let hole = zero_runs(data, sector).into_iter().any(|run| {
            let padding = run.end == len;
            !padding && cuts(&(start + run.start..start + run.end), sector, slack) == (true, true)
        });
        if hole {
            // Which frame a fragment belongs to is only sure in this case.
            lost.push(if fragments.len() == frames { index } else { 0 });
        }
    }
    lost.dedup();
    Zeros {
        shape: (0, 0),
        frames: (0..frames).map(|_| FrameZeros::default()).collect(),
        lost,
    }
}

/// Looks at the zeros of a file that opens. `None` if they say nothing.
pub(super) fn inspect(file: &[u8], compressed: bool) -> Option<Zeros> {
    let has_zero_sector = || {
        let (sectors, _) = file.as_chunks::<SECTOR>();
        sectors
            .iter()
            .any(|sector| sector.iter().all(|byte| *byte == 0))
    };
    if compressed && !has_zero_sector() {
        return None;
    }
    match stored_pixels(file)? {
        StoredPixels::Plain {
            start,
            frames,
            frame_bytes,
            row_bytes,
            sample_bytes,
        } => {
            let pixels = file.get(start..start + frames * frame_bytes)?;
            Some(plain_zeros(
                pixels,
                start,
                frame_bytes,
                row_bytes,
                sample_bytes,
            ))
        }
        StoredPixels::Compressed {
            frames,
            fragments,
            huffman,
        } => Some(holes(file, frames, &fragments, huffman)).filter(|zeros| !zeros.lost.is_empty()),
    }
}

fn contradicted(gap: &Gap, frame: (usize, usize), sides: [Option<&FrameZeros>; 2]) -> bool {
    let (frame_bytes, row_bytes) = frame;
    let blocks = gap.blocks();
    let both = sides.iter().all(Option::is_some);
    if blocks.is_empty() || sides.iter().all(Option::is_none) {
        return false;
    }
    let filled = |block: usize| sides.iter().flatten().all(|side| side.is_filled(block));
    let missing = blocks.clone().filter(|block| filled(*block)).count();
    let share = missing as f64 / blocks.len() as f64;
    let from_start = |count| blocks.clone().take(count).all(filled);
    let from_end = |count| blocks.clone().rev().take(count).all(filled);
    // Pictures also have black rows at the top or the bottom.
    let whole_rows =
        gap.bytes.start.is_multiple_of(row_bytes) && gap.bytes.end.is_multiple_of(row_bytes);
    // At least one part in `of` of the frame, with content all over it on
    // both sides.
    let all_missing =
        |of: usize| both && share >= 0.9 && gap.bytes.len() >= frame_bytes / of.max(1);
    // The same, when the rest of the gap was black anyway.
    let part_missing = |of: usize| both && missing * BLOCK >= frame_bytes / of;
    match (gap.start, gap.end) {
        (Edge::Cut, Edge::Cut) => share >= 0.5,
        // The body goes on in the slices before and after.
        _ if both && is_band(gap, row_bytes) && share >= 0.25 => true,
        // Healthy pictures have black rows there, but not only one of them,
        // between two that have content all over.
        _ if is_top(gap, row_bytes) && all_missing(20) => true,
        // The copy stopped here, wherever that was.
        (_, Edge::Frame) if whole_rows => all_missing(5),
        (Edge::Cut, Edge::Frame) => {
            all_missing(frame_bytes) && from_start(NEAR_CUT)
                || part_missing(20) && from_start(NEAR_LONE_CUT)
        }
        (_, Edge::Frame) => all_missing(20) || part_missing(5) && from_start(NEAR_LONE_CUT),
        // It began in the frame before.
        (Edge::Frame, Edge::Cut) if whole_rows => all_missing(5),
        (Edge::Frame, Edge::Cut) => all_missing(frame_bytes) && from_end(NEAR_CUT),
        (Edge::Cut, Edge::Other) => both && from_start(NEAR_LONE_CUT) && !from_end(1),
        (Edge::Other, Edge::Cut) => both && from_end(NEAR_LONE_CUT) && !from_start(1),
        _ => false,
    }
}

/// Which of these frames lost data. If they are `ordered` in the body, each
/// one is compared with those before and after it. Otherwise only with those
/// of its own file, a moment before and after, and only where the zeros start
/// and end as sectors do: other pictures may well be black there.
pub(super) fn lost_frames(sequence: &[Option<(&Zeros, usize)>], ordered: bool) -> Vec<bool> {
    let frame = |at: usize| {
        let (zeros, index) = sequence.get(at).copied().flatten()?;
        Some((zeros.shape, zeros.frames.get(index)?))
    };
    let neighbour = |at: usize, forward: bool, shape, blocks: &Range<usize>| {
        let file = |at: usize| sequence[at].map(|(zeros, _)| std::ptr::from_ref(zeros));
        (1..=MAX_REACH)
            .map_while(|step| {
                let next = if forward {
                    at.checked_add(step)?
                } else {
                    at.checked_sub(step)?
                };
                frame(next).filter(|_| ordered || file(next) == file(at))
            })
            .find(|(other, frame)| *other == shape && !frame.has_gap_at(blocks))
            .map(|(_, frame)| frame)
    };
    (0..sequence.len())
        .map(|at| {
            if sequence[at].is_some_and(|(zeros, index)| zeros.lost.contains(&index)) {
                return true;
            }
            let Some((shape, zeros)) = frame(at) else {
                return false;
            };
            zeros.gaps.iter().any(|gap| {
                let blocks = gap.blocks();
                let sides = [false, true].map(|forward| neighbour(at, forward, shape, &blocks));
                let sector = gap.start == Edge::Cut && gap.end == Edge::Cut && !gap.beside;
                (ordered || sector && sides.iter().all(Option::is_some))
                    && contradicted(gap, shape, sides)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_are_found_wherever_they_start() {
        for (start, end) in [(0, 512), (1, 513), (700, 1300), (1488, 2000)] {
            let mut bytes = vec![7u8; 2000];
            bytes[start..end].fill(0);
            assert_eq!(zero_runs(&bytes, 512).first(), Some(&(start..end)));
            bytes[start] = 1;
            assert_eq!(zero_runs(&bytes, 512).len(), usize::from(end - start > 512));
        }
        assert_eq!(zero_runs(&[0; 1500], 512).first(), Some(&(0..1500)));
        assert!(zero_runs(&[], 512).is_empty());
    }

    #[test]
    fn cuts_allow_for_neighbouring_zeros() {
        assert_eq!(cuts(&(512..1024), 512, 2), (true, true));
        assert_eq!(cuts(&(511..1026), 512, 2), (true, true));
        assert_eq!(cuts(&(509..1027), 512, 2), (false, false));
    }
}
