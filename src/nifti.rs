//! A series as a NIfTI-1 file (`.nii` or `.nii.gz`), for the programs of neuroimaging.
//!
//! The voxels stay as they are and in their order: column, row and slice, as in
//! `probe`. Where they are in the body goes in the matrix of the file. DICOM
//! counts towards the left and the back of the patient, and NIfTI towards the
//! right and the front: the first two rows of the matrix change their sign, and
//! nothing else does.
//!
//! What the file cannot tell as it is, is not decided here: a tilted scanner is
//! refused until somebody says what to do with it, and the scale of Philips is
//! used only if it is asked for.

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use serde::Serialize;

use crate::error::Error;
use crate::gzip::Gzip;
use crate::volume::{SliceData, Volume, philips::warnings_with_it};

mod place;
mod upright;

use place::Place;
use upright::Upright;

const HEADER: usize = 348;
/// The header and four zeros, that say that there is nothing between it and
/// the voxels.
const VOXELS_AT: usize = HEADER + 4;

const INT16: i16 = 4;
const FLOAT32: i16 = 16;
const UINT16: i16 = 512;
const MILLIMETRES: u8 = 2;
/// Told from the scanner, and not from any atlas.
const OF_THE_SCANNER: i16 = 1;

/// Why a series cannot be a NIfTI file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Unfit {
    /// Its images do not say where they are, are in colour, or there is only one.
    NoVolume,
    /// Some slice is missing or is not where the others say. The file could not
    /// tell it.
    Uneven,
    TooLarge,
    /// The scanner was tilted this many degrees, and nobody has said what to do.
    Tilted(f64),
    /// The scale of Philips was asked for, and some slice does not say it without
    /// a doubt.
    NoPhilipsScale,
}

/// What to do with the slices of a tilted scanner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tilt {
    /// To move them until they are one on top of another.
    Resample,
    /// To leave them as they are, and say it only in the matrix.
    Matrix,
}

/// The two names that programs know these files by. One with another name would
/// not be opened, or not as what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Packing {
    Plain,
    Gzip,
}

impl Packing {
    pub(crate) fn of(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
        match name {
            name if name.ends_with(".nii") => Some(Self::Plain),
            name if name.ends_with(".nii.gz") => Some(Self::Gzip),
            _ => None,
        }
    }
}

/// Which values to save.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Values {
    /// Those of the rescale of the standard, as everywhere else in the program.
    #[default]
    Standard,
    /// Those that Philips calls floating point, by its private scale.
    Philips,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Choices {
    pub(crate) tilt: Option<Tilt>,
    pub(crate) values: Values,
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
    /// Worked out: each slice has its own scale, or was moved.
    Worked,
}

/// What a file has, for who has asked for it.
#[derive(Debug, Serialize)]
pub(crate) struct Summary {
    /// Columns, rows and slices.
    size: [usize; 3],
    spacing_mm: [f64; 3],
    datatype: &'static str,
    scl_slope: f64,
    scl_inter: f64,
    /// Which ones they are, as they were asked for.
    values: Values,
    /// From a voxel to millimetres towards the right, the front and the head.
    affine: [[f64; 4]; 3],
    /// Whether the slices go straight up. If not, only the matrix says it, and
    /// there is no quaternion.
    straight: bool,
    /// Of the scanner, if it was tilted.
    #[serde(skip_serializing_if = "Option::is_none")]
    gantry_tilt_deg: Option<f64>,
    /// Whether the slices were moved within their plane to go straight up, and
    /// the value where nothing was acquired.
    resampled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    fill_value: Option<f64>,
    /// How far the worst slice is from where the matrix puts it.
    largest_error_mm: f64,
    pub(crate) warnings: Vec<String>,
}

impl Stored {
    fn of(volume: &Volume, scales: &[[f64; 2]]) -> Self {
        let kind = |at: usize| (volume.data[at].signed, scales[at]);
        let (signed, [slope, intercept]) = kind(0);
        let even = (1..scales.len()).all(|at| kind(at) == kind(0));
        // In NIfTI, a slope of 0 is that there is no scale.
        match even && slope as f32 != 0.0 {
            true => Self::Raw {
                signed,
                slope,
                intercept,
            },
            false => Self::Worked,
        }
    }

    /// Its number, its name, and the bits of each value.
    fn kind(self) -> (i16, &'static str, i16) {
        match self {
            Self::Raw { signed: true, .. } => (INT16, "int16", 16),
            Self::Raw { signed: false, .. } => (UINT16, "uint16", 16),
            Self::Worked => (FLOAT32, "float32", 32),
        }
    }

