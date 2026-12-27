use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::dicom::{
    DicomImage, extract_series_uid, parse_dicom_metadata, parse_dicom_selected_frames,
};
use crate::error::{Error, SeriesProblem};
use crate::limits::{KeptTally, PixelLimits, shortened};

use super::assemble::assemble_series_groups;
use super::color::{only_pictures, warn_missing_files};
use super::directory::{
    BoundedFileRead, Scope, compare_copies, parallel_map, read_dicom_file_bounded,
    series_source_directory,
};
use super::folders::{Tree, is_link};
use super::geometry::geometry_error;
use super::mixed::is_of_several_people;
use super::{MAX_DICOM_FILE_BYTES, Volume, safe_skip_reason};

/// Metadata-only selected series plus the source file path for each ordered
/// native slice. Pixel data is decoded lazily only for slices actually needed.
#[derive(Clone)]
pub(super) struct SliceSource {
    pub(super) path: PathBuf,
    pub(super) frame_index: usize,
}

pub(crate) struct SelectedSeries {
    pub(crate) volume: Volume,
    pub(super) slice_sources: Vec<SliceSource>,
}

impl SelectedSeries {
    pub(crate) fn load_all_slices(&mut self) -> Result<(), Error> {
        let all: Vec<usize> = (0..self.volume.slices).collect();
        self.load_native_slices(&all)
    }

    pub(crate) fn load_native_slices(&mut self, indices: &[usize]) -> Result<(), Error> {
        if self.slice_sources.len() != self.volume.slices
            || self.volume.data.len() != self.volume.slices
        {
            return Err(geometry_error(
                "series source paths do not match assembled slice count",
            ));
        }
        for &index in indices {
            if self.slice_sources.get(index).is_none() {
                return Err(geometry_error(format!(
                    "native slice index {index} is out of range 0..{}",
                    self.volume.slices.saturating_sub(1)
                )));
            }
        }
        let mut unique_indices = indices.to_vec();
        unique_indices.sort_unstable();
        unique_indices.dedup();
        let mut by_path: BTreeMap<PathBuf, Vec<(usize, usize)>> = BTreeMap::new();
        for &index in &unique_indices {
            let source = &self.slice_sources[index];
            by_path
                .entry(source.path.clone())
                .or_default()
                .push((index, source.frame_index));
        }
        let groups: Vec<(PathBuf, Vec<(usize, usize)>)> = by_path.into_iter().collect();
        let results = parallel_map(&groups, |group| load_slices_from_file(&group.0, &group.1));
        for result in results {
            for (slice_index, loaded) in result? {
                let slice = self.volume.data.get_mut(slice_index).ok_or_else(|| {
                    geometry_error("internal error: selected slice table is too short")
                })?;
                slice.raw = loaded.raw;
                slice.signed = loaded.signed;
                slice.slope = loaded.slope;
                slice.intercept = loaded.intercept;
            }
        }
        Ok(())
    }
}

pub(super) struct LoadedSlice {
    raw: Vec<u16>,
    signed: bool,
    slope: f64,
    intercept: f64,
}

pub(super) fn load_slices_from_file(
    path: &Path,
    requests: &[(usize, usize)],
) -> Result<Vec<(usize, LoadedSlice)>, Error> {
    let bytes = match read_dicom_file_bounded(path) {
        BoundedFileRead::Bytes(bytes) => bytes,
        BoundedFileRead::Io(err) => {
            return Err(Error::Io(std::io::Error::other(err)).with_path(path));
        }
        BoundedFileRead::NotDicom => {
            return Err(Error::Parse(format!(
                "{}: not a DICOM Part 10 file",
                path.display()
            )));
        }
        BoundedFileRead::TooLarge(size) => {
            return Err(Error::Parse(format!(
                "{}: file is too large ({size} bytes; maximum supported file size is {MAX_DICOM_FILE_BYTES} bytes)",
                path.display()
            )));
        }
    };
    let frame_indices: Vec<usize> = requests
        .iter()
        .map(|&(_, frame_index)| frame_index)
        .collect();
    let (image, decoded) =
        parse_dicom_selected_frames(&bytes, &frame_indices).map_err(|err| err.with_path(path))?;
    let signed = image.pixel_representation == 1;
    let mut by_frame: BTreeMap<usize, Vec<u16>> = decoded.into_iter().collect();
    let mut loaded = Vec::with_capacity(requests.len());
    for &(slice_index, frame_index) in requests {
        let (slope, intercept) = if image.is_color() {
            (1.0, 0.0)
        } else {
            image
                .frame_metadata
                .get(frame_index)
                .map(|metadata| (metadata.rescale_slope, metadata.rescale_intercept))
                .unwrap_or((image.rescale_slope, image.rescale_intercept))
        };
        let raw = match by_frame.remove(&frame_index) {
            Some(mut samples) => {
                if image.color_bits() > 8 {
                    for sample in &mut samples {
                        *sample = u16::from(image.color_byte(i32::from(*sample)));
                    }
                }
                samples
            }
            None => {
                return Err(Error::Parse(format!(
                    "{}: decoded image has no frame {frame_index}",
                    path.display()
                )));
            }
        };
        loaded.push((
            slice_index,
            LoadedSlice {
                raw,
                signed,
                slope,
                intercept,
            },
        ));
    }
    Ok(loaded)
}

