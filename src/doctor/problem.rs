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
        match self {
            Self::NotFound => lang.pick(
                "No encuentro esa carpeta o ese archivo. Si es un disco, compruebe que sigue puesto.",
                "I cannot find that folder or file. If it is a disc, check that it is still inserted.",
            ),
            Self::NoPermission => lang.pick(
                "Windows no me deja leer esa carpeta. Cópiela al escritorio y arrastre la copia.",
                "The system does not let me read that folder. Copy it to the desktop and drop the copy.",
            ),
            Self::Unreadable => lang.pick(
                "No he podido leerlo. Si es un disco, límpielo y pruebe otra vez, o pruebe en otro ordenador.",
                "I could not read it. If it is a disc, clean it and try again, or try another computer.",
            ),
            Self::OtherArchive => lang.pick(
                "No puedo leer este tipo de archivo comprimido (.rar, .7z, .iso…). Descomprímalo (un .iso se abre con doble clic) y arrastre la carpeta.",
                "I cannot read this kind of archive (.rar, .7z, .iso…). Extract it (an .iso opens with a double click) and drop the folder.",
            ),
            Self::Shortcut => lang.pick(
                "Eso es un acceso directo. Arrastre la carpeta de verdad.",
                "That is a shortcut. Drop the real folder.",
            ),
            Self::Link => lang.pick(
                "Eso es un enlace a otra carpeta. Arrastre la carpeta de verdad.",
                "That is a link to another folder. Drop the real folder.",
            ),
            Self::SingleImage => lang.pick(
                "Eso es un solo archivo de imagen. Arrastre la carpeta entera.",
                "That is a single image file. Drop the whole folder.",
            ),
            Self::NotAStudy => lang.pick(
                "Eso no es un estudio. Arrastre la carpeta, el disco o el ZIP que le dieron.",
                "That is not a study. Drop the folder, disc or ZIP you were given.",
            ),
            Self::NotReallyZip => lang.pick(
                "El archivo se llama .zip, pero no lo es. Vuelva a descargarlo.",
                "The file is named .zip, but it is not one. Download it again.",
            ),
            Self::ZipIncomplete => lang.pick(
                "El ZIP está incompleto. Vuelva a descargarlo.",
                "The ZIP is incomplete. Download it again.",
            ),
            Self::ZipDamaged => lang.pick(
                "El ZIP está dañado. Vuelva a descargarlo.",
                "The ZIP is damaged. Download it again.",
            ),
            Self::ZipTooBig => lang.pick(
                "El ZIP es demasiado grande para leerlo así. Descomprímalo y arrastre la carpeta.",
                "The ZIP is too big to read directly. Extract it and drop the folder.",
            ),
            Self::ZipMultiPart => lang.pick(
                "El ZIP está partido en varios trozos. Descomprímalo y arrastre la carpeta.",
                "The ZIP is split into several parts. Extract it and drop the folder.",
            ),
            Self::TooManyFiles => lang.pick(
                "Hay demasiados archivos. Arrastre solo la carpeta del estudio.",
                "There are too many files. Drop only the study folder.",
            ),
            Self::CannotSaveReport => lang.pick(
                "No he podido guardar el informe. Compruebe que hay espacio en el disco duro y permiso para escribir en esa carpeta.",
                "I could not save the report. Check that the hard disk has free space and that you may write to that folder.",
            ),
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
        other => format!(
            "{} ({other})",
            lang.pick(
                "No he podido terminar la comprobación.",
                "I could not finish the check."
            )
        ),
    }
}
