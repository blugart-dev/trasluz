//! `trasluz nifti`: a series as a NIfTI file, or all those of a folder at once.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::doctor::Status;
use crate::error::Error;
use crate::i18n::Language;
use crate::nifti::{Choices, Nifti, Packing, Summary, Tilt, Unfit, Values};
use crate::privacy::safe_warning;
use crate::volume::{
    SelectedSeries, is_of_several_people, load_selected_series_everywhere, safe_skip_reason,
    scan_selected_everywhere,
};

use super::doctor::{NO_VOLUME, exit_code};
use super::messages::said;
use super::options::Options;
use super::{numbers_of_the_check, write_json, write_warnings};

pub(super) fn command(dir: &Path, lang: Language, options: &mut Options) -> Result<u8, Error> {
    match options.flag("all")? {
        true => save_all(dir, lang, options),
        false => save_one(dir, lang, options).map(|()| 0),
    }
}

/// What to do with a series, and whether a file that is there is replaced.
fn choices(options: &mut Options) -> Result<(Choices, bool), Error> {
    let tilts = [("resample", Tilt::Resample), ("matrix", Tilt::Matrix)];
    let scales = [("standard", Values::Standard), ("philips", Values::Philips)];
    let choices = Choices {
        tilt: options.one_of("tilt", &tilts)?,
        values: options.one_of("scale", &scales)?.unwrap_or_default(),
    };
    Ok((choices, options.flag("force")?))
}

/// Why there is no file of a series.
enum Refusal {
    Unfit(Unfit),
    /// It was there before, and was not touched.
    There,
    CannotWrite,
    SeveralPeople,
    /// Its files are not the ones that were there when the folder was read.
    Changed,
    /// Its files do not make a series, or cannot be read. Without anything that they
    /// say.
    Unusable(String),
}

impl Refusal {
    /// The same in every language.
    fn code(&self) -> &'static str {
        match self {
            Self::Unfit(Unfit::NoVolume) => "no_volume",
            Self::Unfit(Unfit::Uneven) => "uneven",
            Self::Unfit(Unfit::TooLarge) => "too_large",
            Self::Unfit(Unfit::Tilted(_)) => "tilted",
            Self::Unfit(Unfit::NoPhilipsScale) => "no_philips_scale",
            Self::There => "already_there",
            Self::CannotWrite => "cannot_write",
            Self::SeveralPeople => "several_people",
            Self::Changed => "changed",
            Self::Unusable(_) => "unusable",
        }
    }

    fn message(&self, lang: Language, series: &str, file: &str) -> String {
        let texts = &lang.texts().cli;
        match self {
            Self::Unfit(Unfit::NoVolume) => texts.nifti_no_volume.to_string(),
            Self::Unfit(Unfit::Uneven) => texts.nifti_uneven.to_string(),
            Self::Unfit(Unfit::TooLarge) => texts.nifti_too_large.to_string(),
            Self::Unfit(Unfit::Tilted(degrees)) => (texts.nifti_tilted)(&lang.decimal(*degrees, 1)),
            Self::Unfit(Unfit::NoPhilipsScale) => texts.nifti_no_philips_scale.to_string(),
            Self::There => (texts.nifti_there)(file),
            Self::CannotWrite => (texts.cannot_write)(file),
            Self::SeveralPeople => (texts.series_of_several)(series),
            Self::Changed => texts.files_changed.to_string(),
            Self::Unusable(reason) => (texts.series_skipped)(series, reason),
        }
    }

    /// Why the slices of a series could not be loaded.
    fn unloaded(error: &Error) -> Self {
        match error {
            Error::Path { source, .. } => Self::unloaded(source),
            Error::Changed => Self::Changed,
            other => Self::Unusable(safe_skip_reason(&other.to_string())),
        }
    }

    /// Why a series is not among those of the folder.
    fn skipped(reason: &str) -> Self {
        match is_of_several_people(reason) {
            true => Self::SeveralPeople,
            false => Self::Unusable(safe_skip_reason(reason)),
        }
    }
}

/// A folder is not replaced either way: that is another mistake.
fn is_there(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|there| !there.is_dir())
}

/// Writes it, and says what it has.
fn save(nifti: &Nifti<'_>, out: &Path, packing: Packing, replaces: bool) -> Result<(), Refusal> {
    let already = |error: &Error| {
        matches!(error, Error::Path { source, .. }
            if matches!(&**source, Error::Io(error) if error.kind() == ErrorKind::AlreadyExists))
    };
    let saved = nifti.save(out, packing, replaces);
    saved.map_err(|error| match already(&error) && is_there(out) {
        true => Refusal::There,
        false => Refusal::CannotWrite,
    })
}

