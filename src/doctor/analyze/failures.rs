//! Files that are DICOM, or claim to be, but could not be read as images.

use std::collections::BTreeMap;

use crate::dicom::{DicomSummary, NOTHING_INSIDE, TransferSyntax, WITHOUT_PLACE};
use crate::doctor::media::ReadError;
use crate::doctor::{FileIssue, Issue, Language, Severity};
use crate::error::Error;
use crate::i18n::Plural;
use crate::privacy::Privacy;

use super::compression::compression_name_for_uid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum FailKind {
    Truncated,
    Corrupt,
    /// Whole, and says that it is an image, but there is none in it.
    Empty,
    Unreadable,
    UnsupportedCompression,
    Unsupported,
    TooLarge,
    NonImage,
    /// Not an image either, and damaged.
    DamagedObject,
}

/// What an interrupted copy leaves at the end of a file: an element of a data
/// set is not made of so many zeros.
const LOST_END: [u8; 16] = [0; 16];

#[derive(Debug, Clone)]
pub(super) struct FailedRecord {
    pub(super) file_index: usize,
    pub(super) summary: DicomSummary,
    pub(super) kind: FailKind,
}

pub(super) fn is_no_geometry_error(error: &Error) -> bool {
    match error {
        Error::Parse(message) => [
            "PixelSpacing",
            "ImagePositionPatient",
            "ImageOrientationPatient",
        ]
        .iter()
        .any(|tag| message.contains(tag)),
        Error::Unsupported(message) => {
            message.contains(WITHOUT_PLACE) || message.contains("without per-frame image positions")
        }
        _ => false,
    }
}

