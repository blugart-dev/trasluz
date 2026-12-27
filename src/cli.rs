//! Command-line argument parsing and command execution.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::doctor::{DoctorOptions, Status, diagnose_path};
use crate::error::Error;
use crate::i18n::Language;
use crate::nifti::{Choices, Nifti, Tilt, Unfit, Values};
use crate::render::{
    RenderedImage, render_mip, render_slice, slice_required_native_slices, write_png,
};
use crate::volume::{
    SeriesSummary, SkippedEntry, Volume, load_selected_series_everywhere, scan_series_everywhere,
    tells_of_a_mixture,
};

mod batch;
mod doctor;
mod messages;
mod options;
mod tags;
mod tone;

use messages::{explain, help, said, take_language, with_help};
use options::{Options, option_value, parse_flag, positive_number, shows_free_text, split_option};

use tone::{harmless, harmless_json};

pub use doctor::{started_by_hand, wait_before_closing};

/// A series with the number that the check gives it. There, by default, the
/// UIDs are others: the number is what they have in common.
#[derive(Serialize)]
struct Numbered {
    #[serde(flatten)]
    summary: SeriesSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    series_id: Option<String>,
}

#[derive(Serialize)]
struct SeriesJson {
    series: Vec<Numbered>,
    skipped: Vec<SkippedEntry>,
}

fn write_stdout_line(line: &str) -> Result<(), Error> {
    let mut stdout = io::stdout().lock();
    stdout.write_all(line.as_bytes()).map_err(Error::Io)?;
    stdout.write_all(b"\n").map_err(Error::Io)?;
    stdout.flush().map_err(Error::Io)?;
    Ok(())
}

fn write_json(json: &str) -> Result<(), Error> {
    write_stdout_line(&harmless_json(json))
}

/// The warnings are the ones of the JSON, in English; only their label is not.
fn write_warnings(lang: Language, warnings: &[String]) -> Result<(), Error> {
    if warnings.is_empty() {
        return Ok(());
    }
    let mut stderr = io::stderr().lock();
    for warning in warnings {
        let line = lang.labelled(lang.texts().cli.warning, &harmless(warning));
        writeln!(stderr, "{line}").map_err(Error::Io)?;
    }
    stderr.flush().map_err(Error::Io)
}

fn save_image(lang: Language, image: &RenderedImage, path: &Path) -> Result<(), Error> {
    write_png(image, path).map_err(|error| match error {
        Error::Path { .. } => said((lang.texts().cli.cannot_write)(&path.display().to_string())),
        other => other,
    })
}

/// Of each series, by its UID. It depends on the patients and on what opens,
/// so it takes the whole check to know it. None for a UID that is there twice.
fn numbers_of_the_check(dir: &Path) -> BTreeMap<String, Option<String>> {
    let mut options = DoctorOptions::new(Language::En, true);
    options.show_thumbnails = false;
    let mut numbers = BTreeMap::new();
    // Without it, the list is still good.
    let Ok(report) = diagnose_path(dir, &options) else {
        return numbers;
    };
    for series in report.studies.into_iter().flat_map(|study| study.series) {
        numbers
            .entry(series.uid)
            .and_modify(|number| *number = None)
            .or_insert(Some(series.series_id));
    }
    numbers
}

fn command_series(dir: &Path) -> Result<u8, Error> {
    let scan = scan_series_everywhere(dir)?;
    let mut numbers = match scan.volumes.is_empty() {
        true => BTreeMap::new(),
        false => numbers_of_the_check(dir),
    };
    let numbered = |volume: &Volume| Numbered {
        summary: volume.summary(),
        series_id: numbers.remove(&volume.series_uid).flatten(),
    };
    let series: Vec<_> = scan.volumes.iter().map(numbered).collect();
    // As the check says it.
    let code = match series.is_empty() {
        true => doctor::exit_code(Status::NoStudies),
        false => 0,
    };
    let payload = SeriesJson {
        series,
        skipped: scan.skipped,
    };
    let json = serde_json::to_string(&payload)
        .map_err(|err| Error::Render(format!("JSON serialization failed: {err}")))?;
    write_json(&json).map(|()| code)
}

fn command_slice(dir: &Path, lang: Language, options: &mut Options) -> Result<(), Error> {
    let series_uid = options.text("series")?;
    let plane = options.plane()?;
    let index = options.index()?;
    let window = options.window()?;
    let out = options.required("out")?;
    options.finish()?;

    let mut selected = load_selected_series_everywhere(dir, &series_uid)?;
    let required = slice_required_native_slices(&selected.volume, plane, index)?;
    selected.load_native_slices(&required)?;
    let image = render_slice(&selected.volume, plane, index, window)?;
    write_warnings(lang, &selected.volume.warnings)?;
    save_image(lang, &image, Path::new(&out))
}

