//! The files of a study copy, from a folder, a disc or a ZIP.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::dicom::{FileKind, with_file_header};
use crate::error::Error;

use super::problem::InputProblem;
use super::zip::{
    Bytes, MAX_DICOM_FILE_BYTES, ZipEntryProblem, ZipSource, open_zip_bytes, open_zip_file,
};

pub(crate) use super::zip::ReadError;

const MAX_MEDIA_FILES: usize = 100_000;
const MAX_WALK_DEPTH: usize = 32;
/// Largest ZIP inside a ZIP that is opened to see whether it holds images.
const MAX_NESTED_IN_MEMORY: usize = 64 * 1024 * 1024;
const NESTED_ENTRIES_TO_TRY: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InputKind {
    Folder,
    Zip,
}

#[derive(Debug, Clone)]
pub(crate) enum FileSource {
    Disk(PathBuf),
    Zip(usize),
}

#[derive(Debug, Clone)]
pub(crate) struct MediaFile {
    pub(crate) key: String,
    pub(crate) source: FileSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MediaProblemKind {
    LinkSkipped,
    ZipEntry(ZipEntryProblem),
    ZipCountMismatch,
    ReadProblem,
}

#[derive(Debug, Clone)]
pub(crate) struct MediaProblem {
    pub(crate) kind: MediaProblemKind,
    pub(crate) path: Option<String>,
}

#[derive(Debug)]
pub(crate) struct MediaInput {
    pub(crate) kind: InputKind,
    pub(crate) files: Vec<MediaFile>,
    pub(crate) problems: Vec<MediaProblem>,
    pub(crate) zip: Option<ZipSource>,
}

/// Folders that operating systems and other programs keep on every drive.
/// They are not part of the copy, may not be readable, and may hold deleted
/// files of someone else.
fn is_system_folder(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "system volume information",
        "$recycle.bin",
        "recycler",
        "recycled",
        ".fseventsd",
        ".spotlight-v100",
        ".trashes",
        ".temporaryitems",
        ".documentrevisions-v100",
        "lost+found",
        "@eadir",
        ".git",
        ".svn",
        ".hg",
    ];
    let name = name.to_ascii_lowercase();
    NAMES.contains(&name.as_str()) || name.starts_with(".trash-")
}

/// Whether a file of an archive is inside one of those folders.
fn in_system_folder(key: &str) -> bool {
    key.rsplit_once('/')
        .is_some_and(|(folders, _)| folders.split('/').any(is_system_folder))
}

/// Up to `want` first bytes of a file.
fn read_file_prefix(path: &Path, want: usize) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(want);
    fs::File::open(path)?
        .take(want as u64)
        .read_to_end(&mut out)?;
    Ok(out)
}

impl MediaInput {
    pub(crate) fn read_prefix(&self, file: &MediaFile, want: usize) -> Result<Vec<u8>, ReadError> {
        match &file.source {
            FileSource::Disk(path) => read_file_prefix(path, want).map_err(|_| ReadError::Io),
            FileSource::Zip(index) => {
                let zip = self.zip.as_ref().ok_or(ReadError::Io)?;
                zip.read_prefix(&zip.entries[*index], want)
            }
        }
    }

    pub(crate) fn read_full(&self, file: &MediaFile, limit: usize) -> Result<Vec<u8>, ReadError> {
        match &file.source {
            FileSource::Disk(path) => {
                let handle = fs::File::open(path).map_err(|_| ReadError::Io)?;
                let len = handle.metadata().map_err(|_| ReadError::Io)?.len();
                if len > limit as u64 {
                    return Err(ReadError::TooLarge);
                }
                let mut bytes = Vec::with_capacity(len as usize);
                handle
                    .take(limit as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| ReadError::Io)?;
                if bytes.len() > limit {
                    return Err(ReadError::TooLarge);
                }
                Ok(bytes)
            }
            FileSource::Zip(index) => {
                let zip = self.zip.as_ref().ok_or(ReadError::Io)?;
                zip.read_full(&zip.entries[*index], limit)
            }
        }
    }

