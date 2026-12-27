//! What the program says about itself: in which language, how it is used and
//! what went wrong.

use std::ffi::OsString;

use crate::doctor::{InputProblem, Status};
use crate::error::{Error, SeriesProblem};
use crate::i18n::{Catalog, Language};

use super::doctor::{NO_VOLUME, exit_code};
use super::tone::harmless;

/// A finished sentence, as an error.
pub(super) fn said(sentence: String) -> Error {
    Error::Localized(sentence)
}

/// Takes `--lang` out of the arguments, wherever it is. Returns the language
/// for the messages, the other arguments and what is wrong with the option:
/// even a mistake in it has to be told in some language.
pub(super) fn take_language(args: &[OsString]) -> (Language, Vec<OsString>, Option<Error>) {
    let mut rest = Vec::with_capacity(args.len());
    let mut asked: Vec<Option<OsString>> = Vec::new();
    let mut args = args.iter().peekable();
    while let Some(arg) = args.next() {
        let text = arg.to_str().unwrap_or("");
        let (name, inline) = match text.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (text, None),
        };
        if !matches!(name, "--lang" | "--language") {
            rest.push(arg.clone());
            continue;
        }
        asked.push(match inline {
            Some(value) => Some(value.into()),
            None => args
                .next_if(|next| !next.to_string_lossy().starts_with("--"))
                .cloned(),
        });
    }
    let parsed = |value: &OsString| Language::parse(value.to_str()?).ok();
    let lang = asked
        .iter()
        .flatten()
        .find_map(parsed)
        .unwrap_or_else(Language::of_system);
    let texts = &lang.texts().cli;
    let problem = match asked.as_slice() {
        [] => None,
        [Some(value)] if parsed(value).is_some() => None,
        [Some(_)] => Some((texts.languages)(&Language::codes())),
        [None] => Some((texts.needs_a_value)("--lang")),
        _ => Some((texts.repeated)("--lang")),
    };
    (lang, rest, problem.map(said))
}

/// "Trasluz: check your medical images. Not a medical device."
pub(super) fn heading(texts: &Catalog) -> String {
    format!("{}. {}.", texts.tagline, texts.limits.not_a_device)
}

/// Every exit code of a check, and what it says.
pub(super) fn exit_codes(lang: Language) -> Vec<(u8, &'static str)> {
    let texts = &lang.texts().help;
    let mut codes = vec![(1, texts.not_done), (NO_VOLUME, texts.no_volume)];
    codes.extend(Status::ALL.map(|status| (exit_code(status), status.label(lang))));
    // Those of one code stay in the order of the verdicts.
    codes.sort_by_key(|(code, _)| *code);
    codes
}

