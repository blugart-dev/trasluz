use std::fmt;
use std::path::PathBuf;

use crate::doctor::{InputProblem, Language};

/// Public error type for parsing, assembly, rendering, and CLI operations.
#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// An error with the file path it occurred on attached.
    Path {
        path: PathBuf,
        source: Box<Error>,
    },
    Parse(String),
    Unsupported(String),
    /// A well-formed DICOM object that is not a supported image object (for
    /// example a presentation state, structured report, or Raw Data Storage).
    NotImage(String),
    Geometry(String),
    Render(String),
    Usage(String),
    /// An input the study check cannot start with.
    Input(InputProblem),
    /// A finished sentence in the user's language, shown as it is.
    Localized(String),
}

/// Ends the message of an error about a limit of this program.
const LIMIT_NOTE: &str = " (a limit of Trasluz: the file may be fine)";

impl Error {
    /// The file asks for more than this program accepts, which says nothing
    /// against the file. For limits that only a damaged file can reach, use
    /// `Error::Parse`.
    pub(crate) fn over_limit(message: impl fmt::Display) -> Self {
        Error::Parse(format!("{message}{LIMIT_NOTE}"))
    }

    /// Whether this comes from `over_limit`, even if a decoder added context.
    pub(crate) fn is_over_limit(&self) -> bool {
        match self {
            Error::Path { source, .. } => source.is_over_limit(),
            Error::Parse(message) => message.contains(LIMIT_NOTE),
            _ => false,
        }
    }

    pub fn with_path(self, path: impl Into<PathBuf>) -> Self {
        Error::Path {
            path: path.into(),
            source: Box::new(self),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(err) => write!(f, "I/O error: {err}"),
            Error::Path { path, source } => write!(f, "{}: {source}", path.display()),
            Error::Parse(message) => write!(f, "DICOM parse error: {message}"),
            Error::Unsupported(message) => write!(f, "unsupported: {message}"),
            Error::NotImage(message) => write!(f, "not an image object: {message}"),
            Error::Geometry(message) => write!(f, "geometry error: {message}"),
            Error::Render(message) => write!(f, "render error: {message}"),
            Error::Usage(message) => write!(f, "usage error: {message}"),
            Error::Input(problem) => f.write_str(problem.message(Language::En)),
            Error::Localized(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(err) => Some(err),
            Error::Path { source, .. } => Some(source.as_ref()),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(value: std::io::Error) -> Self {
        Error::Io(value)
    }
}
