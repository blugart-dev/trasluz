//! A series as a NIfTI-1 file (`.nii`), for the programs of neuroimaging.
//!
//! The voxels stay as they are and in their order: column, row and slice, as in
//! `probe`. Where they are in the body goes in the matrix of the file. DICOM
//! counts towards the left and the back of the patient, and NIfTI towards the
//! right and the front: the first two rows of the matrix change their sign, and
//! nothing else does.

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use serde::Serialize;

use crate::error::Error;
use crate::volume::Volume;

const HEADER: usize = 348;
/// The header and four zeros, that say that there is nothing between it and
/// the voxels.
const VOXELS_AT: usize = HEADER + 4;
/// How far a slice may be from its place, as a part of the distance between two:
/// the file has one distance for all.
const OUT_OF_PLACE: f64 = 0.05;
/// How far from a right angle two axes may be, as a cosine.
const RIGHT_ANGLE: f64 = 1e-4;

const INT16: i16 = 4;
const FLOAT32: i16 = 16;
const UINT16: i16 = 512;
const MILLIMETRES: u8 = 2;
/// Told from the scanner, and not from any atlas.
const OF_THE_SCANNER: i16 = 1;

type Vector = [f64; 3];

/// Why a series cannot be a NIfTI file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unfit {
    /// Its images do not say where they are, are in colour, or there is only one.
    NoVolume,
    /// Some slice is missing or is not where the others say. The file could not
    /// tell it.
    Uneven,
    TooLarge,
}

/// How the values are stored.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stored {
    /// As in the files, with one scale for all.
    Raw {
        signed: bool,
        slope: f64,
        intercept: f64,
    },
    /// Each slice has its own scale: the values, worked out.
    Values,
}

/// What a file has, for who has asked for it.
#[derive(Debug, Serialize)]
pub(crate) struct Summary {
    /// Columns, rows and slices.
    size: [usize; 3],
    spacing_mm: Vector,
    datatype: &'static str,
    scl_slope: f64,
    scl_inter: f64,
    /// From a voxel to millimetres towards the right, the front and the head.
    affine: [[f64; 4]; 3],
    /// Whether the slices go straight up. If not, as with a tilted scanner, only
    /// the matrix says it, and there is no quaternion.
    straight: bool,
    /// How far the worst slice is from where the matrix puts it.
    largest_error_mm: f64,
}

/// Where the voxels of a volume are, as NIfTI says it.
struct Place {
    /// How far the next column, the next row and the next slice are.
    steps: [Vector; 3],
    origin: Vector,
    largest_error_mm: f64,
}

fn dot(a: Vector, b: Vector) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn length(vector: Vector) -> f64 {
    dot(vector, vector).sqrt()
}

/// From left, back and head to right, front and head.
fn turned([left, back, head]: Vector) -> Vector {
    // Never "-0".
    [0.0 - left, 0.0 - back, head]
}

impl Place {
    fn of(volume: &Volume) -> Result<Self, Unfit> {
        if volume.color || !volume.has_geometry || volume.slices < 2 {
            return Err(Unfit::NoVolume);
        }
        let origins: Vec<Vector> = (0..volume.slices)
            .map(|slice| volume.patient_mm(0, 0, slice))
            .collect::<Result<_, _>>()
            .map_err(|_| Unfit::NoVolume)?;
        let (first, last) = (origins[0], origins[origins.len() - 1]);
        // From end to end, so that small differences do not add up.
        let step: Vector =
            std::array::from_fn(|axis| (last[axis] - first[axis]) / (origins.len() - 1) as f64);
        let error = |(slice, origin): (usize, &Vector)| {
            let away =
                std::array::from_fn(|axis| origin[axis] - first[axis] - step[axis] * slice as f64);
            length(away)
        };
        let largest_error_mm = origins.iter().enumerate().map(error).fold(0.0, f64::max);
        let [_, row_mm, col_mm] = volume.spacing_mm;
        let good = largest_error_mm <= OUT_OF_PLACE * length(step)
            && [length(step), row_mm, col_mm]
                .iter()
                .all(|mm| mm.is_finite() && *mm > 0.0);
        if !good {
            return Err(Unfit::Uneven);
        }
        let steps = [
            volume.row_dir.map(|part| part * col_mm),
            volume.col_dir.map(|part| part * row_mm),
            step,
        ];
        Ok(Self {
            steps: steps.map(turned),
            origin: turned(first),
            largest_error_mm,
        })
    }

    fn spacing(&self) -> Vector {
        self.steps.map(length)
    }

    fn directions(&self) -> [Vector; 3] {
        self.steps.map(|step| {
            let mm = length(step);
            step.map(|part| part / mm)
        })
    }

    fn is_straight(&self) -> bool {
        let [a, b, c] = self.directions();
        [dot(a, b), dot(a, c), dot(b, c)]
            .iter()
            .all(|cosine| cosine.abs() <= RIGHT_ANGLE)
    }