pub(super) fn help(lang: Language) -> String {
    let texts = &lang.texts().help;
    let copy = format!("<{}>", texts.copy);
    let folder = format!("<{}>", texts.folder);
    let one_file = format!("<{}>", texts.file);
    let file = lang.texts().console.report_file;
    let usage = lang.labelled(texts.usage, "");
    let mut out = format!("{}\n\n{}\n", heading(lang.texts()), usage.trim_end());
    for (command, description) in [
        (copy.clone(), texts.open),
        (
            format!(
                "doctor {copy} [--out {file}.html] [--json | --json-out {file}.json] [--no-thumbnails] [--show-free-text]"
            ),
            texts.doctor,
        ),
        (
            format!(
                "doctor {copy} {copy}… [--csv {file}.csv] [--json-out {file}.jsonl] [--show-free-text]"
            ),
            texts.batch,
        ),
        (format!("series {folder}"), texts.series),
        (
            format!(
                "slice {folder} --series UID --plane axial|coronal|sagittal --index N --window C,W --out f.png"
            ),
            texts.slice,
        ),
        (
            format!(
                "mip {folder} --series UID --plane axial|coronal|sagittal --window C,W --out f.png"
            ),
            texts.mip,
        ),
        (
            format!("probe {folder} --series UID --voxel x,y,z"),
            texts.probe,
        ),
        (
            format!(
                "pet-volume {folder} --series UID --voxel x,y,z | --point x,y,z --radius MM [--percent N | --suv N]"
            ),
            texts.pet_volume,
        ),
        (
            format!(
                "nifti {folder} --series UID --out f.nii[.gz] [--tilt resample|matrix] [--scale standard|philips] [--force]"
            ),
            texts.nifti,
        ),
        (
            format!(
                "nifti {folder} --all --out {folder} [--as nii.gz|nii] [--tilt resample|matrix] [--scale standard|philips] [--force]"
            ),
            texts.nifti_all,
        ),
        (format!("tags {one_file} [--show-free-text]"), texts.tags),
        (
            format!(
                "mcp {folder} [--max-size N] [--max-volume-mb N] [--max-cache-mb N] [--show-free-text]"
            ),
            texts.mcp,
        ),
    ] {
        out.push_str(&format!("  trasluz {command}\n      {description}\n"));
    }
    let codes = Language::ALL.map(Language::code).join("|");
    out.push_str(&format!("\n  --lang {codes}\n      {}", texts.lang));
    let heading = lang.labelled(texts.exit_codes, "");
    out.push_str(&format!("\n\n{}", heading.trim_end()));
    for (code, meaning) in exit_codes(lang) {
        out.push_str(&format!("\n  {code}  {meaning}"));
    }
    out
}

/// A mistake with the commands themselves, and how they are used.
pub(super) fn with_help(lang: Language, mistake: String) -> Error {
    said(format!("{mistake}\n\n{}", help(lang)))
}

/// Any error, told in the language of the user. What comes from the depths of
/// a decoder stays in English, as a technical detail with a label. It may quote
/// the copy: none of it reaches the console as an order.
pub(super) fn explain(error: &Error, lang: Language) -> String {
    match error {
        // Ours, with lines of their own.
        Error::Localized(sentence) => {
            let lines: Vec<String> = sentence.split('\n').map(harmless).collect();
            lines.join("\n")
        }
        other => harmless(&in_words(other, lang)),
    }
}

fn in_words(error: &Error, lang: Language) -> String {
    let texts = &lang.texts().cli;
    match error {
        Error::Localized(sentence) => sentence.clone(),
        Error::Path { path, source } if matches!(**source, Error::Io(_)) => {
            lang.labelled(&path.display().to_string(), &in_words(source, lang))
        }
        Error::Path { source, .. } if matches!(**source, Error::Changed) => in_words(source, lang),
        Error::Changed => texts.files_changed.to_string(),
        Error::NoSuchSlice { index, last, .. } => {
            (texts.no_such_slice)(&index.to_string(), &last.to_string())
        }
        Error::Series(problem) => match problem {
            SeriesProblem::NotFound { series, .. } => (texts.series_not_found)(series),
            SeriesProblem::Skipped { series, reason } => (texts.series_skipped)(series, reason),
            SeriesProblem::SeveralPeople { series } => (texts.series_of_several)(series),
            SeriesProblem::Split {
                series,
                parts: Some(parts),
                ..
            } => (texts.series_split)(series, &parts.join(", ")),
            SeriesProblem::Unreadable {
                series,
                file: Some((name, _)),
            } => (texts.series_unreadable)(series, name),
            SeriesProblem::Split { parts: None, .. }
            | SeriesProblem::Unreadable { file: None, .. } => {
                (texts.technical)(&problem.to_string())
            }
        },
        Error::Path { .. }
        | Error::Io(_)
        | Error::Input(_)
        | Error::Parse(_)
        | Error::Unsupported(_)
        | Error::NotImage(_)
        | Error::Geometry(_)
        | Error::Render(_)
        | Error::Usage(_) => match InputProblem::behind(error) {
            Some(problem) => problem.message(lang).to_string(),
            None => (texts.technical)(&error.to_string()),
        },
    }
}