enum SelectedFileOutcome {
    Other,
    Parsed {
        path: PathBuf,
        image: Box<DicomImage>,
    },
    Failed {
        file_name: String,
        reason: String,
    },
    NonImage {
        file_name: String,
        reason: String,
    },
    Unreadable {
        file_name: String,
        reason: String,
    },
}

fn scan_selected_file(
    path: &Path,
    file_name: String,
    original_series_uid: &str,
    kept: &KeptTally,
) -> SelectedFileOutcome {
    let bytes = match read_dicom_file_bounded(path) {
        BoundedFileRead::Bytes(bytes) => bytes,
        BoundedFileRead::NotDicom | BoundedFileRead::TooLarge(_) => {
            return SelectedFileOutcome::Other;
        }
        BoundedFileRead::Io(reason) => {
            return SelectedFileOutcome::Unreadable { file_name, reason };
        }
    };
    if extract_series_uid(&bytes).as_deref() != Some(original_series_uid) {
        return SelectedFileOutcome::Other;
    }
    let parsed = parse_dicom_metadata(&bytes)
        .and_then(|image| kept.admit(&image, bytes.len()).map(|()| image));
    match parsed {
        Ok(image) if image.series_uid == original_series_uid => SelectedFileOutcome::Parsed {
            path: path.to_path_buf(),
            image: Box::new(image),
        },
        Ok(_) => SelectedFileOutcome::Other,
        Err(err @ Error::NotImage(_)) => SelectedFileOutcome::NonImage {
            file_name,
            reason: shortened(err.to_string()),
        },
        Err(err) => SelectedFileOutcome::Failed {
            file_name,
            reason: shortened(err.to_string()),
        },
    }
}

/// Whether any *other* folder under `root` contains a file whose recoverable
/// SeriesInstanceUID matches `series_uid` (ignoring a derived `#hash` suffix).
/// Does not traverse symbolic links or reparse points.
pub(crate) fn series_uid_appears_in_other_directory(
    root: &Path,
    source_directory: &Path,
    series_uid: &str,
) -> bool {
    let base_uid = series_uid.split('#').next().unwrap_or(series_uid);
    let root_canonical = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let source =
        fs::canonicalize(source_directory).unwrap_or_else(|_| source_directory.to_path_buf());
    let mut stack = vec![root.to_path_buf()];
    while let Some(current) = stack.pop() {
        let canonical = fs::canonicalize(&current).unwrap_or_else(|_| current.clone());
        if !canonical.starts_with(&root_canonical) {
            continue;
        }
        let in_source = canonical == source;
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if is_link(&metadata) {
                continue;
            }
            if metadata.is_dir() {
                stack.push(path);
            } else if metadata.is_file()
                && !in_source
                && let BoundedFileRead::Bytes(bytes) = read_dicom_file_bounded(&path)
                && extract_series_uid(&bytes).as_deref() == Some(base_uid)
            {
                return true;
            }
        }
    }
    false
}

pub(crate) fn load_selected_series_metadata(
    dir: &Path,
    series_uid: &str,
) -> Result<SelectedSeries, Error> {
    load_selected_series_metadata_impl(dir, series_uid, series_uid, false, Scope::Flat)
}

/// For the commands: what `scan_series_everywhere` finds.
pub(crate) fn load_selected_series_everywhere(
    dir: &Path,
    series_uid: &str,
) -> Result<SelectedSeries, Error> {
    load_selected_series_metadata_impl(dir, series_uid, series_uid, false, Scope::Everywhere)
}

pub(crate) fn load_selected_series_metadata_private(
    dir: &Path,
    series_uid: &str,
    reported_series_uid: &str,
) -> Result<SelectedSeries, Error> {
    load_selected_series_metadata_impl(dir, series_uid, reported_series_uid, true, Scope::Flat)
}