fn command_mip(dir: &Path, lang: Language, options: &mut Options) -> Result<(), Error> {
    let series_uid = options.text("series")?;
    let plane = options.plane()?;
    let window = options.window()?;
    let out = options.required("out")?;
    options.finish()?;

    let mut selected = load_selected_series_everywhere(dir, &series_uid)?;
    if selected.volume.color {
        return Err(said(lang.texts().cli.no_color_mip.to_string()));
    }
    let all_slices: Vec<usize> = (0..selected.volume.slices).collect();
    selected.load_native_slices(&all_slices)?;
    let image = render_mip(&selected.volume, plane, window)?;
    write_warnings(lang, &selected.volume.warnings)?;
    save_image(lang, &image, Path::new(&out))
}

fn command_probe(dir: &Path, lang: Language, options: &mut Options) -> Result<(), Error> {
    let series_uid = options.text("series")?;
    let [x, y, z] = options.voxel()?;
    options.finish()?;

    let mut selected = load_selected_series_everywhere(dir, &series_uid)?;
    let volume = &selected.volume;
    if x >= volume.cols || y >= volume.rows || z >= volume.slices {
        return Err(said((lang.texts().cli.outside)(
            &format!("{x},{y},{z}"),
            &format!("{}×{}×{}", volume.cols, volume.rows, volume.slices),
        )));
    }
    selected.load_native_slices(&[z])?;
    let result = selected.volume.probe(x, y, z)?;
    // Of the warnings, the ones that say whose the value may not be.
    let mut warnings = selected.volume.warnings.clone();
    warnings.retain(|warning| tells_of_a_mixture(warning));
    write_warnings(lang, &warnings)?;
    let json = if let Some(channels) = result.channels {
        let mut payload = serde_json::Map::new();
        let values = serde_json::json!(channels);
        payload.insert("value".to_string(), values.clone());
        payload.insert("channels".to_string(), values.clone());
        payload.insert("channel_values".to_string(), values.clone());
        payload.insert("rgb".to_string(), values.clone());
        payload.insert("values".to_string(), values);
        payload.insert("color".to_string(), serde_json::json!(true));
        if let Some(photometric) = &selected.volume.photometric_interpretation {
            payload.insert(
                "photometric_interpretation".to_string(),
                serde_json::json!(photometric),
            );
        }
        payload.insert(
            "geometry_available".to_string(),
            serde_json::json!(selected.volume.has_geometry),
        );
        if selected.volume.has_geometry {
            payload.insert(
                "patient_mm".to_string(),
                serde_json::json!(result.patient_mm),
            );
        }
        payload.insert(
            "voxel".to_string(),
            serde_json::json!({"x": x, "y": y, "z": z}),
        );
        payload.insert("voxel_xyz".to_string(), serde_json::json!([x, y, z]));
        serde_json::to_string(&payload)
            .map_err(|err| Error::Render(format!("JSON serialization failed: {err}")))?
    } else {
        serde_json::to_string(&result)
            .map_err(|err| Error::Render(format!("JSON serialization failed: {err}")))?
    };
    write_json(&json)
}

fn command_nifti(dir: &Path, lang: Language, options: &mut Options) -> Result<(), Error> {
    let series_uid = options.text("series")?;
    let out = PathBuf::from(options.required("out")?);
    let choices = Choices {
        tilt: options.one_of(
            "tilt",
            &[("resample", Tilt::Resample), ("matrix", Tilt::Matrix)],
        )?,
        values: options
            .one_of(
                "scale",
                &[("standard", Values::Standard), ("philips", Values::Philips)],
            )?
            .unwrap_or_default(),
    };
    options.finish()?;
    let texts = &lang.texts().cli;
    let is_nii = |name: &OsStr| {
        name.to_string_lossy()
            .to_ascii_lowercase()
            .ends_with(".nii")
    };
    if !out.file_name().is_some_and(is_nii) {
        return Err(said(texts.nifti_name.to_string()));
    }
    let unfit = |why: Unfit| {
        said(match why {
            Unfit::NoVolume => texts.nifti_no_volume.to_string(),
            Unfit::Uneven => texts.nifti_uneven.to_string(),
            Unfit::TooLarge => texts.nifti_too_large.to_string(),
            Unfit::Tilted(degrees) => (texts.nifti_tilted)(&lang.decimal(degrees, 1)),
            Unfit::NoPhilipsScale => texts.nifti_no_philips_scale.to_string(),
        })
    };
    let mut selected = load_selected_series_everywhere(dir, &series_uid)?;
    Nifti::check(&selected.volume, choices).map_err(unfit)?;
    let all_slices: Vec<usize> = (0..selected.volume.slices).collect();
    selected.load_native_slices(&all_slices)?;
    let nifti = Nifti::new(&selected.volume, choices).map_err(unfit)?;
    write_warnings(lang, &nifti.warnings())?;
    nifti.save(&out).map_err(|error| match error {
        Error::Path { .. } => said((texts.cannot_write)(&out.display().to_string())),
        other => other,
    })?;
    let json = serde_json::to_string(&nifti.summary())
        .map_err(|err| Error::Render(format!("JSON serialization failed: {err}")))?;
    write_json(&json)
}

/// The largest side of an image that the server accepts.
const MAX_MCP_IMAGE_SIZE: usize = 16_384;

