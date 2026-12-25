use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::error::Error;

use super::zip::{
    ZipEntryProblem, ZipSource, parse_zip, read_archive, read_entry_full, read_entry_prefix,
};

const MAX_MEDIA_FILES: usize = 100_000;
const MAX_WALK_DEPTH: usize = 32;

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

#[derive(Debug, Clone)]
pub(crate) enum MediaProblemKind {
    SymlinkSkipped,
    NonRegularSkipped,
    UnsafeZipPath,
    EncryptedZipEntry,
    UnsupportedZipMethod(String),
    UnsupportedZipEntry(String),
    TooLargeZipEntry,
    CorruptZipEntry,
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

impl MediaInput {
    pub(crate) fn read_prefix(&self, file: &MediaFile, want: usize) -> Result<Vec<u8>, ReadError> {
        match &file.source {
            FileSource::Disk(path) => {
                let mut handle = fs::File::open(path).map_err(|_| ReadError::Io)?;
                let mut out = vec![0u8; want];
                let mut read = 0usize;
                while read < out.len() {
                    match handle.read(&mut out[read..]) {
                        Ok(0) => break,
                        Ok(count) => read += count,
                        Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => return Err(ReadError::Io),
                    }
                }
                out.truncate(read);
                Ok(out)
            }
            FileSource::Zip(index) => {
                let zip = self.zip.as_ref().ok_or(ReadError::Parse)?;
                let entry = zip.entries.get(*index).ok_or(ReadError::Parse)?;
                read_entry_prefix(&zip.archive, entry, want).map_err(map_zip_error)
            }
        }
    }

