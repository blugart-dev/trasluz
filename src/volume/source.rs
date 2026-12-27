//! The files of the slices, which are read twice: first what they say, and later their
//! pixels. In between somebody may have put another disc in the drive.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::dicom::digest_of;
use crate::error::Error;

use super::MAX_DICOM_FILE_BYTES;

/// A file as it was when it was read for the first time.
#[derive(Debug, Clone)]
pub(super) struct SourceFile {
    pub(super) path: PathBuf,
    digest: u128,
}

impl SourceFile {
    pub(super) fn new(path: &Path, bytes: &[u8]) -> Self {
        Self {
            path: path.to_path_buf(),
            digest: digest_of(bytes),
        }
    }

    /// What it has, only if it is still the same: another one with its name may be of
    /// another person.
    pub(super) fn read_again(&self) -> Result<Vec<u8>, Error> {
        match read_dicom_file_bounded(&self.path) {
            BoundedFileRead::Bytes(bytes) if digest_of(&bytes) == self.digest => Ok(bytes),
            BoundedFileRead::Io(error) => Err(Error::Io(std::io::Error::other(error))),
            // The first time it was DICOM and it was not too large.
            _ => Err(Error::Changed),
        }
        .map_err(|error| error.with_path(&self.path))
    }
}

pub(super) enum BoundedFileRead {
    Bytes(Vec<u8>),
    NotDicom,
    TooLarge(u64),
    Io(String),
}

pub(super) fn read_dicom_file_bounded(path: &Path) -> BoundedFileRead {
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(err) => return BoundedFileRead::Io(err.to_string()),
    };
    let mut prefix = [0u8; 132];
    let mut read = 0usize;
    while read < prefix.len() {
        match file.read(&mut prefix[read..]) {
            Ok(0) => break,
            Ok(count) => read += count,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return BoundedFileRead::Io(err.to_string()),
        }
    }
    if read < 132 || prefix.get(128..132) != Some(b"DICM") {
        return BoundedFileRead::NotDicom;
    }
    let metadata = match file.metadata() {
        Ok(metadata) => metadata,
        Err(err) => return BoundedFileRead::Io(err.to_string()),
    };
    if metadata.len() > MAX_DICOM_FILE_BYTES {
        return BoundedFileRead::TooLarge(metadata.len());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    bytes.extend_from_slice(&prefix[..read]);
    let remaining_limit = MAX_DICOM_FILE_BYTES.saturating_sub(read as u64);
    let mut handle = (&mut file).take(remaining_limit.saturating_add(1));
    if let Err(err) = handle.read_to_end(&mut bytes) {
        return BoundedFileRead::Io(err.to_string());
    }
    if bytes.len() as u64 > MAX_DICOM_FILE_BYTES {
        return BoundedFileRead::TooLarge(bytes.len() as u64);
    }
    BoundedFileRead::Bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dicom::{DicomImage, TransferSyntax, parse_dicom_metadata};
    use crate::limits::PixelLimits;
    use crate::testing::{Folder, slice};
    use crate::volume::directory::compare_copies;
    use crate::volume::{
        load_selected_series_metadata, safe_skip_reason, scan_selected_everywhere,
    };

    const SERIES: &str = "1.2.3.4";

    fn put(folder: &Folder, name: &str, first: u16) {
        for at in 0..4 {
            let bytes = slice(SERIES, at, name, first + 100 * at as u16);
            folder.write(&format!("{at}.dcm"), &bytes);
        }
    }

    fn is_changed(error: &Error) -> bool {
        match error {
            Error::Path { source, .. } => is_changed(source),
            other => matches!(other, Error::Changed),
        }
    }

    /// The same names, sizes, series and places: only the person and the pixels differ.
    #[test]
    fn the_pixels_are_never_those_of_other_files() {
        let folder = Folder::new();
        put(&folder, "ANNA", 100);
        let by_uid = || load_selected_series_metadata(folder.path(), SERIES).unwrap();
        let of_all = || {
            let (mut all, _) = scan_selected_everywhere(folder.path()).unwrap();
            all.remove(0)
        };
        for (mut one, mut again) in [(by_uid(), by_uid()), (of_all(), of_all())] {
            put(&folder, "BOBB", 5000);
            assert!(is_changed(&one.load_all_slices().unwrap_err()));
            assert!(is_changed(&one.load_native_slices(&[2]).unwrap_err()));
            assert!(is_changed(&one.check_unchanged().unwrap_err()));
            assert!(one.volume.data.iter().all(|slice| slice.raw.is_empty()));
            // Not even with only one of them.
            put(&folder, "ANNA", 100);
            folder.write("3.dcm", &slice(SERIES, 3, "ANNA", 401));
            assert!(is_changed(&one.load_all_slices().unwrap_err()));
            folder.write("3.dcm", b"nothing");
            assert!(is_changed(&one.load_native_slices(&[3]).unwrap_err()));
            // Written again as it was, it is the same one.
            put(&folder, "ANNA", 100);
            again.check_unchanged().unwrap();
            again.load_all_slices().unwrap();
            assert_eq!(again.volume.value_at(1, 0, 3).unwrap(), 407.0);
        }
        // Where names are not to be told, what happened is.
        let mut one = by_uid();
        put(&folder, "BOBB", 5000);
        let told = safe_skip_reason(&one.load_all_slices().unwrap_err().to_string());
        assert!(told.contains("has changed"), "{told}");
    }

    #[test]
    fn copies_are_not_told_by_the_pixels_of_other_files() {
        let folder = Folder::new();
        put(&folder, "ANNA", 100);
        let read = |at: usize| -> (SourceFile, DicomImage) {
            let path = folder.path().join(format!("{at}.dcm"));
            let bytes = fs::read(&path).unwrap();
            let mut image = parse_dicom_metadata(&bytes).unwrap();
            // The same one, as if they were stored in two ways.
            (image.instance_number, image.image_position) = (Some(1), [0.0; 3]);
            if at == 1 {
                image.transfer_syntax = TransferSyntax::ImplicitVrLittleEndian;
            }
            (SourceFile::new(&path, &bytes), image)
        };
        let (files, images): (Vec<_>, Vec<_>) = [read(0), read(1)].into_iter().unzip();
        let digests = |images: &[DicomImage]| {
            let digests = images.iter().map(|image| image.pixel_digests.clone());
            digests.collect::<Vec<_>>()
        };
        let compared = || {
            let mut images = images.clone();
            compare_copies(&files, &mut images, &PixelLimits::new());
            digests(&images)
        };
        let before = digests(&images);
        assert_ne!(compared(), before);
        put(&folder, "BOBB", 5000);
        assert_eq!(compared(), before);
    }
}