    fn affine(&self) -> [[f64; 4]; 3] {
        std::array::from_fn(|axis| {
            let [a, b, c] = self.steps.map(|step| step[axis]);
            [a, b, c, self.origin[axis]]
        })
    }

    /// The turn as a quaternion, without its first number, and whether the third
    /// axis goes the other way: a turn alone cannot be a mirror.
    fn quaternion(&self) -> ([f64; 3], f64) {
        let [a, b, mut c] = self.directions();
        let cross = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let way = if dot(cross, c) < 0.0 { -1.0 } else { 1.0 };
        c = c.map(|part| part * way);
        // Four times the square of each number: the largest one is not near zero.
        let squares = [
            1.0 + a[0] + b[1] + c[2],
            1.0 + a[0] - b[1] - c[2],
            1.0 - a[0] + b[1] - c[2],
            1.0 - a[0] - b[1] + c[2],
        ];
        let largest = (0..4)
            .max_by(|&i, &j| squares[i].total_cmp(&squares[j]))
            .unwrap_or(0);
        let (yz, xz, xy) = (b[2] - c[1], c[0] - a[2], a[1] - b[0]);
        let numbers = match largest {
            0 => [squares[0], yz, xz, xy],
            1 => [yz, squares[1], b[0] + a[1], c[0] + a[2]],
            2 => [xz, b[0] + a[1], squares[2], c[1] + b[2]],
            _ => [xy, c[0] + a[2], c[1] + b[2], squares[3]],
        };
        let size = numbers.iter().map(|one| one * one).sum::<f64>().sqrt();
        // The first one is taken for positive.
        let sign = if numbers[0] < 0.0 { -1.0 } else { 1.0 };
        let [_, x, y, z] = numbers.map(|one| one * sign / size);
        ([x, y, z], way)
    }
}

impl Stored {
    fn of(volume: &Volume) -> Self {
        let scale = |at: usize| {
            let slice = &volume.data[at];
            (slice.signed, slice.slope, slice.intercept)
        };
        let (signed, slope, intercept) = scale(0);
        match (1..volume.data.len()).all(|at| scale(at) == scale(0)) {
            true => Self::Raw {
                signed,
                slope,
                intercept,
            },
            false => Self::Values,
        }
    }

    /// Its number, its name, and the bits of each value.
    fn kind(self) -> (i16, &'static str, i16) {
        match self {
            Self::Raw { signed: true, .. } => (INT16, "int16", 16),
            Self::Raw { signed: false, .. } => (UINT16, "uint16", 16),
            Self::Values => (FLOAT32, "float32", 32),
        }
    }

    fn scale(self) -> (f64, f64) {
        match self {
            Self::Raw {
                slope, intercept, ..
            } => (slope, intercept),
            Self::Values => (1.0, 0.0),
        }
    }
}

/// The fields of the header that say something: the rest are zeros. None says
/// anything of the patient, not even the description.
fn header(size: [i16; 3], place: &Place, stored: Stored) -> [u8; HEADER] {
    let mut out = [0; HEADER];
    let mut put = |at: usize, bytes: &[u8]| out[at..at + bytes.len()].copy_from_slice(bytes);
    let short = |value: i16| value.to_le_bytes();
    let real = |value: f64| (value as f32).to_le_bytes();
    put(0, &(HEADER as i32).to_le_bytes());
    for (i, side) in [3, size[0], size[1], size[2], 1, 1, 1, 1]
        .into_iter()
        .enumerate()
    {
        put(40 + 2 * i, &short(side));
    }
    let (kind, _, bits) = stored.kind();
    put(70, &short(kind));
    put(72, &short(bits));
    let ([x, y, z], way) = place.quaternion();
    let [col_mm, row_mm, slice_mm] = place.spacing();
    for (i, mm) in [way, col_mm, row_mm, slice_mm].into_iter().enumerate() {
        put(76 + 4 * i, &real(mm));
    }
    put(108, &real(VOXELS_AT as f64));
    let (slope, intercept) = stored.scale();
    put(112, &real(slope));
    put(116, &real(intercept));
    put(123, &[MILLIMETRES]);
    put(
        148,
        concat!("Trasluz ", env!("CARGO_PKG_VERSION")).as_bytes(),
    );
    if place.is_straight() {
        put(252, &short(OF_THE_SCANNER));
        let numbers = [x, y, z].into_iter().chain(place.origin);
        for (i, number) in numbers.enumerate() {
            put(256 + 4 * i, &real(number));
        }
    }
    put(254, &short(OF_THE_SCANNER));
    for (i, number) in place.affine().iter().flatten().enumerate() {
        put(280 + 4 * i, &real(*number));
    }
    put(344, b"n+1\0");
    out
}

