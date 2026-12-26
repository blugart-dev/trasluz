//! Files that are DICOM, or claim to be, but could not be read as images.

use std::collections::BTreeSet;

use crate::dicom::{DicomSummary, TransferSyntax};
use crate::doctor::media::ReadError;
use crate::doctor::text::sentence;
use crate::doctor::{FileIssue, Issue, Language, Privacy, Severity};
use crate::error::Error;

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
    let number = index + 1;
    FileIssue {
        label: match lang {
            Language::Es => format!("archivo {number}"),
            Language::En => format!("file {number}"),
        },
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
                lang.pick("desconocida", "unknown").to_string()
            }
        })
    }

    pub(super) fn file_issue(&self, lang: Language, privacy: &Privacy, key: &str) -> FileIssue {
        let message = match self.kind {
            FailKind::Truncated => lang.pick("Está cortado.", "It is truncated."),
            FailKind::Corrupt => lang.pick("Está dañado.", "It is corrupt."),
            FailKind::Unreadable => lang.pick("No se puede leer.", "It cannot be read."),
            FailKind::UnsupportedCompression => lang.pick(
                "Trasluz no sabe leer su compresión.",
                "Trasluz cannot read its compression.",
            ),
            FailKind::Unsupported => lang.pick(
                "Trasluz no sabe leer este tipo de imagen.",
                "Trasluz cannot read this kind of image.",
            ),
            FailKind::TooLarge => lang.pick(
                "Es demasiado grande para Trasluz.",
                "It is too large for Trasluz.",
            ),
            FailKind::NonImage => {
                lang.pick("No contiene una imagen.", "It does not hold an image.")
            }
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
    let count = |kind| failed.iter().filter(|record| record.kind == kind).count();
    let mut issues = Vec::new();
    let mut push = |code: &'static str, severity, n: usize, es, en| {
        if n > 0 {
            issues.push(Issue::counted(code, severity, n, sentence(lang, n, es, en)));
        }
    };
    push(
        "truncated_files",
        Severity::Defect,
        count(FailKind::Truncated),
        (
            "1 imagen está cortada: su archivo está incompleto.",
            "{} imágenes están cortadas: sus archivos están incompletos.",
        ),
        (
            "1 image is truncated: its file is incomplete.",
            "{} images are truncated: their files are incomplete.",
        ),
    );
    push(
        "corrupt_files",
        Severity::Defect,
        count(FailKind::Corrupt),
        (
            "1 imagen está dañada y no se puede abrir.",
            "{} imágenes están dañadas y no se pueden abrir.",
        ),
        (
            "1 image is corrupt and cannot be opened.",
            "{} images are corrupt and cannot be opened.",
        ),
    );
    push(
        "unreadable_files",
        Severity::Defect,
        count(FailKind::Unreadable),
        (
            "1 archivo no se puede leer del disco.",
            "{} archivos no se pueden leer del disco.",
        ),
        (
            "1 file cannot be read from the disc.",
            "{} files cannot be read from the disc.",
        ),
    );
    push(
        "too_large",
        Severity::Notice,
        count(FailKind::TooLarge),
        (
            "1 archivo es demasiado grande para que Trasluz lo compruebe; puede que esté bien.",
            "{} archivos son demasiado grandes para que Trasluz los compruebe; puede que estén bien.",
        ),
        (
            "1 file is too large for Trasluz to check; it may be fine.",
            "{} files are too large for Trasluz to check; they may be fine.",
        ),
    );
    push(
        "unsupported_image",
        Severity::Notice,
        count(FailKind::Unsupported),
        (
            "1 imagen usa un formato que Trasluz no sabe leer; puede que esté bien.",
            "{} imágenes usan un formato que Trasluz no sabe leer; puede que estén bien.",
        ),
        (
            "1 image uses a format Trasluz cannot read; it may be fine.",
            "{} images use a format Trasluz cannot read; they may be fine.",
        ),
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
        let message = sentence(
            lang,
            n,
            (
                "1 imagen usa una compresión que Trasluz no sabe leer ({name}); puede que esté bien.",
                "{} imágenes usan una compresión que Trasluz no sabe leer ({name}); puede que estén bien.",
            ),
            (
                "1 image uses a compression Trasluz cannot read ({name}); it may be fine.",
                "{} images use a compression Trasluz cannot read ({name}); they may be fine.",
            ),
        )
        .replace("{name}", &name);
        issues.push(Issue::counted(
            "unsupported_compression",
            Severity::Notice,
            n,
            message,
        ));
    }
    issues
}
