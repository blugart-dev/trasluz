//! A file that is whole or is not there: it is written with another name next to its
//! place, and gets its own at the end. If the program is stopped meanwhile, what was
//! there before is still there.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, BufWriter, ErrorKind};
use std::path::{Path, PathBuf};

/// The file while it is written. If it does not get to its place, it goes away.
struct Unfinished(PathBuf);

impl Unfinished {
    /// Its name says nothing of what it has. If it `replaces` another one, nobody else
    /// can open it until it is known who could open that.
    fn next_to(path: &Path, replaces: bool) -> io::Result<(Self, File)> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if replaces {
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        }
        #[cfg(not(unix))]
        let _ = replaces;
        let process = std::process::id();
        for number in 0_u32.. {
            let own = path.with_file_name(format!("trasluz-{process}-{number}.part"));
            match options.open(&own) {
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                made => return made.map(|file| (Self(own), file)),
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        // It is not there any more if it got to its place.
        let _ = fs::remove_file(&self.0);
    }
}

/// Nothing if there is no file.
fn if_there(found: io::Result<Metadata>) -> io::Result<Option<Metadata>> {
    match found {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        there => there.map(Some),
    }
}

/// Lets in those that `old` let in, and nobody else. In Windows a new file has the
/// permissions of its folder.
#[cfg(unix)]
fn open_to_the_same(file: &File, old: &Metadata) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};
    let mut mode = old.permissions().mode() & 0o777;
    let is_same_group = file.metadata()?.gid() == old.gid();
    if !is_same_group && fchown(file, None, Some(old.gid())).is_err() {
        // They would be those of another group.
        mode &= !0o070;
    }
    file.set_permissions(fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn open_to_the_same(_: &File, _: &Metadata) -> io::Result<()> {
    Ok(())
}

/// Saves what `write` writes. One that is there is only replaced if this
/// `replaces` it, and then it is another file with the same name: if it was a link, what
/// it led to stays as it was.
pub(super) fn save_whole(
    path: &Path,
    replaces: bool,
    write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> io::Result<()> {
    let there = if_there(fs::symlink_metadata(path))?;
    if there.is_some_and(|there| !replaces || there.is_dir()) {
        return Err(ErrorKind::AlreadyExists.into());
    }
    // A link may lead to nothing.
    let old = if_there(fs::metadata(path))?;
    if old.as_ref().is_some_and(|old| old.permissions().readonly()) {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let (unfinished, file) = Unfinished::next_to(path, old.is_some())?;
    if let Some(old) = old {
        open_to_the_same(&file, &old)?;
    }
    let mut file = BufWriter::new(file);
    write(&mut file)?;
    // In the disc before it takes the place of another one.
    file.into_inner()?.sync_all()?;
    if !replaces {
        // The name is taken first, as another file may have come meanwhile.
        File::create_new(path)?;
    }
    fs::rename(&unfinished.0, path).inspect_err(|_| {
        if !replaces {
            let _ = fs::remove_file(path);
        }
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;
    use crate::testing::Folder;

    fn names(folder: &Folder) -> Vec<String> {
        let entries = fs::read_dir(folder.path()).unwrap().map(Result::unwrap);
        let mut names: Vec<_> = entries
            .map(|entry| entry.file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// The disc is full, or the program is stopped, when there is something written.
    #[test]
    fn what_was_there_is_there_until_the_new_one_is_whole() {
        let folder = Folder::new();
        let path = folder.path().join("one.nii");
        folder.write("one.nii", b"the one of before");
        let half = save_whole(&path, true, |file| {
            file.write_all(&[7; 100_000])?;
            file.flush()?;
            assert_eq!(fs::read(&path).unwrap(), b"the one of before");
            Err(ErrorKind::StorageFull.into())
        });
        assert_eq!(half.unwrap_err().kind(), ErrorKind::StorageFull);
        assert_eq!(fs::read(&path).unwrap(), b"the one of before");
        assert_eq!(names(&folder), ["one.nii"]);
        // A new one that is not finished is not there, nor what was written of it.
        let new = folder.path().join("new.nii");
        for replaces in [false, true] {
            let half = save_whole(&new, replaces, |file| {
                file.write_all(b"half")?;
                assert!(!new.exists());
                Err(ErrorKind::StorageFull.into())
            });
            assert!(half.is_err());
            assert_eq!(names(&folder), ["one.nii"]);
        }
        save_whole(&path, true, |file| file.write_all(b"another")).unwrap();
        save_whole(&new, false, |file| file.write_all(b"a new one")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"another");
        assert_eq!(fs::read(&new).unwrap(), b"a new one");
        assert_eq!(names(&folder), ["new.nii", "one.nii"]);
    }

    #[test]
    fn one_that_comes_meanwhile_is_not_replaced() {
        let folder = Folder::new();
        let path = folder.path().join("one.nii");
        let write = |file: &mut BufWriter<File>| {
            fs::write(&path, "of somebody else")?;
            file.write_all(b"mine")
        };
        let late = save_whole(&path, false, write).unwrap_err();
        assert_eq!(late.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&path).unwrap(), b"of somebody else");
        assert_eq!(names(&folder), ["one.nii"]);
        let not_even_written = save_whole(&path, false, |_| panic!("it is there"));
        assert!(not_even_written.is_err());
    }

    /// Two names of one file: the other one may be an image of the study.
    #[test]
    fn what_a_link_leads_to_is_not_written() {
        let folder = Folder::new();
        folder.write("image.dcm", b"an image");
        let path = folder.path().join("one.nii");
        fs::hard_link(folder.path().join("image.dcm"), &path).unwrap();
        save_whole(&path, true, |file| file.write_all(b"a volume")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"a volume");
        let image = fs::read(folder.path().join("image.dcm")).unwrap();
        assert_eq!(image, b"an image");
    }

    /// As when it was written over.
    #[test]
    fn one_that_is_kept_from_writing_stays() {
        let folder = Folder::new();
        folder.write("one.nii", b"kept");
        let path = folder.path().join("one.nii");
        let before = fs::metadata(&path).unwrap().permissions();
        let mut kept = before.clone();
        kept.set_readonly(true);
        fs::set_permissions(&path, kept).unwrap();
        let said = save_whole(&path, true, |file| file.write_all(b"another"));
        assert_eq!(said.unwrap_err().kind(), ErrorKind::PermissionDenied);
        assert_eq!(fs::read(&path).unwrap(), b"kept");
        fs::set_permissions(&path, before).unwrap();
        assert_eq!(names(&folder), ["one.nii"]);
    }

    /// Who could not read it before still cannot.
    #[cfg(unix)]
    #[test]
    fn its_permissions_are_those_of_before() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new();
        folder.write("one.nii", b"before");
        let path = folder.path().join("one.nii");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        save_whole(&path, true, |file| file.write_all(b"another")).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