/// A volume that fits in a file, with all its slices loaded.
pub(crate) struct Nifti<'a> {
    volume: &'a Volume,
    place: Place,
    stored: Stored,
    size: [i16; 3],
}

impl<'a> Nifti<'a> {
    /// Whether it fits, before its slices are loaded.
    pub(crate) fn check(volume: &Volume) -> Result<(), Unfit> {
        Self::sides(volume)?;
        Place::of(volume).map(|_| ())
    }

    fn sides(volume: &Volume) -> Result<[i16; 3], Unfit> {
        let side = |count: usize| i16::try_from(count).map_err(|_| Unfit::TooLarge);
        Ok([side(volume.cols)?, side(volume.rows)?, side(volume.slices)?])
    }

    pub(crate) fn new(volume: &'a Volume) -> Result<Self, Unfit> {
        let place = Place::of(volume)?;
        let whole = volume.data.len() == volume.slices
            && (volume.data.iter()).all(|slice| slice.raw.len() == volume.rows * volume.cols);
        if !whole {
            return Err(Unfit::NoVolume);
        }
        Ok(Self {
            volume,
            place,
            stored: Stored::of(volume),
            size: Self::sides(volume)?,
        })
    }

    pub(crate) fn summary(&self) -> Summary {
        let (scl_slope, scl_inter) = self.stored.scale();
        Summary {
            size: [self.volume.cols, self.volume.rows, self.volume.slices],
            spacing_mm: self.place.spacing(),
            datatype: self.stored.kind().1,
            scl_slope,
            scl_inter,
            affine: self.place.affine(),
            straight: self.place.is_straight(),
            largest_error_mm: self.place.largest_error_mm,
        }
    }

    fn write_to(&self, mut out: impl Write) -> io::Result<()> {
        out.write_all(&header(self.size, &self.place, self.stored))?;
        out.write_all(&[0; VOXELS_AT - HEADER])?;
        for slice in &self.volume.data {
            let bytes: Vec<u8> = match self.stored {
                // The same bits, with sign or without it.
                Stored::Raw { .. } => slice.raw.iter().flat_map(|raw| raw.to_le_bytes()).collect(),
                Stored::Values => (0..slice.raw.len())
                    .map(|at| f64::from(slice.raw_value_at(at)) * slice.slope + slice.intercept)
                    .flat_map(|value| (value as f32).to_le_bytes())
                    .collect(),
            };
            out.write_all(&bytes)?;
        }
        out.flush()
    }

    /// Half a file is worse than none.
    pub(crate) fn save(&self, path: &Path) -> Result<(), Error> {
        let lost = |error| Error::Io(error).with_path(path);
        let file = File::create(path).map_err(lost)?;
        self.write_to(BufWriter::new(file)).map_err(|error| {
            let _ = fs::remove_file(path);
            lost(error)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The formula of the standard, from the quaternion back to the axes.
    fn axes([b, c, d]: [f64; 3], way: f64) -> [Vector; 3] {
        let a = (1.0 - b * b - c * c - d * d).max(0.0).sqrt();
        [
            [
                a * a + b * b - c * c - d * d,
                2.0 * (b * c + a * d),
                2.0 * (b * d - a * c),
            ],
            [
                2.0 * (b * c - a * d),
                a * a + c * c - b * b - d * d,
                2.0 * (c * d + a * b),
            ],
            [
                2.0 * (b * d + a * c),
                2.0 * (c * d - a * b),
                a * a + d * d - c * c - b * b,
            ]
            .map(|part| part * way),
        ]
    }

    #[test]
    fn a_quaternion_says_the_same_as_the_matrix() {
        let axis = |at: usize, sign: f64| -> Vector {
            std::array::from_fn(|i| if i == at { sign } else { 0.0 })
        };
        let mut all = Vec::new();
        // Every way of lying along the axes, mirrored or not: some have no first
        // number, where the usual formula divides by zero.
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            for signs in 0..8 {
                let sign = |i: usize| if signs >> i & 1 == 1 { -1.0 } else { 1.0 };
                all.push([0, 1, 2].map(|i| axis(order[i], sign(i))));
            }
        }
        // And leaning.
        let (sin, cos) = 0.3_f64.sin_cos();
        all.push([[cos, sin, 0.0], [-sin, cos, 0.0], [0.0, 0.0, 1.0]]);
        all.push([[cos, 0.0, sin], [0.0, -1.0, 0.0], [-sin, 0.0, cos]]);
        for steps in all {
            let place = Place {
                steps,
                origin: [0.0; 3],
                largest_error_mm: 0.0,
            };
            let (numbers, way) = place.quaternion();
            let back = axes(numbers, way);
            for (one, other) in back.iter().flatten().zip(steps.iter().flatten()) {
                assert!((one - other).abs() < 1e-7, "{steps:?}: {back:?}");
            }
        }
    }
}
