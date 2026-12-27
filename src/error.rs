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
    /// A slice after the last one of a plane.
    NoSuchSlice {
        plane: &'static str,
        index: usize,
        last: usize,
    },
    Usage(String),
    /// A series that cannot be used as asked.
    Series(SeriesProblem),
    /// A file that is read again is not the one that was read before.
    Changed,
    /// An input the study check cannot start with.
    Input(InputProblem),
    /// A finished sentence in the user's language, shown as it is.
    Localized(String),
}

/// Why a series cannot be used. The fields that may name a file or a folder
/// are missing where paths are not to be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeriesProblem {
    NotFound {
        series: String,
        directory: Option<PathBuf>,
    },
    Skipped {
        series: String,
        reason: String,
    },
    Split {
        series: String,
        count: usize,
        parts: Option<Vec<String>>,
    },
    /// Its images are of more than one person.
    SeveralPeople {
        series: String,
    },
    /// The file and the reason.
    Unreadable {
        series: String,
        file: Option<(String, String)>,
    },
}

impl fmt::Display for SeriesProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound { series, directory } => {
                write!(f, "series '{series}' was not found")?;
                match directory {
                    Some(directory) => write!(f, " in directory {}", directory.display()),
                    None => Ok(()),
                }
            }
            Self::Skipped { series, reason } => {
                write!(f, "series '{series}' was skipped: {reason}")
            }
            Self::Split {
                series,
                count,
                parts,
            } => {
                write!(f, "series '{series}' was split into {count} volumes; ")?;
                match parts {
                    Some(parts) => write!(f, "select one of: {}", parts.join(", ")),
                    None => f.write_str("select a derived volume from list_series"),
                }
            }
            Self::SeveralPeople { series } => write!(
                f,
                "series '{series}' has images of more than one person, which are not put together as a volume; use a folder with the files of only one of them"
            ),
            Self::Unreadable { series, file } => {
                write!(f, "cannot select series '{series}': ")?;
                match file {
                    Some((name, reason)) => {
                        write!(f, "file '{name}' could not be read ({reason})")?;
                    }
                    None => f.write_str("a file could not be read")?,
                }
                f.write_str("; refusing to assemble a possibly partial series")
            }
        }
    }
}

/// Of a file, in the messages of `Error::Changed`.
pub(crate) const CHANGED: &str = "is not the one that was read before";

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
            Error::NoSuchSlice { plane, index, last } => write!(
                f,
                "render error: {plane} index {index} is out of range 0..{last}"
            ),
            Error::Usage(message) => write!(f, "usage error: {message}"),
            Error::Series(problem) => write!(f, "usage error: {problem}"),
            Error::Changed => write!(f, "the file {CHANGED}: the folder or the disc has changed"),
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