    /// The file as DICOM Part 10, even if it is a bare data set. If it comes
    /// from a ZIP that makes it much smaller, without what is of no use.
    pub(crate) fn read_dicom(&self, file: &MediaFile) -> Result<Vec<u8>, ReadError> {
        self.read_useful(file, FileKind::Image)
            .map(with_file_header)
    }

    /// The same for the index of a disc.
    pub(crate) fn read_index(&self, file: &MediaFile) -> Result<Vec<u8>, ReadError> {
        self.read_useful(file, FileKind::Directory)
    }

    fn read_useful(&self, file: &MediaFile, kind: FileKind) -> Result<Vec<u8>, ReadError> {
        match (&file.source, &self.zip) {
            (FileSource::Zip(index), Some(zip)) => zip.read_dicom(&zip.entries[*index], kind),
            _ => self.read_full(file, MAX_DICOM_FILE_BYTES),
        }
    }

    /// Bytes that the file takes up in the copy.
    pub(crate) fn stored_size(&self, file: &MediaFile) -> usize {
        match (&file.source, &self.zip) {
            (FileSource::Zip(index), Some(zip)) => zip.entries[*index].compressed_size as usize,
            _ => self.size(file),
        }
    }

    /// Size of the file's content, for memory planning.
    pub(crate) fn size(&self, file: &MediaFile) -> usize {
        match &file.source {
            FileSource::Disk(path) => fs::metadata(path).map_or(0, |data| data.len() as usize),
            FileSource::Zip(index) => self.zip.as_ref().map_or(0, |zip| {
                let entry = &zip.entries[*index];
                // Compressed and expanded bytes coexist while inflating.
                (entry.uncompressed_size + entry.compressed_size) as usize
            }),
        }
    }

    /// Whether a ZIP found inside the copy holds DICOM images. `None` when it
    /// cannot be told.
    pub(crate) fn nested_zip_has_images(&self, file: &MediaFile) -> Option<bool> {
        let nested = match &file.source {
            FileSource::Disk(path) => open_zip_file(path).ok()?,
            FileSource::Zip(_) => {
                let bytes = self.read_full(file, MAX_NESTED_IN_MEMORY).ok()?;
                open_zip_bytes(Bytes::Memory(bytes)).ok()?
            }
        };
        let mut unreadable = false;
        for entry in nested.entries.iter().take(NESTED_ENTRIES_TO_TRY) {
            match nested.read_prefix(entry, 132) {
                Ok(prefix) if prefix.get(128..132) == Some(b"DICM") => return Some(true),
                Ok(_) => {}
                Err(_) => unreadable = true,
            }
        }
        let all_seen = nested.entries.len() <= NESTED_ENTRIES_TO_TRY;
        (all_seen && !unreadable).then_some(false)
    }
}

fn relative_key(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}/{name}")
    }
}

fn walk_folder(
    current: &Path,
    prefix: &str,
    depth: usize,
    files: &mut Vec<MediaFile>,
    problems: &mut Vec<MediaProblem>,
) -> Result<(), Error> {
    let mut problem = |kind: MediaProblemKind, path: String| {
        problems.push(MediaProblem {
            kind,
            path: Some(path),
        });
    };
    let entries = match fs::read_dir(current) {
        Ok(entries) if depth <= MAX_WALK_DEPTH => entries,
        Err(error) if depth == 0 => return Err(Error::Input(InputProblem::from_io(&error))),
        _ => {
            problem(MediaProblemKind::ReadProblem, prefix.to_string());
            return Ok(());
        }
    };
    let mut items: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => items.push((
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
            )),
            Err(_) => problem(MediaProblemKind::ReadProblem, prefix.to_string()),
        }
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    let mut folders = Vec::new();
    for (name, path) in items {
        if is_system_folder(&name) {
            continue;
        }
        let key = relative_key(prefix, &name);
        // `is_symlink` is also true for Windows junctions, but not for
        // OneDrive placeholders, which are ordinary files for the reader.
        match fs::symlink_metadata(&path) {
            Err(_) => problem(MediaProblemKind::ReadProblem, key),
            Ok(metadata) if metadata.is_symlink() => problem(MediaProblemKind::LinkSkipped, key),
            Ok(metadata) if metadata.is_dir() => folders.push((path, key)),
            Ok(metadata) if metadata.is_file() => {
                if files.len() >= MAX_MEDIA_FILES {
                    return Err(Error::Input(InputProblem::TooManyFiles));
                }
                files.push(MediaFile {
                    key,
                    source: FileSource::Disk(path),
                });
            }
            Ok(_) => {}
        }
    }
    for (path, key) in folders {
        walk_folder(&path, &key, depth + 1, files, problems)?;
    }
    Ok(())
}

