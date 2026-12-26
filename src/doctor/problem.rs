//! Reasons an input cannot be checked at all, in words for its owner.

use std::io::ErrorKind;

use super::Language;
use crate::error::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputProblem {
    NotFound,
    NoPermission,
    Unreadable,
    /// `.rar`, `.7z`, `.iso` and similar containers.
    OtherArchive,
    Shortcut,
    Link,
    SingleImage,
    NotAStudy,
    /// Named `.zip` but the content is something else.
    NotReallyZip,
    ZipIncomplete,
    ZipDamaged,
    ZipTooBig,
    ZipMultiPart,
    TooManyFiles,
    CannotSaveReport,
}

impl InputProblem {
    pub fn message(self, lang: Language) -> &'static str {
        let texts = &lang.texts().inputs;
        match self {
            Self::NotFound => texts.not_found,
            Self::NoPermission => texts.no_permission,
            Self::Unreadable => texts.unreadable,
            Self::OtherArchive => texts.other_archive,
            Self::Shortcut => texts.shortcut,
            Self::Link => texts.link,
            Self::SingleImage => texts.single_image,
            Self::NotAStudy => texts.not_a_study,
            Self::NotReallyZip => texts.not_really_zip,
            Self::ZipIncomplete => texts.zip_incomplete,
            Self::ZipDamaged => texts.zip_damaged,
            Self::ZipTooBig => texts.zip_too_big,
            Self::ZipMultiPart => texts.zip_multi_part,
            Self::TooManyFiles => texts.too_many_files,
            Self::CannotSaveReport => texts.cannot_save_report,
        }
    }

    /// The same in every language, for programs.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::NoPermission => "no_permission",
            Self::Unreadable => "unreadable",
            Self::OtherArchive => "other_archive",
            Self::Shortcut => "shortcut",
            Self::Link => "link",
            Self::SingleImage => "single_image",
            Self::NotAStudy => "not_a_study",
            Self::NotReallyZip => "not_really_zip",
            Self::ZipIncomplete => "zip_incomplete",
            Self::ZipDamaged => "zip_damaged",
            Self::ZipTooBig => "zip_too_big",
            Self::ZipMultiPart => "zip_multi_part",
            Self::TooManyFiles => "too_many_files",
            Self::CannotSaveReport => "cannot_save_report",
        }
    }

    pub(crate) fn from_io(error: &std::io::Error) -> Self {
        match error.kind() {
            ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::InvalidInput => {
                Self::NotFound
            }
            ErrorKind::PermissionDenied => Self::NoPermission,
            _ => Self::Unreadable,
        }
    }

    /// The problem behind an error, if it is one of these. Their messages are
    /// fixed, so they never carry a name or a path.
    pub fn behind(error: &Error) -> Option<Self> {
        match error {
            Error::Input(problem) => Some(*problem),
            Error::Path { source, .. } => Self::behind(source),
            Error::Io(source) => Some(Self::from_io(source)),
            _ => None,
        }
    }
}

/// The sentence to show for any error a study check can end with.
pub fn explain_error(error: &Error, lang: Language) -> String {
    if let Some(problem) = InputProblem::behind(error) {
        return problem.message(lang).to_string();
    }
    match error {
        Error::Path { source, .. } => explain_error(source, lang),
        Error::Localized(message) => message.clone(),
        other => (lang.texts().inputs.unfinished)(&other.to_string()),
    }
}