fn as_json(what: &impl Serialize) -> Result<String, Error> {
    serde_json::to_string(what)
        .map_err(|err| Error::Render(format!("JSON serialization failed: {err}")))
}

fn save_one(dir: &Path, lang: Language, options: &mut Options) -> Result<(), Error> {
    let series_uid = options.text("series")?;
    let out = PathBuf::from(options.required("out")?);
    let (choices, replaces) = choices(options)?;
    options.finish()?;
    let name_is_wrong = || said(lang.texts().cli.nifti_name.to_string());
    let packing = Packing::of(&out).ok_or_else(name_is_wrong)?;
    let refused = |why: Refusal| said(why.message(lang, &series_uid, &out.display().to_string()));
    // Before the work of reading the series, and again when it is written.
    if !replaces && is_there(&out) {
        return Err(refused(Refusal::There));
    }
    let unfit = |why| refused(Refusal::Unfit(why));
    let mut selected = load_selected_series_everywhere(dir, &series_uid)?;
    Nifti::check(&selected.volume, choices).map_err(unfit)?;
    selected.load_all_slices()?;
    let nifti = Nifti::new(&selected.volume, choices).map_err(unfit)?;
    write_warnings(lang, &nifti.warnings())?;
    save(&nifti, &out, packing, replaces).map_err(refused)?;
    write_json(&as_json(&nifti.summary())?)
}

#[derive(Serialize)]
struct Saved {
    series_id: String,
    file: String,
    #[serde(flatten)]
    summary: Summary,
}

#[derive(Serialize)]
struct Refused {
    series_id: String,
    code: &'static str,
    message: String,
    /// Its file is in the folder, and it is one of before.
    earlier_file: bool,
}

/// What was done with a folder. Nothing of what its files say is here, nor how they
/// are called: only the numbers that `doctor` gives to the series.
#[derive(Serialize, Default)]
struct Outcome {
    saved: Vec<Saved>,
    refused: Vec<Refused>,
    /// Files with the names of this command that were in the folder: they may be of
    /// somebody else, and their names do not say it.
    earlier_files: Vec<String>,
    /// Files that are not of any series, or cannot be read.
    skipped_files: usize,
}

const ENDINGS: [&str; 2] = [".nii.gz", ".nii"];

/// If it is how this command calls a file.
fn is_our_name(name: &str) -> bool {
    let series = ENDINGS.iter().find_map(|ending| name.strip_suffix(ending));
    let number = series.and_then(|series| {
        let starts = ["series-", "other-"];
        starts.iter().find_map(|start| series.strip_prefix(start))
    });
    number.is_some_and(|text| !text.is_empty() && text.bytes().all(|one| one.is_ascii_digit()))
}

impl Outcome {
    /// Looks for what was in the folder and is not of this time.
    fn look_for_earlier(&mut self, folder: &Path) {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        self.earlier_files = entries
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| is_our_name(name) && is_there(&folder.join(name)))
            .filter(|name| self.saved.iter().all(|one| one.file != *name))
            .collect();
        self.earlier_files.sort();
        for one in &mut self.refused {
            one.earlier_file = ENDINGS.iter().any(|ending| {
                let file = format!("{}{ending}", one.series_id);
                self.earlier_files.contains(&file)
            });
        }
    }

    /// What could not be done goes before what the series are.
    fn exit_code(&self) -> u8 {
        let has = |codes: &[&str]| self.refused.iter().any(|one| codes.contains(&one.code));
        if has(&["already_there", "cannot_write", "changed"]) {
            return 1;
        }
        if self.saved.is_empty() {
            return exit_code(Status::NoStudies);
        }
        // Those that are no volume by their nature are not missed.
        match self.refused.iter().all(|one| one.code == "no_volume") {
            true => 0,
            false => NO_VOLUME,
        }
    }
}

/// How each series is called: with the number of the check, if it can be told which
/// one it is.
struct Names {
    numbers: BTreeMap<String, Option<String>>,
    others: usize,
}

impl Names {
    fn of(&mut self, uid: &str) -> String {
        self.numbers.remove(uid).flatten().unwrap_or_else(|| {
            self.others += 1;
            format!("other-{}", self.others)
        })
    }
}

/// Reads a series and saves it. The folder is made for the first one that is saved.
fn save_into(
    folder: &Path,
    file: &str,
    selected: &mut SelectedSeries,
    (choices, packing, replaces): (Choices, Packing, bool),
) -> Result<Summary, Refusal> {
    let out = folder.join(file);
    if !replaces && is_there(&out) {
        return Err(Refusal::There);
    }
    Nifti::check(&selected.volume, choices).map_err(Refusal::Unfit)?;
    let loaded = selected.load_all_slices();
    loaded.map_err(|error| Refusal::unloaded(&error))?;
    let nifti = Nifti::new(&selected.volume, choices).map_err(Refusal::Unfit)?;
    if !folder.is_dir() {
        fs::create_dir(folder).map_err(|_| Refusal::CannotWrite)?;
    }
    save(&nifti, &out, packing, replaces)?;
    let mut summary = nifti.summary();
    for warning in &mut summary.warnings {
        *warning = safe_warning(warning);
    }
    Ok(summary)
}