pub(super) fn load_selected_series_metadata_impl(
    dir: &Path,
    series_uid: &str,
    reported_series_uid: &str,
    private_details: bool,
    scope: Scope,
) -> Result<SelectedSeries, Error> {
    let original_series_uid = series_uid
        .split('#')
        .next()
        .unwrap_or(series_uid)
        .to_string();
    let entries = fs::read_dir(dir).map_err(|err| {
        if private_details {
            Error::Usage("directory is not accessible".to_string())
        } else {
            Error::Io(err).with_path(dir)
        }
    })?;
    let mut paths: Vec<(PathBuf, String)> = Vec::new();
    let mut unreadable: Option<(String, String)> = None;
    if scope != Scope::Flat {
        let tree = Tree::of(dir)?;
        paths = tree.files;
        let folder = tree.unreadable.into_iter().next();
        unreadable = folder.map(|name| (name, "the folder could not be read".to_string()));
    }
    for entry in entries.filter(|_| scope == Scope::Flat) {
        let entry = entry.map_err(|err| {
            if private_details {
                Error::Usage("directory is not accessible".to_string())
            } else {
                Error::Io(err).with_path(dir)
            }
        })?;
        let path = entry.path();
        if matches!(entry.file_type(), Ok(file_type) if file_type.is_file()) {
            let name = entry.file_name().to_string_lossy().into_owned();
            paths.push((path, name));
        }
    }
    // As when the whole folder is read: of two copies of a slice, the same one is kept.
    paths.sort_by(|a, b| a.1.cmp(&b.1));
    let kept = KeptTally::new();
    let outcomes = parallel_map(&paths, |(path, name)| {
        scan_selected_file(path, name.clone(), &original_series_uid, &kept)
    });
    let mut paths_and_images: Vec<(PathBuf, DicomImage)> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    let mut non_image_problems: Vec<String> = Vec::new();
    for outcome in outcomes {
        match outcome {
            SelectedFileOutcome::Other => {}
            SelectedFileOutcome::Parsed { path, image } => {
                paths_and_images.push((path, *image));
            }
            SelectedFileOutcome::Failed { file_name, reason } => {
                if private_details {
                    problems.push(safe_skip_reason(&reason));
                } else {
                    problems.push(format!("file '{file_name}': {reason}"));
                }
            }
            SelectedFileOutcome::NonImage { file_name, reason } => {
                if private_details {
                    non_image_problems.push(safe_skip_reason(&reason));
                } else {
                    non_image_problems.push(format!("file '{file_name}': {reason}"));
                }
            }
            SelectedFileOutcome::Unreadable { file_name, reason } => {
                if unreadable.is_none() {
                    unreadable = Some((file_name, reason));
                }
            }
        }
    }
    if let Some((file_name, reason)) = unreadable {
        return Err(Error::Series(SeriesProblem::Unreadable {
            series: reported_series_uid.to_string(),
            file: (!private_details).then_some((file_name, reason)),
        }));
    }
    let skipped = |reason: String| {
        Error::Series(SeriesProblem::Skipped {
            series: reported_series_uid.to_string(),
            reason,
        })
    };
    let not_found = || {
        Error::Series(SeriesProblem::NotFound {
            series: reported_series_uid.to_string(),
            directory: (!private_details).then(|| dir.to_path_buf()),
        })
    };
    let pictures = !paths_and_images.is_empty()
        && paths_and_images
            .iter()
            .all(|(_, image)| only_pictures(std::slice::from_ref(image)));
    if !problems.is_empty() && !pictures {
        let reason = if paths_and_images.is_empty() {
            problems.join("; ")
        } else {
            format!(
                "series contains one or more unusable files: {}",
                problems.join("; ")
            )
        };
        return Err(skipped(reason));
    }
    if !non_image_problems.is_empty() && paths_and_images.is_empty() {
        return Err(skipped(non_image_problems.join("; ")));
    }
    if paths_and_images.is_empty() {
        return Err(not_found());
    }
    let paths: Vec<PathBuf> = paths_and_images
        .iter()
        .map(|(path, _)| path.clone())
        .collect();
    let mut images: Vec<DicomImage> = paths_and_images
        .into_iter()
        .map(|(_, image)| image)
        .collect();
    compare_copies(&paths, &mut images, &PixelLimits::new());
    let mut groups = assemble_series_groups(&images).map_err(|err| {
        let reason = err.to_string();
        if is_of_several_people(&reason) {
            return Error::Series(SeriesProblem::SeveralPeople {
                series: reported_series_uid.to_string(),
            });
        }
        skipped(match private_details {
            true => safe_skip_reason(&reason),
            false => reason,
        })
    })?;
    if let Some(position) = groups
        .iter()
        .position(|group| group.volume.series_uid == series_uid)
    {
        let group = groups.remove(position);
        let source_directory = series_source_directory(&paths, &group.slice_sources);
        let slice_sources = group
            .slice_sources
            .into_iter()
            .map(|(image_index, frame_index)| SliceSource {
                path: paths[image_index].clone(),
                frame_index,
            })
            .collect();
        let mut volume = group.volume;
        volume.source_directory = source_directory;
        if !problems.is_empty() {
            warn_missing_files(&mut volume, problems.len());
        }
        Ok(SelectedSeries {
            volume,
            slice_sources,
        })
    } else if groups.len() > 1 && series_uid == original_series_uid {
        let parts = groups.iter().map(|group| group.volume.series_uid.clone());
        Err(Error::Series(SeriesProblem::Split {
            series: reported_series_uid.to_string(),
            count: groups.len(),
            parts: (!private_details).then(|| parts.collect()),
        }))
    } else {
        Err(not_found())
    }
}