/// The folder to check when what is given is the index of a disc.
pub(crate) fn copy_root(path: &Path) -> &Path {
    let is_index = path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("DICOMDIR"));
    match path.parent() {
        Some(folder) if is_index && path.is_file() => {
            if folder.as_os_str().is_empty() {
                Path::new(".")
            } else {
                folder
            }
        }
        _ => path,
    }
}

fn open_folder(root: &Path) -> Result<MediaInput, Error> {
    // In its `\\?\` form Windows opens every name as it is, also `NUL` and
    // those that end in a dot or a space.
    let verbatim = if cfg!(windows) {
        fs::canonicalize(root).ok()
    } else {
        None
    };
    let root = verbatim.as_deref().unwrap_or(root);
    let mut files = Vec::new();
    let mut problems = Vec::new();
    walk_folder(root, "", 0, &mut files, &mut problems)?;
    files.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(MediaInput {
        kind: InputKind::Folder,
        files,
        problems,
        zip: None,
    })
}

fn open_zip(path: &Path) -> Result<MediaInput, Error> {
    let zip = open_zip_file(path)?;
    let mut files = Vec::new();
    let mut problems = Vec::new();
    for (index, entry) in zip.entries.iter().enumerate() {
        if in_system_folder(&entry.name) {
            continue;
        }
        match &entry.problem {
            None => files.push(MediaFile {
                key: entry.name.clone(),
                source: FileSource::Zip(index),
            }),
            Some(problem) => problems.push(MediaProblem {
                kind: MediaProblemKind::ZipEntry(problem.clone()),
                path: Some(entry.name.clone()),
            }),
        }
    }
    if zip.count_mismatch {
        problems.push(MediaProblem {
            kind: MediaProblemKind::ZipCountMismatch,
            path: None,
        });
    }
    files.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(MediaInput {
        kind: InputKind::Zip,
        files,
        problems,
        zip: Some(zip),
    })
}

pub(crate) fn open_media(path: &Path) -> Result<MediaInput, Error> {
    let input_problem = |problem| Err(Error::Input(problem));
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) => return input_problem(InputProblem::from_io(&error)),
    };
    if metadata.is_symlink() {
        return input_problem(InputProblem::Link);
    }
    if metadata.is_dir() {
        return open_folder(path);
    }
    if !metadata.is_file() {
        return input_problem(InputProblem::NotAStudy);
    }
    let root = copy_root(path);
    if root != path {
        return open_folder(root);
    }
    let extension = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let head = match read_file_prefix(path, 132) {
        Ok(head) => head,
        Err(error) => return input_problem(InputProblem::from_io(&error)),
    };
    if extension == "zip" || head.starts_with(b"PK\x03\x04") {
        return open_zip(path);
    }
    if head.get(128..132) == Some(b"DICM") || matches!(extension.as_str(), "dcm" | "dicom") {
        return input_problem(InputProblem::SingleImage);
    }
    if extension == "lnk" {
        return input_problem(InputProblem::Shortcut);
    }
    let other_archive = [
        &b"Rar!"[..],
        b"7z\xBC\xAF",
        b"\x1F\x8B",
        b"BZh",
        b"\xFD7zXZ",
    ]
    .iter()
    .any(|magic| head.starts_with(magic))
        || matches!(
            extension.as_str(),
            "rar" | "7z" | "iso" | "img" | "nrg" | "tar" | "tgz" | "gz" | "bz2" | "xz"
        );
    input_problem(if other_archive {
        InputProblem::OtherArchive
    } else {
        InputProblem::NotAStudy
    })
}
