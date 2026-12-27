//! The volumes of a PET for who does not look at the page: the command
//! `pet-volume` and the tool of the MCP server. The numbers are worked out where
//! those of the page are, and the voxels are called as the other commands do.

use std::path::Path;

use serde::Serialize;

use crate::doctor::{Album, DoctorOptions, Grid, Language, NoUptake, Unit, check_path, number};
use crate::error::Error;
use crate::volume::Volume;

use super::images::{Images, usable_grid};
use super::places::Places;
use super::uptake::why_covered;
use super::voi::{self, Ball, Found, Nothing, Rule};

/// How far a slice may be from where the grid has it, in voxels: the grid is even,
/// and those of a scanner are only nearly so.
const SAME_PLACE: f64 = 0.25;

/// A ball, and what is counted of it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Asked {
    /// Its middle, in mm of the patient.
    pub(crate) center: [f64; 3],
    pub(crate) radius: f64,
    pub(crate) rule: Rule,
}

#[derive(Debug, Serialize)]
struct Voxel {
    x: usize,
    y: usize,
    z: usize,
}

#[derive(Debug, Serialize)]
struct Highest {
    voxel: Voxel,
    patient_mm: [f64; 3],
}

/// What there is inside a ball, with the names that programs see.
#[derive(Debug, Serialize)]
pub(crate) struct Measured {
    unit: &'static str,
    center_mm: [f64; 3],
    radius_mm: f64,
    /// Nothing if all the ball is counted.
    counted_from_suv: Option<f64>,
    voxels: usize,
    volume_ml: f64,
    suv_max: f64,
    suv_mean: f64,
    /// Nothing if it cannot be known.
    suv_peak: Option<f64>,
    tlg_g: f64,
    max: Highest,
    parts: usize,
    goes_on_outside: bool,
}

/// Why there are no numbers.
#[derive(Debug)]
pub(crate) enum Refusal {
    /// It is not a PET, or its slices do not make a block.
    NotFit,
    NoUptake(NoUptake),
    /// The check has other slices in the series than the volume that was asked for.
    OtherSlices,
    Unreadable,
    Nothing(Nothing),
}

impl Refusal {
    /// Without anything that the files have written.
    pub(crate) fn message(&self, lang: Language) -> String {
        let texts = &lang.texts().cli;
        let text = match self {
            Self::NotFit => texts.pet_only,
            Self::NoUptake(reason) => return why_covered(reason, lang),
            Self::OtherSlices => texts.pet_other_slices,
            Self::Unreadable => texts.pet_unreadable,
            Self::Nothing(Nothing::Outside) => texts.pet_outside,
            Self::Nothing(Nothing::Missing) => texts.pet_missing,
            Self::Nothing(Nothing::TooMany) => texts.pet_too_many,
            Self::Nothing(Nothing::Empty(None)) => texts.pet_empty,
            Self::Nothing(Nothing::Empty(Some(suv))) => {
                return (texts.pet_below)(&short(*suv, lang));
            }
        };
        text.to_string()
    }
}

/// With two decimals, or three figures if it is small.
fn short(suv: f64, lang: Language) -> String {
    let decimals = match suv {
        _ if suv.fract() == 0.0 => 0,
        _ if suv >= 0.1 => 2,
        _ => (2.0 - suv.log10().floor()).min(30.0) as usize,
    };
    lang.decimal(suv, decimals)
}

/// A folder that was checked, to measure its PET.
#[derive(Debug)]
pub(crate) struct Meter {
    images: Images,
    /// The UID of each series, in the order of the albums.
    uids: Vec<String>,
}

impl Meter {
    /// Checks the folder as the viewer does: what a PET says of its dose is known
    /// from all of its files.
    pub(crate) fn open(dir: &Path) -> Result<Self, Error> {
        // The UIDs as they are in the files. Nothing of the report is told.
        let mut options = DoctorOptions::new(Language::En, true);
        options.show_thumbnails = false;
        let checked = check_path(dir, &options)?;
        let mut uids = vec![String::new(); checked.albums.len()];
        for series in checked
            .report
            .studies
            .iter()
            .flat_map(|study| &study.series)
        {
            let at = number(series).parse::<usize>().ok();
            if let Some(uid) = at.and_then(|at| uids.get_mut(at.checked_sub(1)?)) {
                uid.clone_from(&series.uid);
            }
        }
        let places = Places::new(&checked.report, &checked.albums);
        Ok(Self {
            images: Images::new(checked, places),
            uids,
        })
    }

