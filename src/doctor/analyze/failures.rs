//! Files that are DICOM, or claim to be, but could not be read as images.

use std::collections::BTreeSet;

use crate::dicom::{DicomSummary, TransferSyntax};
use crate::doctor::media::ReadError;
use crate::doctor::{FileIssue, Issue, Language, Privacy, Severity};
use crate::error::Error;
use crate::i18n::Plural;

use super::compression::compression_name_for_uid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum FailKind {
    Truncated,
    Corrupt,
    Unreadable,
    UnsupportedCompression,
    Unsupported,
    TooLarge,
    NonImage,
}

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
        Error::Unsupported(message) => message.contains("without per-frame image positions"),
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

    pub(super) fn from_error(file_index: usize, error: &Error, summary: DicomSummary) -> Self {
        let syntax = summary.transfer_syntax_uid.as_deref();
        let kind = match error {
            Error::NotImage(_) => FailKind::NonImage,
            Error::Unsupported(_)
                if syntax.is_some_and(|uid| TransferSyntax::from_uid(uid).is_err()) =>
            {
                FailKind::UnsupportedCompression
            }
            Error::Unsupported(_) => FailKind::Unsupported,
            _ if error.is_over_limit() => FailKind::TooLarge,
            Error::Parse(message) if is_truncated_message(message) => FailKind::Truncated,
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
            FailKind::Corrupt => texts.image_corrupt,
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
    let names: BTreeSet<String> = failed
        .iter()
        .filter(|record| record.kind == FailKind::UnsupportedCompression)
        .filter_map(|record| record.compression(lang, privacy))
        .collect();
    for name in names {
        let n = failed
            .iter()
            .filter(|record| record.kind == FailKind::UnsupportedCompression)
            .filter(|record| record.compression(lang, privacy).as_ref() == Some(&name))
            .count();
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