fn is_truncated_message(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    [
        "truncated",
        "unexpected end",
        "end of file",
        "outside the input",
        "incomplete",
        "unterminated",
        "missing sequence delimitation",
        "missing item delimitation",
        "exceeds end",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

pub(super) fn file_issue(
    lang: Language,
    privacy: &Privacy,
    index: usize,
    key: &str,
    message: &str,
) -> FileIssue {
    FileIssue {
        label: (lang.texts().words.file)(&(index + 1).to_string()),
        file: privacy.file(key),
        message: message.to_string(),
        compression: None,
    }
}

/// Whether this can only be a compression of the DICOM standard, newer than
/// this program. Others could hold any number.
fn is_standard_syntax(uid: &str) -> bool {
    uid.strip_prefix("1.2.840.10008.1.2.").is_some_and(|rest| {
        rest.len() <= 7
            && rest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'.')
    })
}

impl FailedRecord {
    pub(super) fn of_kind(file_index: usize, kind: FailKind) -> Self {
        Self {
            file_index,
            summary: DicomSummary::default(),
            kind,
        }
    }

    pub(super) fn unread(file_index: usize, error: ReadError) -> Self {
        let kind = match error {
            ReadError::TooLarge => FailKind::TooLarge,
            ReadError::Unsupported => FailKind::Unsupported,
            ReadError::Io => FailKind::Unreadable,
            ReadError::Damaged => FailKind::Corrupt,
        };
        Self::of_kind(file_index, kind)
    }

    /// Of the file with these `bytes`.
    pub(super) fn from_error(
        file_index: usize,
        error: &Error,
        summary: DicomSummary,
        bytes: &[u8],
    ) -> Self {
        let syntax = summary.transfer_syntax_uid.as_deref();
        let kind = match error {
            Error::NotImage(_) => FailKind::NonImage,
            // The index of the disc has a check of its own.
            _ if summary.is_index() => FailKind::NonImage,
            _ if summary.is_other_object() => match error {
                Error::Parse(_) if !error.is_over_limit() => FailKind::DamagedObject,
                _ => FailKind::NonImage,
            },
            Error::Unsupported(_)
                if syntax.is_some_and(|uid| TransferSyntax::from_uid(uid).is_err()) =>
            {
                FailKind::UnsupportedCompression
            }
            Error::Unsupported(_) => FailKind::Unsupported,
            _ if error.is_over_limit() => FailKind::TooLarge,
            Error::Parse(message) if is_truncated_message(message) => FailKind::Truncated,
            Error::Parse(message)
                if message.contains(NOTHING_INSIDE) && !bytes.ends_with(&LOST_END) =>
            {
                FailKind::Empty
            }
            _ => FailKind::Corrupt,
        };
        Self {
            file_index,
            summary,
            kind,
        }
    }

    pub(super) fn compression(&self, lang: Language, privacy: &Privacy) -> Option<String> {
        let uid = self.summary.transfer_syntax_uid.as_deref()?;
        if let Some(name) = compression_name_for_uid(uid, lang) {
            return Some(name.to_string());
        }
        (self.kind == FailKind::UnsupportedCompression).then(|| {
            if privacy.show_free_text || is_standard_syntax(uid) {
                uid.to_string()
            } else {
                lang.texts().words.unknown.to_string()
            }
        })
    }

    pub(super) fn file_issue(&self, lang: Language, privacy: &Privacy, key: &str) -> FileIssue {
        let texts = &lang.texts().files;
        let message = match self.kind {
            FailKind::Truncated => texts.image_truncated,
            FailKind::Corrupt | FailKind::DamagedObject => texts.image_corrupt,
            FailKind::Empty => texts.no_image_inside,
            FailKind::Unreadable => texts.image_unreadable,
            FailKind::UnsupportedCompression => texts.image_compression,
            FailKind::Unsupported => texts.image_unsupported,
            FailKind::TooLarge => texts.image_too_large,
            FailKind::NonImage => texts.not_an_image,
        };
        FileIssue {
            compression: self.compression(lang, privacy),
            ..file_issue(lang, privacy, self.file_index, key, message)
        }
    }
}

/// One issue per kind of failure, whatever the number of files.
pub(super) fn failure_issues(
    failed: &[FailedRecord],
    lang: Language,
    privacy: &Privacy,
) -> Vec<Issue> {
    let texts = &lang.texts().findings;
    let mut issues = Vec::new();
    let mut push = |code: &'static str, severity, kind, text: &Plural| {
        let n = failed.iter().filter(|record| record.kind == kind).count();
        if n > 0 {
            issues.push(Issue::counted(code, severity, n, lang.count(text, n)));
        }
    };
    push(
        "truncated_files",
        Severity::Defect,
        FailKind::Truncated,
        &texts.truncated,
    );
    push(
        "corrupt_files",
        Severity::Defect,
        FailKind::Corrupt,
        &texts.corrupt,
    );
    push(
        "no_image_inside",
        Severity::Defect,
        FailKind::Empty,
        &texts.no_image_inside,
    );
    push(
        "unreadable_files",
        Severity::Defect,
        FailKind::Unreadable,
        &texts.unreadable,
    );
    push(
        "too_large",
        Severity::Notice,
        FailKind::TooLarge,
        &texts.too_large,
    );
    push(
        "unsupported_image",
        Severity::Notice,
        FailKind::Unsupported,
        &texts.unsupported,
    );
    let mut names: BTreeMap<String, usize> = BTreeMap::new();
    for name in failed
        .iter()
        .filter(|record| record.kind == FailKind::UnsupportedCompression)
        .filter_map(|record| record.compression(lang, privacy))
    {
        *names.entry(name).or_default() += 1;
    }
    for (name, n) in names {
        let message = lang.count_with(&texts.compression, n, &name);
        issues.push(Issue::counted(
            "unsupported_compression",
            Severity::Notice,
            n,
            message,
        ));
    }
    issues
}

/// The same, of files that do not say their series: they say so.
pub(super) fn issues_without_series(
    failed: &[FailedRecord],
    lang: Language,
    privacy: &Privacy,
) -> Vec<Issue> {
    let mut issues = failure_issues(failed, lang, privacy);
    for issue in &mut issues {
        let count = issue.count.unwrap_or(1);
        let unknown = lang.count(&lang.texts().findings.unknown_series, count);
        issue.message = format!("{} {unknown}", issue.message);
    }
    issues
}
