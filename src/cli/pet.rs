//! `trasluz pet-volume`: what there is inside a ball of a PET, with the numbers of
//! the viewer.

use std::path::Path;

use serde::Serialize;

use crate::error::Error;
use crate::i18n::Language;
use crate::privacy::safe_warning;
use crate::viewer::{Asked, MOST_RADIUS, Measured, Meter, Rule};
use crate::volume::{Volume, load_selected_series_everywhere};

use super::messages::said;
use super::options::Options;
use super::{write_json, write_warnings};

/// Where the middle of the ball is.
enum Middle {
    Voxel([usize; 3]),
    Point([f64; 3]),
}

impl Middle {
    fn asked(lang: Language, options: &mut Options) -> Result<Self, Error> {
        match (options.has("voxel"), options.has("point")) {
            (true, false) => options.voxel().map(Self::Voxel),
            (false, true) => options.point().map(Self::Point),
            _ => Err(said(lang.texts().cli.one_middle.to_string())),
        }
    }

    fn in_mm(&self, lang: Language, volume: &Volume) -> Result<[f64; 3], Error> {
        match self {
            Self::Point(point) => Ok(*point),
            Self::Voxel(voxel) => {
                super::is_inside(lang, volume, *voxel)?;
                let [x, y, z] = *voxel;
                volume.patient_mm(x, y, z)
            }
        }
    }
}

fn rule(lang: Language, options: &mut Options) -> Result<Rule, Error> {
    let rule = match (options.has("percent"), options.has("suv")) {
        (false, false) => Some(Rule::All),
        (true, false) => Rule::percent(options.measure("percent", 100.0)?),
        (false, true) => Rule::suv(options.measure("suv", f64::MAX)?),
        (true, true) => None,
    };
    rule.ok_or_else(|| said(lang.texts().cli.one_threshold.to_string()))
}

#[derive(Serialize)]
struct Told {
    #[serde(flatten)]
    measured: Measured,
    warnings: Vec<String>,
}

pub(super) fn command(dir: &Path, lang: Language, options: &mut Options) -> Result<u8, Error> {
    let series_uid = options.text("series")?;
    let middle = Middle::asked(lang, options)?;
    let radius = options.measure("radius", MOST_RADIUS)?;
    let rule = rule(lang, options)?;
    options.finish()?;

    let selected = load_selected_series_everywhere(dir, &series_uid)?;
    let volume = &selected.volume;
    let asked = Asked {
        center: middle.in_mm(lang, volume)?,
        radius,
        rule,
    };
    let measured = Meter::open(dir)?.measure(volume, &asked);
    let measured = measured.map_err(|why| said(why.message(lang)))?;
    // The check has read them again.
    selected.check_unchanged()?;
    let warnings: Vec<String> = volume
        .warnings
        .iter()
        .map(|one| safe_warning(one))
        .collect();
    write_warnings(lang, &warnings)?;
    let json = serde_json::to_string(&Told { measured, warnings })
        .map_err(|err| Error::Render(format!("JSON serialization failed: {err}")))?;
    write_json(&json).map(|()| 0)
}