    fn scale(self) -> (f64, f64) {
        match self {
            Self::Raw {
                slope, intercept, ..
            } => (slope, intercept),
            Self::Worked => (1.0, 0.0),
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
    choices: Choices,
    /// Of the volume, and then of the file.
    leans: bool,
    place: Place,
    /// Slope and intercept of each slice.
    scales: Vec<[f64; 2]>,
    stored: Stored,
    size: [i16; 3],
    /// If the slices are moved, and the value where there are none.
    upright: Option<(Upright, f64)>,
}

fn sides(sides: [usize; 3]) -> Result<[i16; 3], Unfit> {
    let [cols, rows, slices] = sides.map(i16::try_from);
    match (cols, rows, slices) {
        (Ok(cols), Ok(rows), Ok(slices)) => Ok([cols, rows, slices]),
        _ => Err(Unfit::TooLarge),
    }
}

fn value(slice: &SliceData, [slope, intercept]: [f64; 2], at: usize) -> f64 {
    f64::from(slice.raw_value_at(at)) * slope + intercept
}

impl<'a> Nifti<'a> {
    /// Whether it fits, before its slices are loaded.
    pub(crate) fn check(volume: &'a Volume, choices: Choices) -> Result<(), Unfit> {
        Self::plan(volume, choices).map(|_| ())
    }

    fn plan(volume: &'a Volume, choices: Choices) -> Result<Self, Unfit> {
        let size = sides([volume.cols, volume.rows, volume.slices])?;
        let place = Place::of(volume)?;
        let scales: Option<Vec<[f64; 2]>> = match choices.values {
            Values::Standard => Some(
                (volume.data.iter())
                    .map(|slice| [slice.slope, slice.intercept])
                    .collect(),
            ),
            Values::Philips => volume.philips.iter().copied().collect(),
        };
        let scales = scales
            .filter(|scales| scales.len() == volume.slices)
            .ok_or(Unfit::NoPhilipsScale)?;
        let mut plan = Self {
            volume,
            choices,
            leans: place.leans,
            place,
            stored: Stored::of(volume, &scales),
            scales,
            size,
            upright: None,
        };
        if plan.leans {
            let degrees = (volume.gantry_tilt.as_ref()).map_or(0.0, |tilt| tilt.angle_deg);
            match choices.tilt {
                None => return Err(Unfit::Tilted(degrees)),
                Some(Tilt::Matrix) => {}
                Some(Tilt::Resample) => {
                    let upright = Upright::of(volume)?;
                    let [cols, rows] = upright.size;
                    plan.size = sides([cols, rows, volume.slices])?;
                    plan.place = plan.place.straightened(volume, upright.start);
                    plan.stored = Stored::Worked;
                    plan.upright = Some((upright, 0.0));
                }
            }
        }
        Ok(plan)
    }

    pub(crate) fn new(volume: &'a Volume, choices: Choices) -> Result<Self, Unfit> {
        let mut nifti = Self::plan(volume, choices)?;
        let whole = volume.data.len() == volume.slices
            && (volume.data.iter()).all(|slice| slice.raw.len() == volume.rows * volume.cols);
        if !whole {
            return Err(Unfit::NoVolume);
        }
        if let Some((_, empty)) = &mut nifti.upright {
            // Air, in a CT, and nothing in the rest.
            *empty = (volume.data.iter().zip(&nifti.scales))
                .flat_map(|(slice, scale)| (0..slice.raw.len()).map(|at| value(slice, *scale, at)))
                .fold(f64::INFINITY, f64::min);
        }
        Ok(nifti)
    }

    pub(crate) fn summary(&self) -> Summary {
        let (scl_slope, scl_inter) = self.stored.scale();
        let mut warnings = match self.choices.values {
            Values::Standard => self.volume.warnings.clone(),
            Values::Philips => warnings_with_it(self.volume),
        };
        if let Some((_, empty)) = &self.upright {
            warnings.push(format!(
                "the slices were moved within their plane to stand one on top of another: their values are interpolated between the pixels of each slice, and there is {empty} where nothing was acquired"
            ));
        } else if self.leans {
            warnings.push(
                "the slices lean, and only the matrix of the file (sform) says it: ITK, and the programs that are made with it, do not open a file like this"
                    .to_string(),
            );
        }
        let tilt = self.volume.gantry_tilt.as_ref().filter(|_| self.leans);
        Summary {
            size: self.size.map(|side| side as usize),
            spacing_mm: self.place.spacing(),
            datatype: self.stored.kind().1,
            scl_slope,
            scl_inter,
            values: self.choices.values,
            affine: self.place.affine(),
            straight: self.place.is_straight(),
            gantry_tilt_deg: tilt.map(|tilt| tilt.signed_angle_deg),
            resampled: self.upright.is_some(),
            fill_value: self.upright.as_ref().map(|(_, empty)| *empty),
            largest_error_mm: self.place.largest_error_mm,
            warnings,
        }
    }

    pub(crate) fn warnings(&self) -> Vec<String> {
        self.summary().warnings
    }

    fn write_to(&self, out: &mut impl Write) -> io::Result<()> {
        out.write_all(&header(self.size, &self.place, self.stored))?;
        out.write_all(&[0; VOXELS_AT - HEADER])?;
        for (at, (slice, scale)) in self.volume.data.iter().zip(&self.scales).enumerate() {
            let real = |values: Vec<f32>| values.into_iter().flat_map(f32::to_le_bytes).collect();
            let value = |at: usize| value(slice, *scale, at);
            let bytes: Vec<u8> = match (&self.upright, self.stored) {
                (Some((upright, empty)), _) => real(upright.slice(self.volume, at, value, *empty)),
                // The same bits, with sign or without it.
                (None, Stored::Raw { .. }) => {
                    slice.raw.iter().flat_map(|raw| raw.to_le_bytes()).collect()
                }
                (None, Stored::Worked) => {
                    real((0..slice.raw.len()).map(|at| value(at) as f32).collect())
                }
            };
            out.write_all(&bytes)?;
        }
        Ok(())
    }

    /// Half a file is worse than none. One that is there is only touched if this
    /// `replaces` it.
    pub(crate) fn save(&self, path: &Path, packing: Packing, replaces: bool) -> Result<(), Error> {
        let lost = |error| Error::Io(error).with_path(path);
        let file = match replaces {
            true => File::create(path),
            false => File::create_new(path),
        };
        let mut file = BufWriter::new(file.map_err(lost)?);
        let saved = match packing {
            Packing::Plain => self.write_to(&mut file).and_then(|()| file.flush()),
            Packing::Gzip => Gzip::new(&mut file).and_then(|mut gzip| {
                self.write_to(&mut gzip)?;
                gzip.finish()
            }),
        };
        drop(file);
        saved.map_err(|error| {
            let _ = fs::remove_file(path);
            lost(error)
        })
    }
}
