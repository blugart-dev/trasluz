//! `trasluz doctor` with several copies: a line of JSON for each one, and a
//! table with where each one is and what was found.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, IsTerminal, Write};
use std::path::Path;

use serde::Serialize;

use crate::doctor::{
    Checked, DoctorReport, InputProblem, Language, Severity, check_path, explain_error,
};
use crate::error::Error;

use super::doctor::{
    NO_VOLUME, Options, cannot_save, clean_path, code_of, doctor_options, private_file, tell,
    tell_result,
};
use super::messages::{exit_codes, said};
use super::tone::{harmless, harmless_json};

/// From the worst to the best, as the help says it. First what is known to be of
/// no use: neither a path with a mistake nor a folder without studies may hide it.
const FROM_THE_WORST: [u8; 7] = [3, 1, 2, 5, 4, NO_VOLUME, 0];

/// How many copies there are with each exit code.
#[derive(Default)]
struct Tally([usize; FROM_THE_WORST.len()]);

impl Tally {
    fn add(&mut self, code: u8) {
        self.0[usize::from(code)] += 1;
    }

    fn found(&self) -> impl Iterator<Item = (u8, usize)> {
        FROM_THE_WORST
            .into_iter()
            .map(|code| (code, self.0[usize::from(code)]))
            .filter(|(_, count)| *count > 0)
    }

    fn worst(&self) -> u8 {
        self.found().next().map_or(0, |(code, _)| code)
    }

    /// The exit code is one, and says nothing of the rest: this does.
    fn told(&self, lang: Language) -> String {
        let total = lang.integer(self.0.iter().sum());
        let title = (lang.texts().console.results_of)(&total);
        let mut out = lang.labelled(&title, "").trim_end().to_string();
        for (code, count) in self.found() {
            let meanings: Vec<&str> = exit_codes(lang)
                .into_iter()
                .filter_map(|(one, meaning)| (one == code).then_some(meaning))
                .collect();
            let line = lang.labelled(&meanings.join(" / "), &lang.integer(count));
            out.push_str(&format!("\n  {code}  {line}"));
        }
        out
    }
}

/// The place of the copy is not here, as it may say who somebody is: only its
/// number, which the table has too.
#[derive(Serialize)]
struct Line<'a> {
    copy: usize,
    #[serde(flatten)]
    report: Option<&'a DoctorReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Failure>,
}

#[derive(Serialize)]
struct Failure {
    code: &'static str,
    message: String,
}

const COLUMNS: [&str; 12] = [
    "copy",
    "path",
    "verdict",
    "exit_code",
    "studies",
    "series",
    "usable_series",
    "images",
    "open_images",
    "defects",
    "notices",
    "error",
];

/// A field as RFC 4180 has it.
fn field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// The path as it was given, if a spreadsheet would not take a part of it for a
/// formula. One that begins as one leads to the same place with `./`. Many
/// spreadsheets split a table by its semicolons or tabs, whatever its quotes:
/// after each of those there is a mark, and `copy` says which path it was.
fn place(path: &Path) -> String {
    let text = path.to_string_lossy();
    let mut out = String::new();
    if text.starts_with(['=', '+', '-', '@']) {
        out.push_str("./");
    }
    for ch in text.chars() {
        out.push(ch);
        // Whatever comes next: quotes and spaces do not stop a formula.
        if matches!(ch, ';' | '\t' | '\n' | '\r') {
            out.push('\'');
        }
    }
    out
}

/// How many findings are as serious as that, wherever they are said.
fn findings(report: &DoctorReport, severity: Severity) -> usize {
    let series = report.studies.iter().flat_map(|study| &study.series);
    report
        .issues
        .iter()
        .chain(report.studies.iter().flat_map(|study| &study.issues))
        .chain(series.flat_map(|series| &series.issues))
        .filter(|issue| issue.severity == severity)
        .count()
}

fn row(copy: usize, path: &Path, code: u8, line: &Line<'_>) -> String {
    let mut fields = vec![copy.to_string(), place(path)];
    match line.report {
        Some(report) => {
            let summary = &report.summary;
            // As the JSON has it.
            let verdict = serde_json::to_value(report.verdict_code).unwrap_or_default();
            fields.push(verdict.as_str().unwrap_or_default().to_string());
            fields.push(code.to_string());
            let counts = [
                summary.study_count,
                summary.series_count,
                summary.usable_series_count,
                summary.image_file_count,
                summary.open_image_count,
                findings(report, Severity::Defect),
                findings(report, Severity::Notice),
            ];
            fields.extend(counts.map(|count| count.to_string()));
        }
        None => {
            fields.extend([String::new(), code.to_string()]);
            fields.resize(COLUMNS.len() - 1, String::new());
        }
    }
    let error = line.error.as_ref().map_or("", |failure| failure.code);
    fields.push(error.to_string());
    let fields: Vec<String> = fields.iter().map(|text| field(text)).collect();
    fields.join(",")
}