fn save_all(dir: &Path, lang: Language, options: &mut Options) -> Result<u8, Error> {
    let texts = &lang.texts().cli;
    let folder = PathBuf::from(options.required("out")?);
    let endings = [("nii.gz", Packing::Gzip), ("nii", Packing::Plain)];
    let packing = options.one_of("as", &endings)?.unwrap_or(Packing::Gzip);
    let (choices, replaces) = choices(options)?;
    if options.has("series") {
        return Err(said(texts.nifti_all_or_one.to_string()));
    }
    options.finish()?;
    // One that is not there is made, and not those before it: it may be a mistake.
    let parent = folder.parent().filter(|parent| *parent != Path::new(""));
    if !folder.is_dir() && (folder.exists() || parent.is_some_and(|parent| !parent.is_dir())) {
        return Err(said((texts.cannot_write)(&folder.display().to_string())));
    }
    let ending = match packing {
        Packing::Gzip => "nii.gz",
        Packing::Plain => "nii",
    };

    let (all, skipped) = scan_selected_everywhere(dir)?;
    let mut names = Names {
        numbers: numbers_of_the_check(dir),
        others: 0,
    };
    let mut outcome = Outcome::default();
    let refuse = |why: &Refusal, series_id: String, file: &str| Refused {
        code: why.code(),
        message: why.message(lang, &series_id, file),
        series_id,
        earlier_file: false,
    };
    for mut selected in all {
        let series_id = names.of(&selected.volume.series_uid);
        let file = format!("{series_id}.{ending}");
        let how = (choices, packing, replaces);
        match save_into(&folder, &file, &mut selected, how) {
            Ok(summary) => {
                // It may take a while: what is done is told meanwhile.
                let _ = writeln!(io::stderr(), "{file}");
                outcome.saved.push(Saved {
                    series_id,
                    file,
                    summary,
                });
            }
            Err(why) => outcome.refused.push(refuse(&why, series_id, &file)),
        }
    }
    for entry in skipped {
        match entry.uid {
            Some(uid) => {
                let why = Refusal::skipped(&entry.reason);
                outcome.refused.push(refuse(&why, names.of(&uid), ""));
            }
            None => outcome.skipped_files += 1,
        }
    }
    outcome.look_for_earlier(&folder);
    let [saved, refused] = [outcome.saved.len(), outcome.refused.len()];
    let done = (texts.nifti_all_done)(&lang.integer(saved), &lang.integer(refused));
    let _ = writeln!(io::stderr(), "{done}");
    if !outcome.earlier_files.is_empty() {
        let earlier = lang.integer(outcome.earlier_files.len());
        let _ = writeln!(io::stderr(), "{}", (texts.nifti_earlier)(&earlier));
    }
    write_json(&as_json(&outcome)?)?;
    Ok(outcome.exit_code())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Folder, slice};

    /// The disc is changed for the one of somebody else after the first series.
    #[test]
    fn a_series_is_not_saved_with_the_pixels_of_another_disc() {
        let (disc, out) = (Folder::new(), Folder::new());
        let put = |name: &str, first: u16| {
            for (series, at) in (1..=2).flat_map(|series| (0..4).map(move |at| (series, at))) {
                let first = first + 100 * at as u16;
                let bytes = slice(&format!("1.2.3.{series}"), at, name, first);
                disc.write(&format!("{series}-{at}.dcm"), &bytes);
            }
        };
        put("ANNA", 100);
        let (mut all, _) = scan_selected_everywhere(disc.path()).unwrap();
        let how = (Choices::default(), Packing::Plain, false);
        let mut save = |series: usize| {
            let file = format!("series-{series}.nii");
            save_into(out.path(), &file, &mut all[series - 1], how)
        };
        assert!(save(1).is_ok());
        put("BOBB", 5000);
        let why = save(2).unwrap_err();
        assert_eq!(why.code(), "changed");
        assert!(!is_there(&out.path().join("series-2.nii")));
        for lang in Language::ALL {
            assert!(why.message(lang, "series-2", "x").len() > 80);
        }
        // It could not be done, whatever the series is.
        let mut outcome = Outcome::default();
        outcome.refused.push(Refused {
            series_id: "series-2".to_string(),
            code: why.code(),
            message: String::new(),
            earlier_file: false,
        });
        assert_eq!(outcome.exit_code(), 1);
    }
}
