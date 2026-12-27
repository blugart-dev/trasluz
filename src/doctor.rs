//! Study health check: opens every image of a folder, disc or ZIP, says in
//! plain language what is usable and what is wrong, and only when something is
//! wrong writes the text to ask for another copy.

use std::io::{IsTerminal, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::error::Error;

mod album;
mod analyze;
mod html;
mod media;
mod problem;
mod report;
mod thumbnail;
mod zip;

pub use crate::i18n::Language;
pub(crate) use album::{Album, Clip, Datum, Gap, Grid, NoUptake, Overall, Unit};
pub(crate) use analyze::{Identities, Match, Person, field_label, references_of};
pub(crate) use html::{colour, esc, findings, icon, marked_findings, tone};
pub(crate) use media::{MediaInput, copy_root};
pub use problem::{InputProblem, explain_error};
pub(crate) use report::{About, Line, Reasons, number, ranges, reasons, title};
pub(crate) use thumbnail::{slices_to_try, window_of};

#[derive(Debug, Clone)]
pub struct DoctorOptions {
    pub lang: Language,
    pub show_free_text: bool,
    /// Study and series UIDs as they are, to use them in other tools. Some
    /// machines write the patient's number inside.
    pub show_uids: bool,
    /// Pictures of each series, in the JSON and in the page.
    pub show_thumbnails: bool,
    pub salt: u64,
    pub(crate) progress: bool,
}

impl DoctorOptions {
    pub fn new(lang: Language, show_free_text: bool) -> Self {
        Self {
            lang,
            show_free_text,
            show_uids: show_free_text,
            show_thumbnails: true,
            salt: fresh_salt(),
            progress: false,
        }
    }
}

/// Shows on stderr how far a check has got.
pub(crate) struct Progress {
    /// Time of the last update; `None` when nothing is to be shown.
    last: Option<Mutex<Duration>>,
    terminal: bool,
}

impl Progress {
    fn new(shown: bool) -> Self {
        Self {
            last: shown.then(|| Mutex::new(Duration::ZERO)),
            terminal: std::io::stderr().is_terminal(),
        }
    }

    pub(crate) fn note(&self, text: &str) {
        if self.last.is_some() {
            // Progress is a courtesy: a closed stderr must not stop the check.
            let _ = writeln!(std::io::stderr(), "{text}");
        }
    }

    pub(crate) fn report(&self, lang: Language, done: usize, total: usize, elapsed: Duration) {
        let Some(last) = &self.last else {
            return;
        };
        let interval = Duration::from_millis(if self.terminal { 200 } else { 2000 });
        let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
        if done != total && elapsed.saturating_sub(*last) < interval {
            return;
        }
        *last = elapsed;
        let texts = &lang.texts().console;
        let mut line = (texts.checking)(
            &lang.integer(done),
            &lang.integer(total),
            &lang.percent(done * 100 / total),
        );
        let left = elapsed.as_secs_f64() / done as f64 * (total - done) as f64;
        if left >= 5.0 && elapsed.as_secs() >= 3 {
            line.push_str(&(texts.time_left)(&lang.integer(left as usize)));
        }
        let mut stderr = std::io::stderr();
        let _ = if !self.terminal {
            writeln!(stderr, "{line}")
        } else if done == total {
            writeln!(stderr, "\r{line:<60}")
        } else {
            write!(stderr, "\r{line:<60}").and_then(|()| stderr.flush())
        };
    }
}

/// How much a finding matters to the owner of the copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Good to know; nothing is wrong.
    Info,
    /// Worth knowing before using the images, but the copy itself is not bad.
    Notice,
    /// The copy is bad: a reason to ask for another one.
    Defect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    Notice,
    Problem,
    /// Nothing opens because the copy is bad.
    Unusable,
    /// Nothing opens, but the reason may be this program and not the copy.
    Unchecked,
    NoStudies,
}

impl Status {
    pub(crate) const ALL: [Self; 6] = [
        Self::Ok,
        Self::Notice,
        Self::Problem,
        Self::Unusable,
        Self::Unchecked,
        Self::NoStudies,
    ];

    pub(crate) fn new<'a>(issues: impl IntoIterator<Item = &'a Issue>, usable: bool) -> Self {
        let worst = issues.into_iter().map(|issue| issue.severity).max();
        match (worst, usable) {
            (Some(Severity::Defect), false) => Self::Unusable,
            (_, false) => Self::Unchecked,
            (Some(Severity::Defect), true) => Self::Problem,
            (Some(Severity::Notice), true) => Self::Notice,
            _ => Self::Ok,
        }
    }

    pub(crate) fn label(self, lang: Language) -> &'static str {
        let texts = &lang.texts().status;
        match self {
            Self::Ok => texts.ok,
            Self::Notice => texts.notice,
            Self::Problem => texts.problem,
            Self::Unusable => texts.unusable,
            Self::Unchecked => texts.unchecked,
            Self::NoStudies => texts.no_studies,
        }
    }
}