/// A file that is there from the beginning: that it cannot be written is not
/// found out after an hour of work, and what was done is not lost.
struct Lines(File);

impl Lines {
    fn create(path: &Path) -> io::Result<Self> {
        let file = private_file().create(true).truncate(true).open(path)?;
        Ok(Self(file))
    }

    fn add(&mut self, line: &str, end: &str) -> io::Result<()> {
        self.0.write_all(format!("{line}{end}").as_bytes())
    }
}

/// Checks all of them, also those after one that could not be. Gives the exit
/// code of the worst.
pub(super) fn check_all(inputs: &[OsString], options: &Options) -> Result<u8, Error> {
    let lang = options.lang;
    let texts = lang.texts();
    if options.out.is_some() {
        return Err(said((texts.cli.one_copy_only)("--out")));
    }
    let whole = inputs.join(std::ffi::OsStr::new(" "));
    if inputs.len() > 1 && clean_path(&whole).exists() {
        return Err(said((texts.cli.not_understood)(&whole.to_string_lossy())));
    }
    let create = |path: &Option<_>| -> Result<Option<Lines>, Error> {
        let created = path.as_deref().map(Lines::create).transpose();
        created.map_err(|_| cannot_save(lang))
    };
    let mut json_file = create(&options.json_out)?;
    let mut table = create(&options.csv)?;
    if let Some(table) = &mut table {
        let header = table.add(&COLUMNS.join(","), "\r\n");
        header.map_err(|_| cannot_save(lang))?;
    }
    let to_stdout = json_file.is_none() && (options.json_only || !io::stdout().is_terminal());

    let mut doctor = doctor_options(options);
    doctor.show_thumbnails = false;
    let mut tally = Tally::default();
    for (at, input) in inputs.iter().enumerate() {
        let (copy, path) = (at + 1, clean_path(input));
        let number = (texts.console.copy_of)(&copy.to_string(), &inputs.len().to_string());
        tell(&format!(
            "\n{}",
            lang.labelled(&number, &harmless(&path.to_string_lossy()))
        ));
        let checked = check_path(&path, &doctor);
        let (code, line) = match &checked {
            Ok(Checked { report, .. }) => {
                tell_result(lang, report, None);
                let line = Line {
                    copy,
                    report: Some(report),
                    error: None,
                };
                (code_of(report), line)
            }
            Err(error) => {
                let message = explain_error(error, lang);
                tell(&harmless(&message));
                let failure = Failure {
                    code: InputProblem::behind(error).map_or("failed", InputProblem::code),
                    message,
                };
                let line = Line {
                    copy,
                    report: None,
                    error: Some(failure),
                };
                (1, line)
            }
        };
        tally.add(code);
        let json = serde_json::to_string(&line)
            .map_err(|error| Error::Render(format!("JSON serialization failed: {error}")))?;
        if let Some(file) = &mut json_file {
            let written = file.add(&harmless_json(&json), "\n");
            written.map_err(|_| cannot_save(lang))?;
        } else if to_stdout {
            super::write_json(&json)?;
        }
        if let Some(table) = &mut table {
            let written = table.add(&row(copy, &path, code, &line), "\r\n");
            written.map_err(|_| cannot_save(lang))?;
        }
    }
    tell(&format!("\n{}", tally.told(lang)));
    Ok(tally.worst())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_worst_is_not_the_largest_number() {
        for (codes, worst) in [
            (&[][..], 0),
            (&[0, 0], 0),
            (&[0, 6], 6),
            (&[6, 4, 0], 4),
            (&[4, 5], 5),
            (&[5, 2, 4], 2),
            (&[2, 1], 1),
            (&[1, 3, 5, 2, 6], 3),
        ] {
            let mut tally = Tally::default();
            codes.iter().for_each(|code| tally.add(*code));
            assert_eq!(tally.worst(), worst, "{codes:?}");
        }
    }

    #[test]
    fn fields_are_quoted_when_they_must() {
        assert_eq!(field("C:\\a b"), "C:\\a b");
        assert_eq!(field("a,\"b\"\n"), "\"a,\"\"b\"\"\n\"");
        assert_eq!(place(Path::new("-x")), "./-x");
        assert_eq!(place(Path::new("x-=")), "x-=");
        assert_eq!(place(Path::new("a;=b;c\t@d,-e")), "a;'=b;'c\t'@d,-e");
        assert_eq!(field(&place(Path::new("x;\"=1;y"))), "\"x;'\"\"=1;'y\"");
    }
}
