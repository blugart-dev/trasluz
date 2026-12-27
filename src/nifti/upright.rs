//! The slices of a tilted scanner, each one moved within its plane until they
//! are one on top of another. The slices stay where they are: only between the
//! points of one slice is there anything worked out.

use crate::volume::Volume;

use super::Unfit;

/// How far from a pixel, as a part of it, is still that pixel. For rounding.
const SAME_PIXEL: f64 = 0.01;
/// Of one slice: those of any detector, with a lot of room.
const MAX_PIXELS: f64 = 33_554_432.0;
/// How many times the pixels that were acquired there may be. Leaning half a
/// right angle, a stack as high as it is wide takes twice its place.
const MAX_GROWTH: f64 = 16.0;

pub(super) struct Upright {
    /// Columns and rows, enough to hold all the slices.
    pub(super) size: [usize; 2],
    /// Where the first column and the first row are, in pixels of the first slice.
    pub(super) start: [f64; 2],
    /// How far each slice is from the first one, in columns and rows.
    drifts: Vec<[f64; 2]>,
}

impl Upright {
    /// Of a volume that leans. The positions are what the files say, and they
    /// may ask for anything: nothing is reserved that is out of proportion.
    pub(super) fn of(volume: &Volume) -> Result<Self, Unfit> {
        let tilt = volume.gantry_tilt.as_ref().ok_or(Unfit::Uneven)?;
        let [_, row_mm, col_mm] = volume.spacing_mm;
        let drifts: Vec<[f64; 2]> = tilt
            .slice_drift_mm
            .iter()
            .map(|[across, down]| [across / col_mm, down / row_mm])
            .collect();
        let sides = [volume.cols, volume.rows];
        let ends = [0, 1].map(|axis| {
            let along = drifts.iter().map(|drift| drift[axis]);
            let least = along.clone().fold(0.0, f64::min);
            let most = along.fold(0.0, f64::max);
            [
                (least + SAME_PIXEL).floor(),
                (most - SAME_PIXEL).ceil().max(0.0),
            ]
        });
        let sides: [f64; 2] = [0, 1].map(|axis| sides[axis] as f64 + ends[axis][1] - ends[axis][0]);
        let [pixels, acquired] = [sides[0] * sides[1], (volume.cols * volume.rows) as f64];
        // What is not a number is not less than another one.
        let fits = pixels <= MAX_PIXELS.min(acquired * MAX_GROWTH);
        if !fits {
            return Err(Unfit::TooLarge);
        }
        Ok(Self {
            size: sides.map(|side| side as usize),
            start: ends.map(|[least, _]| least),
            drifts,
        })
    }

    /// The values of a slice in the new place, by those that it had, in order.
    /// `empty` goes where nothing was acquired.
    pub(super) fn slice(
        &self,
        volume: &Volume,
        slice: usize,
        value: impl Fn(usize) -> f64,
        empty: f64,
    ) -> Vec<f32> {
        let [cols, rows] = self.size;
        // Of each new column and each new row, the two old ones around it and how
        // much of the second one.
        let around = |axis: usize, count: usize, side: usize| -> Vec<Option<(usize, usize, f64)>> {
            let last = (side - 1) as f64;
            let at = |new: usize| {
                let old = new as f64 + self.start[axis] - self.drifts[slice][axis];
                // A pixel is as wide on both sides of its middle.
                (-0.5..=last + 0.5).contains(&old).then(|| {
                    let old = old.clamp(0.0, last);
                    let before = old.floor() as usize;
                    (before, (before + 1).min(side - 1), old.fract())
                })
            };
            (0..count).map(at).collect()
        };
        let across = around(0, cols, volume.cols);
        let down = around(1, rows, volume.rows);
        let mut out = Vec::with_capacity(cols * rows);
        for row in &down {
            for col in &across {
                let mixed = row
                    .zip(*col)
                    .map(|((top, bottom, low), (left, right, far))| {
                        let along = |row: usize| {
                            let row = row * volume.cols;
                            value(row + left) * (1.0 - far) + value(row + right) * far
                        };
                        along(top) * (1.0 - low) + along(bottom) * low
                    });
                out.push(mixed.unwrap_or(empty) as f32);
            }
        }
        out
    }
}