    /// Forgets the voxels, and not the check.
    pub(crate) fn rest(&self) {
        self.images.rest();
    }

    /// Of the series of a volume, which need not have its pixels.
    pub(crate) fn measure(&self, volume: &Volume, asked: &Asked) -> Result<Measured, Refusal> {
        // A part of a series is not a series for the check.
        let base = volume.series_uid.split('#').next();
        let mut same = (0..self.uids.len()).filter(|&at| Some(self.uids[at].as_str()) == base);
        let (Some(series), None) = (same.next(), same.next()) else {
            return Err(Refusal::OtherSlices);
        };
        let album = self.images.album(series).ok_or(Refusal::OtherSlices)?;
        if let Some(reason) = album.no_uptake.as_ref().filter(|_| album.is_pet) {
            return Err(Refusal::NoUptake(reason.clone()));
        }
        let grid = usable_grid(album).filter(|_| matches!(album.unit, Unit::Suv(_)));
        let grid = grid.ok_or(Refusal::NotFit)?;
        let images = images_of(volume, album, grid).ok_or(Refusal::OtherSlices)?;
        let ball = Ball {
            center: asked.center,
            radius: asked.radius,
        };
        let found = self
            .images
            .measure(series, |uptake| voi::work(uptake, ball, asked.rule))
            .ok_or(Refusal::Unreadable)?
            .map_err(Refusal::Nothing)?;
        let voxel = voxel_of(found.region.top, grid, &images).ok_or(Refusal::OtherSlices)?;
        Ok(told(&found, asked, voxel, grid, album.unit))
    }
}

fn told(found: &Found, asked: &Asked, voxel: Voxel, grid: &Grid, unit: Unit) -> Measured {
    let region = &found.region;
    Measured {
        unit: unit.name(),
        center_mm: asked.center,
        radius_mm: asked.radius,
        counted_from_suv: region.from,
        voxels: region.count,
        volume_ml: found.ml,
        suv_max: region.max,
        suv_mean: found.mean,
        suv_peak: found.peak,
        tlg_g: found.mean * found.ml,
        max: Highest {
            voxel,
            patient_mm: voi::place(grid, region.top),
        },
        parts: found.pieces,
        goes_on_outside: region.goes_on,
    }
}

/// Which image of the album each slice of a volume is, if they are the same ones.
fn images_of(volume: &Volume, album: &Album, grid: &Grid) -> Option<Vec<usize>> {
    let same_size = grid.image == [volume.cols, volume.rows];
    if !same_size || volume.slices != album.slices.len() {
        return None;
    }
    let mut left: Vec<Option<usize>> = vec![None; grid.size[2]];
    for (image, &layer) in grid.layers.iter().enumerate() {
        left[layer] = Some(image);
    }
    let image_at = |slice: usize| {
        let there = volume.patient_mm(0, 0, slice).ok()?;
        let along: f64 = (0..3)
            .map(|side| (there[side] - grid.origin[side]) * grid.directions[2][side])
            .sum();
        let layer = (along / grid.mm[2]).round();
        let layer = (layer >= 0.0 && layer < grid.size[2] as f64).then_some(layer as usize)?;
        // Each one once.
        let image = left[layer].take()?;
        let [col, row] = grid.shifts[image];
        let here = voi::place(grid, [col, row, layer]);
        let near = (0..3).all(|axis| {
            let away: f64 = (0..3)
                .map(|side| (there[side] - here[side]) * grid.directions[axis][side])
                .sum();
            away.abs() <= SAME_PLACE * grid.mm[axis]
        });
        near.then_some(image)
    };
    (0..volume.slices).map(image_at).collect()
}

/// The voxel of a volume that is at a point of the grid.
fn voxel_of([col, row, layer]: [usize; 3], grid: &Grid, images: &[usize]) -> Option<Voxel> {
    let image = grid.layers.iter().position(|&one| one == layer)?;
    let [left, top] = grid.shifts[image];
    Some(Voxel {
        x: col.checked_sub(left)?,
        y: row.checked_sub(top)?,
        z: images.iter().position(|&one| one == image)?,
    })
}