fn command_mcp(args: &[OsString], lang: Language) -> Result<(), Error> {
    let root = PathBuf::from(folder_argument(args, lang)?);
    let from_environment = |name: &str, default: usize| match std::env::var(name) {
        Ok(text) => positive_number(lang, name, &text),
        Err(_) => Ok(default),
    };
    let mut max_size = crate::mcp::DEFAULT_MAX_IMAGE_SIZE;
    let mut max_volume_mb = from_environment(
        "TRASLUZ_MCP_MAX_VOLUME_MB",
        crate::mcp::DEFAULT_MAX_VOLUME_MB,
    )?;
    let mut max_cache_mb =
        from_environment("TRASLUZ_MCP_MAX_CACHE_MB", crate::mcp::DEFAULT_MAX_CACHE_MB)?;
    let mut show_free_text = false;
    let mut args = args[2..].iter();
    while let Some(arg) = args.next() {
        let (name, inline) = split_option(lang, &arg.to_string_lossy())?;
        if shows_free_text(&name) {
            show_free_text = parse_flag(lang, &name, inline.as_deref())?;
            continue;
        }
        let option = format!("--{name}");
        let limit = match name.as_str() {
            "max-size" | "max-image-size" => &mut max_size,
            "max-volume-mb" => &mut max_volume_mb,
            "max-cache-mb" => &mut max_cache_mb,
            _ => {
                let mistake = (lang.texts().cli.no_such_option)(&option);
                return Err(with_help(lang, mistake));
            }
        };
        let value = option_value(lang, &name, inline, &mut args)?;
        *limit = positive_number(lang, &option, &value.to_string_lossy())?;
        if name.ends_with("size") && max_size > MAX_MCP_IMAGE_SIZE {
            return Err(said((lang.texts().cli.at_most)(
                &option,
                &MAX_MCP_IMAGE_SIZE.to_string(),
            )));
        }
    }
    crate::mcp::serve_stdio_with_limits_and_privacy(
        &root,
        max_size,
        max_volume_mb,
        max_cache_mb,
        show_free_text,
    )
}

/// The folder after the name of the command.
fn folder_argument(args: &[OsString], lang: Language) -> Result<&OsString, Error> {
    let folder = args
        .get(1)
        .filter(|folder| !folder.to_string_lossy().starts_with("--"))
        .ok_or_else(|| needs_a_folder(args, lang))?;
    if Path::new(folder).is_file() {
        let command = args[0].to_string_lossy();
        return Err(said((lang.texts().cli.only_folders)(&command)));
    }
    Ok(folder)
}

fn needs_a_folder(args: &[OsString], lang: Language) -> Error {
    let command = args.first().map(|arg| arg.to_string_lossy());
    let mistake = (lang.texts().cli.needs_a_folder)(&command.unwrap_or_default());
    with_help(lang, mistake)
}

/// A first argument that is one of these is never taken for a path.
fn is_command(text: &str) -> bool {
    matches!(
        text,
        "series" | "slice" | "mip" | "probe" | "nifti" | "tags" | "doctor" | "mcp" | "help"
    )
}

fn run_command(args: &[OsString], lang: Language) -> Result<u8, Error> {
    let Some(command) = args.first().filter(|_| !doctor::is_by_hand(args)) else {
        return doctor::by_hand(args, lang).map(|()| 0);
    };
    let command = command.to_string_lossy();
    let with_folder = |run: fn(&Path, Language, &mut Options) -> Result<(), Error>| {
        let folder = folder_argument(args, lang)?;
        let mut options = Options::parse(lang, &args[2..])?;
        run(Path::new(folder), lang, &mut options).map(|()| 0)
    };
    match command.as_ref() {
        "series" if args.len() == 2 => command_series(Path::new(folder_argument(args, lang)?)),
        "series" => Err(needs_a_folder(args, lang)),
        "slice" => with_folder(command_slice),
        "mip" => with_folder(command_mip),
        "probe" => with_folder(command_probe),
        "nifti" => with_folder(command_nifti),
        "tags" => tags::command(&args[1..], lang).map(|()| 0),
        "doctor" => doctor::command(&args[1..], lang),
        "help" | "--help" | "-h" => write_stdout_line(&help(lang)).map(|()| 0),
        "--version" | "-V" => {
            write_stdout_line(concat!("trasluz ", env!("CARGO_PKG_VERSION"))).map(|()| 0)
        }
        "mcp" => command_mcp(args, lang).map(|()| 0),
        other => {
            let mistake = (lang.texts().cli.no_such_command)(other);
            Err(with_help(lang, mistake))
        }
    }
}

/// Run the `trasluz` CLI with arguments excluding the program name. Errors are
/// sentences for the user, in their language.
pub fn run(args: &[OsString]) -> Result<(), Error> {
    run_for_code(args).map(|_| ())
}

/// The same, with the exit code of the program: what `doctor` found, or that
/// `series` found nothing. Zero for the rest, if they could be done.
pub fn run_for_code(args: &[OsString]) -> Result<u8, Error> {
    let (lang, args, problem) = take_language(args);
    match problem {
        Some(problem) => Err(problem),
        None => run_command(&args, lang).map_err(|error| said(explain(&error, lang))),
    }
}