static SALT_COUNTER: AtomicU64 = AtomicU64::new(1);

fn mix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn fresh_salt() -> u64 {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let pid = u64::from(std::process::id());
    let counter = SALT_COUNTER.fetch_add(1, Ordering::Relaxed);
    let local = 0u8;
    let address = (&local as *const u8) as usize as u64;
    mix64(time ^ pid.rotate_left(17) ^ counter.rotate_left(33) ^ address)
}

#[derive(Debug, Clone)]
pub(crate) struct Privacy {
    pub(crate) show_free_text: bool,
    pub(crate) show_uids: bool,
    salt: u64,
}

impl Privacy {
    pub(crate) fn new(options: &DoctorOptions) -> Self {
        Self {
            show_free_text: options.show_free_text,
            show_uids: options.show_uids,
            salt: options.salt,
        }
    }

    fn salted_hash(&self, domain: &[u8], text: &[u8]) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for byte in self.salt.to_le_bytes().iter().chain(domain).chain(text) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        mix64(hash)
    }

    pub(crate) fn uid(&self, raw: &str) -> String {
        if self.show_free_text || self.show_uids && crate::mcp::privacy_valid_uid(raw) {
            return raw.to_string();
        }
        format!("2.25.{}", self.salted_hash(b"doctor-uid:", raw.as_bytes()))
    }

    pub(crate) fn body_part(&self, raw: Option<&str>) -> Option<String> {
        let raw = raw?;
        if self.show_free_text {
            return Some(raw.to_string());
        }
        crate::mcp::privacy_body_part_allowed(raw).then(|| raw.trim().to_ascii_uppercase())
    }

    pub(crate) fn free_text(&self, raw: Option<&str>) -> Option<String> {
        if self.show_free_text {
            raw.filter(|value| !value.is_empty()).map(ToOwned::to_owned)
        } else {
            None
        }
    }

    pub(crate) fn file(&self, raw: &str) -> Option<String> {
        self.show_free_text.then(|| raw.to_string())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct InputReport {
    pub kind: String,
    /// `folder` or `zip`, in every language.
    pub kind_code: &'static str,
    pub file_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SummaryReport {
    pub status: String,
    pub headline: String,
    pub study_count: usize,
    pub series_count: usize,
    pub image_file_count: usize,
    pub usable_series_count: usize,
    pub unusable_series_count: usize,
    /// Of those whose slices should make a whole volume and do not.
    pub series_without_volume_count: usize,
    pub recommended_series: Vec<String>,
    pub non_dicom_count: usize,
    pub dicomdir_missing_count: usize,
    pub dicomdir_unreferenced_count: usize,
    pub open_image_count: usize,
    pub three_d_affected: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Issue {
    /// Stable name of the finding, for programs.
    pub code: &'static str,
    pub severity: Severity,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
}

impl Issue {
    pub(crate) fn new(code: &'static str, severity: Severity, message: String) -> Self {
        Self {
            code,
            severity,
            message,
            count: None,
        }
    }

    pub(crate) fn counted(
        code: &'static str,
        severity: Severity,
        count: usize,
        message: String,
    ) -> Self {
        Self {
            count: Some(count),
            ..Self::new(code, severity, message)
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FileIssue {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compression: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MediaPathEntry {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DicomDirReport {
    pub present: bool,
    pub count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub referenced_count: usize,
    pub present_referenced_count: usize,
    pub missing_count: usize,
    pub unreferenced_count: usize,
    pub missing: Vec<MediaPathEntry>,
    pub unreferenced: Vec<MediaPathEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZipReport {
    pub entry_count: usize,
    pub file_count: usize,
    pub unsafe_entries: Vec<MediaPathEntry>,
    pub problems: Vec<Issue>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MediaReport {
    pub kind: String,
    pub file_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dicomdir: Option<DicomDirReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zip: Option<ZipReport>,
    pub problems: Vec<Issue>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NonDicomEntry {
    pub category: String,
    pub label: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub suspicious: bool,
}

/// Whether the slices of a series are a volume, for programs. What is not
/// `complete` or `not_expected` is not taken by the other commands, or not as it
/// should be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeCode {
    Complete,
    /// Some slice is missing, does not open or has lost a part.
    Incomplete,
    /// It is put together here, and only here: its files break the standard, and
    /// where there are values to give nothing is guessed.
    Nonstandard,
    /// They are slices, and they do not make a volume.
    Failed,
    /// Images that are not one by their nature, as those of an ultrasound.
    NotExpected,
}

impl VolumeCode {
    pub(crate) fn is_missed(self) -> bool {
        !matches!(self, Self::Complete | Self::NotExpected)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SeriesReport {
    pub series_id: String,
    pub study_id: String,
    /// Number of one of the patients of the report, if there are several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patient: Option<usize>,
    pub uid: String,
    pub modality: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_part: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub what_it_is: String,
    pub plain_name: String,
    pub modality_label: String,
    pub status: String,
    pub status_code: Status,
    pub image_count: usize,
    pub readable_image_count: usize,
    pub file_count: usize,
    pub usable: bool,
    pub usable_reason: String,
    pub role: String,
    pub role_code: &'static str,
    pub volume_code: VolumeCode,
    pub use_for_3d: bool,
    pub preferred_for_3d: bool,
    pub three_d_affected: bool,
    pub three_d_impact: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_for_3d_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cols: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing_mm: Option<[f64; 3]>,
    pub geometry_available: bool,
    pub missing_slices: usize,
    pub duplicate_slices: usize,
    pub irregular_spacing: bool,
    pub truncated_or_corrupt_files: usize,
    pub unsupported_compression: Vec<String>,
    pub images_without_geometry: usize,
    pub issues: Vec<Issue>,
    pub file_issues: Vec<FileIssue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail_data_uri: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StudyReport {
    pub study_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub what_it_is: String,
    pub status: String,
    pub status_code: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modality: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_part: Option<String>,
    pub image_count: usize,
    pub series_count: usize,
    pub usable: bool,
    pub usable_reason: String,
    pub identity_inconsistent: bool,
    pub identity_inconsistent_fields: Vec<String>,
    pub recommended_series_ids: Vec<String>,
    pub issues: Vec<Issue>,
    pub file_issues: Vec<FileIssue>,
    pub series: Vec<SeriesReport>,
}

/// Someone whose images are in the copy, without saying who.
#[derive(Debug, Clone, Serialize)]
pub struct PatientReport {
    pub number: usize,
    /// `patient`, `not_stated` or, for series that mix them, `several`.
    pub kind_code: &'static str,
    pub label: String,
    /// Numbers of those before who may be the same person: nothing is against
    /// it, and nothing says it. None if there are too many to compare them.
    #[serde(skip)]
    pub(crate) may_be: Option<Vec<usize>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Disclaimers {
    pub medical: String,
    pub no_interpretation: String,
    pub completeness: String,
    /// What an image that opens may still be hiding.
    pub integrity: String,
    pub privacy: String,
    pub thumbnails: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub tool: String,
    pub schema_version: u32,
    /// Whether the UIDs are not those of the files, but only tell studies and
    /// series apart within this report.
    pub uids_replaced: bool,
    pub language: String,
    pub verdict: String,
    pub verdict_level: String,
    pub verdict_code: Status,
    pub input: InputReport,
    pub completeness: String,
    pub summary: SummaryReport,
    pub media: MediaReport,
    pub non_dicom: Vec<NonDicomEntry>,
    /// Empty unless there is more than one to tell apart.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub patients: Vec<PatientReport>,
    pub studies: Vec<StudyReport>,
    pub issues: Vec<Issue>,
    /// Files that do not say which study they are of, or that are not images,
    /// and are damaged.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub file_issues: Vec<FileIssue>,
    pub recommended_for_3d_series: Vec<String>,
    pub recommended_series: Vec<String>,
    pub what_to_do: Vec<String>,
    /// Message for whoever made the copy; empty unless something is wrong.
    pub request_text: String,
    pub how_to_view: Vec<String>,
    pub thumbnails_warning: String,
    pub disclaimers: Disclaimers,
}

impl DoctorReport {
    /// Whether the page of the report has images of somebody.
    pub(crate) fn has_pictures(&self) -> bool {
        let mut series = self.studies.iter().flat_map(|study| &study.series);
        series.any(|series| series.thumbnail_data_uri.is_some())
    }
}

/// A copy after its check.
#[derive(Debug)]
pub(crate) struct Checked {
    pub(crate) media: MediaInput,
    pub(crate) report: DoctorReport,
    /// Of `series-1`, `series-2`…
    pub(crate) albums: Vec<Album>,
}

pub(crate) fn check_path(path: &Path, options: &DoctorOptions) -> Result<Checked, Error> {
    let progress = Progress::new(options.progress);
    progress.note(options.lang.texts().console.looking);
    let media = media::open_media(path)?;
    let (report, albums) = analyze::analyze_media(&media, options, path, &progress);
    Ok(Checked {
        media,
        report,
        albums,
    })
}

pub fn diagnose_path(path: &Path, options: &DoctorOptions) -> Result<DoctorReport, Error> {
    check_path(path, options).map(|checked| checked.report)
}

pub fn render_html_report(report: &DoctorReport) -> String {
    html::render_html(report, false)
}

/// The report as a page of the viewer, with links to the images.
pub(crate) fn render_live_report(report: &DoctorReport) -> String {
    html::render_html(report, true)
}

pub fn to_json(report: &DoctorReport) -> Result<String, Error> {
    serde_json::to_string(report)
        .map_err(|err| Error::Render(format!("JSON serialization failed: {err}")))
}
