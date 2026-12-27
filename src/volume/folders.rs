//! The files of a folder and of those inside it.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::Error;

/// Folders that operating systems and other programs keep on every drive.
/// They are not part of the copy, may not be readable, and may hold deleted
/// files of someone else.
pub(crate) fn is_system_folder(name: &str) -> bool {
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

/// A symbolic link, or what Windows has like it. They are not followed.
pub(crate) fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    let reparse_point = {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    };
    #[cfg(not(windows))]
    let reparse_point = false;
    metadata.file_type().is_symlink() || reparse_point
}

/// Name of a file from the folder that is looked at, the same on any system.
fn relative_name(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Links are not followed. Names are from the folder that is looked at.
#[derive(Debug, Default)]
pub(super) struct Tree {
    pub(super) files: Vec<(PathBuf, String)>,
    /// What is not a file to read, and why.
    pub(super) skipped: Vec<(String, String)>,
    /// Those of them that may hold images nobody has seen.
    pub(super) unreadable: Vec<String>,
}

impl Tree {
    pub(super) fn of(root: &Path) -> Result<Self, Error> {
        let entries = fs::read_dir(root).map_err(|err| Error::Io(err).with_path(root))?;
        let mut tree = Self::default();
        tree.take(root, root, entries)?;
        Ok(tree)
    }

    fn take(&mut self, root: &Path, folder: &Path, entries: fs::ReadDir) -> Result<(), Error> {
        let mut items: Vec<(String, PathBuf)> = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|err| Error::Io(err).with_path(folder))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            items.push((name, entry.path()));
        }
        items.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, path) in items {
            let relative = relative_name(root, &path);
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(err) => {
                    let reason = format!("could not inspect directory entry: {err}");
                    self.unreadable.push(relative.clone());
                    self.skipped.push((relative, reason));
                    continue;
                }
            };
            let reason = if is_link(&metadata) {
                "symbolic link or reparse point was not traversed".to_string()
            } else if metadata.is_file() {
                self.files.push((path, relative));
                continue;
            } else if !metadata.is_dir() {
                "not a regular file; skipped".to_string()
            } else if is_system_folder(&name) {
                "folder of the operating system; skipped".to_string()
            } else {
                match fs::read_dir(&path) {
                    Ok(entries) => {
                        self.take(root, &path, entries)?;
                        continue;
                    }
                    Err(err) => {
                        self.unreadable.push(relative.clone());
                        format!("the folder could not be read: {err}")
                    }
                }
            };
            self.skipped.push((relative, reason));
        }
        Ok(())
    }
}
