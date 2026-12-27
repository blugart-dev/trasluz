//! A small PET with two spots, whose voxels have three different sides.

use super::facts::*;
use super::viewer::image;
use super::*;

pub const COLS: usize = 22;
pub const ROWS: usize = 20;
pub const SLICES: usize = 16;
/// Between slices, rows and columns.
pub const MM: [f64; 3] = [3.27, 4.1, 3.9];

/// A bright spot, a smaller one next to it, and a little of everything.
pub fn stored([slice, row, col]: [usize; 3]) -> i32 {
    let far = |at: [f64; 3]| {
        [slice, row, col]
            .iter()
            .zip(at)
            .zip(MM)
            .map(|((here, at), mm)| ((*here as f64 - at) * mm).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let spot = |mm: f64, high: f64, wide: f64| high * (-(mm / wide).powi(2)).exp();
    let noise = (col * 7919 + row * 104_729 + slice * 1_299_709 + 17) % 97;
    let real = spot(far([7.3, 9.2, 10.4]), 9000.0, 11.0)
        + spot(far([7.0, 9.0, 16.0]), 5000.0, 5.0)
        + noise as f64;
    // As each slice has its own scale: see `dosed`.
    (real * 30.0 / (2.0 + slice as f64)).round() as i32
}

pub fn write(dir: &TempDir, series: usize, change: impl Fn(&mut ImageSpec, usize)) {
    for slice in 0..SLICES {
        let mut spec = image(&series.to_string(), slice);
        (spec.rows, spec.cols) = (ROWS as u16, COLS as u16);
        spec.spacing = [MM[1], MM[2]];
        spec.samples = (0..ROWS * COLS)
            .map(|at| stored([slice, at / COLS, at % COLS]))
            .collect();
        spec.ipp = [-40.0, -35.0, 100.0 + MM[0] * slice as f64];
        dosed(&mut spec, slice, &USUAL);
        change(&mut spec, slice);
        // One that is not there has no name.
        if !spec.series_uid.is_empty() {
            dir.write(&format!("S{series}-{slice:02}"), &image_bytes(&spec));
        }
    }
}

/// Where a slice, a row and a column are in the patient.
pub fn place([slice, row, col]: [f64; 3]) -> [f64; 3] {
    [
        -40.0 + MM[2] * col,
        -35.0 + MM[1] * row,
        100.0 + MM[0] * slice,
    ]
}