    pub(crate) fn read_full(&self, file: &MediaFile, limit: usize) -> Result<Vec<u8>, ReadError> {
        match &file.source {
            FileSource::Disk(path) => {
                let metadata = fs::metadata(path).map_err(|_| ReadError::Io)?;
                if metadata.len() > limit as u64 {
                    return Err(ReadError::TooLarge);
                }
                let mut handle = fs::File::open(path).map_err(|_| ReadError::Io)?;
                let mut bytes = Vec::with_capacity(metadata.len() as usize);
                let mut extra = Vec::new();
                (&mut handle)
                    .take((limit as u64).saturating_add(1))
                    .read_to_end(&mut extra)
                    .map_err(|_| ReadError::Io)?;
                if extra.len() > limit {
                    return Err(ReadError::TooLarge);
                }
                bytes.extend_from_slice(&extra);
                Ok(bytes)
            }
            FileSource::Zip(index) => {
                let zip = self.zip.as_ref().ok_or(ReadError::Parse)?;
                let entry = zip.entries.get(*index).ok_or(ReadError::Parse)?;
                read_entry_full(&zip.archive, entry, limit).map_err(map_zip_error)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum ReadError {
    TooLarge,
    Io,
    Unsupported,
    Parse,
}

fn map_zip_error(err: Error) -> ReadError {
    match err {
        Error::Unsupported(message) => {
            if message.contains("exceeding the limit") || message.contains("too large") {
                ReadError::TooLarge
            } else {
                ReadError::Unsupported
            }
        }
        Error::Parse(_) => ReadError::Parse,
        Error::Io(_) => ReadError::Io,
        _ => ReadError::Parse,
    }
}

fn is_link_like(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

fn relative_key(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}/{name}")
    }
}

fn walk_folder(
    root: &Path,
    current: &Path,
    prefix: &str,
    depth: usize,
    files: &mut Vec<MediaFile>,
    problems: &mut Vec<MediaProblem>,
) -> Result<(), Error> {
    if depth > MAX_WALK_DEPTH {
        problems.push(MediaProblem {
            kind: MediaProblemKind::ReadProblem,
            path: Some(prefix.to_string()),
        });
        return Ok(());
    }
    let entries = fs::read_dir(current).map_err(|err| Error::Io(err).with_path(current))?;
    let mut items: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| Error::Io(err).with_path(current))?;
        items.push((
            entry.file_name().to_string_lossy().into_owned(),
            entry.path(),
        ));
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, path) in items {
        let key = relative_key(prefix, &name);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(_) => {
                problems.push(MediaProblem {
                    kind: MediaProblemKind::ReadProblem,
                    path: Some(key),
                });
                continue;
            }
        };
        if is_link_like(&metadata) {
            problems.push(MediaProblem {
                kind: MediaProblemKind::SymlinkSkipped,
                path: Some(key),
            });
            continue;
        }
        if metadata.is_dir() {
            walk_folder(root, &path, &key, depth + 1, files, problems)?;
        } else if metadata.is_file() {
            if files.len() >= MAX_MEDIA_FILES {
                return Err(Error::Unsupported(format!(
                    "input contains too many files (maximum {MAX_MEDIA_FILES})"
                )));
            }
            let _ = root;
            files.push(MediaFile {
                key,
                source: FileSource::Disk(path),
            });
        } else {
            problems.push(MediaProblem {
                kind: MediaProblemKind::NonRegularSkipped,
                path: Some(key),
            });
        }
    }
    Ok(())
}

fn open_folder(root: &Path) -> Result<MediaInput, Error> {
    let metadata = fs::symlink_metadata(root).map_err(|err| Error::Io(err).with_path(root))?;
    if is_link_like(&metadata) {
        return Err(Error::Usage(
            "input path is a symbolic link or reparse point; refusing to follow it".to_string(),
        ));
    }
    if !metadata.is_dir() {
        return Err(Error::Usage(
            "input path is not a directory or ZIP file".to_string(),
        ));
    }
    let mut files = Vec::new();
    let mut problems = Vec::new();
    walk_folder(root, root, "", 0, &mut files, &mut problems)?;
    files.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(MediaInput {
        kind: InputKind::Folder,
        files,
        problems,
        zip: None,
    })
}

fn open_zip(path: &Path) -> Result<MediaInput, Error> {
    let metadata = fs::symlink_metadata(path).map_err(|err| Error::Io(err).with_path(path))?;
    if is_link_like(&metadata) {
        return Err(Error::Usage(
            "input ZIP is a symbolic link or reparse point; refusing to follow it".to_string(),
        ));
    }
    if !metadata.is_file() {
        return Err(Error::Usage("input ZIP is not a regular file".to_string()));
    }
    let archive = read_archive(path)?;
    let zip = parse_zip(archive)?;
    let mut files = Vec::new();
    let mut problems = Vec::new();
    for (index, entry) in zip.entries.iter().enumerate() {
        match &entry.problem {
            None => {
                if files.len() >= MAX_MEDIA_FILES {
                    return Err(Error::Unsupported(format!(
                        "ZIP archive contains too many files (maximum {MAX_MEDIA_FILES})"
                    )));
                }
                files.push(MediaFile {
                    key: entry.name.clone(),
                    source: FileSource::Zip(index),
                });
            }
            Some(ZipEntryProblem::UnsafePath) => problems.push(MediaProblem {
                kind: MediaProblemKind::UnsafeZipPath,
                path: Some(entry.name.clone()),
            }),
            Some(ZipEntryProblem::Encrypted) => problems.push(MediaProblem {
                kind: MediaProblemKind::EncryptedZipEntry,
                path: Some(entry.name.clone()),
            }),
            Some(ZipEntryProblem::UnsupportedMethod(method)) => problems.push(MediaProblem {
                kind: MediaProblemKind::UnsupportedZipMethod(method.clone()),
                path: Some(entry.name.clone()),
            }),
            Some(ZipEntryProblem::TooLarge) => problems.push(MediaProblem {
                kind: MediaProblemKind::TooLargeZipEntry,
                path: Some(entry.name.clone()),
            }),
            Some(ZipEntryProblem::Corrupt) => problems.push(MediaProblem {
                kind: MediaProblemKind::CorruptZipEntry,
                path: Some(entry.name.clone()),
            }),
            Some(ZipEntryProblem::Unsupported(message)) => problems.push(MediaProblem {
                kind: MediaProblemKind::UnsupportedZipEntry(message.clone()),
                path: Some(entry.name.clone()),
            }),
        }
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
    let metadata = fs::symlink_metadata(path).map_err(|err| Error::Io(err).with_path(path))?;
    if is_link_like(&metadata) {
        return Err(Error::Usage(
            "input path is a symbolic link or reparse point; refusing to follow it".to_string(),
        ));
    }
    if metadata.is_dir() {
        return open_folder(path);
    }
    if metadata.is_file() {
        let is_zip = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
        if is_zip {
            return open_zip(path);
        }
        return Err(Error::Usage(format!(
            "input file '{}' is neither a folder nor a .zip archive",
            path.display()
        )));
    }
    Err(Error::Usage(
        "input path is not a folder or regular ZIP file".to_string(),
    ))
}
