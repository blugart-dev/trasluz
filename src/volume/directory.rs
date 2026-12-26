use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::thread;

use crate::dicom::{
    DicomImage, Reading, decoded_digests, extract_series_uid, parse_dicom, parse_dicom_metadata,
};
use crate::error::{Error, SeriesProblem};
use crate::limits::{KeptTally, shortened};

use super::assemble::assemble_series_groups;
use super::color::{only_pictures, warn_missing_files};
use super::copies::possible_copies;
use super::selected::{SelectedSeries, SliceSource};
use super::{DirectoryScan, MAX_DICOM_FILE_BYTES, SkippedEntry, Volume};

/// Which files of a folder are looked at, and which ones make a series.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    /// Those in the folder itself.
    Flat,
    /// Also those in the folders inside, each folder on its own.
    PerFolder,
    /// The same, together: discs spread a series over several folders.
    Everywhere,
}

pub(super) struct ScannedFile {
    path: PathBuf,
    image: DicomImage,
}

pub(super) fn parallel_map<I, T, F>(items: &[I], map: F) -> Vec<T>
where
    I: Sync,
    T: Send,
    F: Fn(&I) -> T + Sync,
{
    if items.is_empty() {
        return Vec::new();
    }
    let threads = if items.len() == 1 {
        1
    } else {
        thread::available_parallelism()
            .map(|value| value.get())
            .unwrap_or(1)
            .min(items.len())
            .max(1)
    };
    if threads <= 1 {
        return items.iter().map(map).collect();
    }
    let chunk_size = items.len().div_ceil(threads);
    let mut slots: Vec<Option<T>> = (0..items.len()).map(|_| None).collect();
    let collected: Vec<Vec<(usize, T)>> = thread::scope(|scope| {
        let mut handles = Vec::new();
        for (chunk_index, chunk) in items.chunks(chunk_size).enumerate() {
            let start = chunk_index * chunk_size;
            let map_ref = &map;
            handles.push(scope.spawn(move || {
                chunk
                    .iter()
                    .enumerate()
                    .map(|(offset, item)| (start + offset, map_ref(item)))
                    .collect::<Vec<(usize, T)>>()
            }));
        }
        handles
            .into_iter()
            .map(|handle| handle.join().expect("worker thread panicked"))
            .collect()
    });
    for chunk in collected {
        for (index, value) in chunk {
            slots[index] = Some(value);
        }
    }
    slots
        .into_iter()
        .map(|slot| slot.expect("worker result missing"))
        .collect()
}

pub(super) struct ParsedDirectoryFiles {
    files: Vec<ScannedFile>,
    file_skips: Vec<SkippedEntry>,
    skip_reasons_by_key: BTreeMap<(String, PathBuf), Vec<String>>,
    non_image_reasons_by_key: BTreeMap<(String, PathBuf), Vec<String>>,
    unreadable_files: Vec<(PathBuf, String)>,
}

pub(super) struct FileOutcome {
    directory: PathBuf,
    scanned: Option<ScannedFile>,
    skip: Option<(String, String)>,
    uid_problem: Option<(String, String)>,
    non_image_problem: Option<(String, String)>,
    unreadable: Option<String>,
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

fn process_directory_file(path: &Path, metadata_only: bool, kept: &KeptTally) -> FileOutcome {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    process_directory_file_as(path, file_name, metadata_only, kept)
}

fn process_directory_file_as(
    path: &Path,
    file_name: String,
    metadata_only: bool,
    kept: &KeptTally,
) -> FileOutcome {
    let directory = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let bytes = match read_dicom_file_bounded(path) {
        BoundedFileRead::Bytes(bytes) => bytes,
        BoundedFileRead::NotDicom => {
            return FileOutcome {
                directory,
                scanned: None,
                skip: Some((
                    file_name,
                    "not a DICOM Part 10 file (missing DICM magic at offset 128)".to_string(),
                )),
                uid_problem: None,
                non_image_problem: None,
                unreadable: None,
            };
        }
        BoundedFileRead::TooLarge(size) => {
            return FileOutcome {
                directory,
                scanned: None,
                skip: Some((
                    file_name,
                    format!(
                        "file is too large ({size} bytes; maximum supported file size is {MAX_DICOM_FILE_BYTES} bytes)"
                    ),
                )),
                uid_problem: None,
                non_image_problem: None,
                unreadable: None,
            };
        }
        BoundedFileRead::Io(reason) => {
            let reason = format!("I/O error reading file: {reason}");
            return FileOutcome {
                directory,
                scanned: None,
                skip: Some((file_name.clone(), reason)),
                uid_problem: None,
                non_image_problem: None,
                unreadable: Some(file_name),
            };
        }
    };
    let parsed = if metadata_only {
        parse_dicom_metadata(&bytes)
    } else {
        parse_dicom(&bytes)
    }
    .and_then(|image| kept.admit(&image, bytes.len()).map(|()| image));
    match parsed {
        Ok(image) => FileOutcome {
            directory,
            scanned: Some(ScannedFile {
                path: path.to_path_buf(),
                image,
            }),
            skip: None,
            uid_problem: None,
            non_image_problem: None,
            unreadable: None,
        },
        Err(err) => {
            let non_image = matches!(&err, Error::NotImage(_));
            let reason = shortened(err.to_string());
            let uid_reason = extract_series_uid(&bytes)
                .map(|uid| (uid, format!("file '{file_name}': {reason}")));
            let (uid_problem, non_image_problem) = if non_image {
                (None, uid_reason)
            } else {
                (uid_reason, None)
            };
            FileOutcome {
                directory,
                scanned: None,
                skip: Some((file_name, reason)),
                uid_problem,
                non_image_problem,
                unreadable: None,
            }
        }
    }
}

pub(super) fn is_link_like_metadata(metadata: &fs::Metadata) -> bool {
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

pub(super) fn collect_recursive_entries(
    root: &Path,
    current: &Path,
    paths: &mut Vec<(PathBuf, String)>,
    non_file_skips: &mut Vec<(String, String)>,
) -> Result<(), Error> {
    let entries = match fs::read_dir(current) {
        Ok(entries) => entries,
        Err(err) if current == root => return Err(Error::Io(err).with_path(current)),
        // Discs have folders of the system that nobody else can open.
        Err(err) => {
            non_file_skips.push((
                relative_name(root, current),
                format!("the folder could not be read: {err}"),
            ));
            return Ok(());
        }
    };
    let mut items: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| Error::Io(err).with_path(current))?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        items.push((name, path));
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, path) in items {
        let relative = relative_name(root, &path);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(err) => {
                non_file_skips.push((
                    relative,
                    format!("could not inspect directory entry: {err}"),
                ));
                continue;
            }
        };
        if is_link_like_metadata(&metadata) {
            non_file_skips.push((
                relative,
                "symbolic link or reparse point was not traversed".to_string(),
            ));
            continue;
        }
        if metadata.is_dir() {
            collect_recursive_entries(root, &path, paths, non_file_skips)?;
        } else if metadata.is_file() {
            paths.push((path, relative));
        } else {
            non_file_skips.push((relative, "not a regular file; skipped".to_string()));
        }
    }
    Ok(())
}

pub(super) fn collect_directory_files(
    dir: &Path,
    metadata_only: bool,
) -> Result<ParsedDirectoryFiles, Error> {
    collect_directory_files_mode(dir, metadata_only, Scope::Flat)
}

pub(super) fn collect_directory_files_mode(
    dir: &Path,
    metadata_only: bool,
    scope: Scope,
) -> Result<ParsedDirectoryFiles, Error> {
    let kept = KeptTally::new();
    if scope != Scope::Flat {
        let mut paths: Vec<(PathBuf, String)> = Vec::new();
        let mut non_file_skips: Vec<(String, String)> = Vec::new();
        collect_recursive_entries(dir, dir, &mut paths, &mut non_file_skips)?;
        paths.sort_by(|a, b| a.1.cmp(&b.1));
        let outcomes = parallel_map(&paths, |(path, name)| {
            let mut outcome = process_directory_file_as(path, name.clone(), metadata_only, &kept);
            if scope == Scope::Everywhere {
                outcome.directory = dir.to_path_buf();
            }
            outcome
        });
        return finish_directory_files(outcomes, non_file_skips);
    }
    let entries = fs::read_dir(dir).map_err(|err| Error::Io(err).with_path(dir))?;
    let mut paths = Vec::new();
    let mut non_file_skips: Vec<(String, String)> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| Error::Io(err).with_path(dir))?;
        let path = entry.path();
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        match entry.file_type() {
            Ok(file_type) if file_type.is_file() => paths.push(path),
            Ok(file_type) if file_type.is_dir() => non_file_skips.push((
                file_name,
                "directory entry was not scanned (this command reads a flat directory only)"
                    .to_string(),
            )),
            Ok(_) => non_file_skips.push((file_name, "not a regular file; skipped".to_string())),
            Err(err) => non_file_skips.push((
                file_name,
                format!("could not inspect directory entry: {err}"),
            )),
        }
    }
    paths.sort();
    let outcomes = parallel_map(&paths, |path| {
        process_directory_file(path, metadata_only, &kept)
    });
    finish_directory_files(outcomes, non_file_skips)
}

pub(super) fn finish_directory_files(
    outcomes: Vec<FileOutcome>,
    non_file_skips: Vec<(String, String)>,
) -> Result<ParsedDirectoryFiles, Error> {
    let capacity = outcomes.len();
    let mut files = Vec::with_capacity(capacity);
    let mut file_skips = non_file_skips;
    let mut skip_reasons_by_key: BTreeMap<(String, PathBuf), Vec<String>> = BTreeMap::new();
    let mut non_image_reasons_by_key: BTreeMap<(String, PathBuf), Vec<String>> = BTreeMap::new();
    let mut unreadable_files = Vec::new();
    for outcome in outcomes {
        let directory = outcome.directory;
        if let Some(scanned) = outcome.scanned {
            files.push(scanned);
        }
        if let Some((uid, problem)) = outcome.uid_problem {
            skip_reasons_by_key
                .entry((uid, directory.clone()))
                .or_default()
                .push(problem);
        }
        if let Some((uid, problem)) = outcome.non_image_problem {
            non_image_reasons_by_key
                .entry((uid, directory.clone()))
                .or_default()
                .push(problem);
        }
        if let Some(skip) = outcome.skip {
            file_skips.push(skip);
        }
        if let Some(file) = outcome.unreadable {
            unreadable_files.push((directory, file));
        }
    }
    file_skips.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let file_skips = file_skips
        .into_iter()
        .map(|(file, reason)| SkippedEntry::file(file, reason))
        .collect();
    Ok(ParsedDirectoryFiles {
        files,
        file_skips,
        skip_reasons_by_key,
        non_image_reasons_by_key,
        unreadable_files,
    })
}

/// Load valid image objects from `dir`, skipping unusable files. Use
/// [`scan_directory`] when the skipped entries are needed too.
pub fn load_images_from_dir(dir: &Path) -> Result<Vec<DicomImage>, Error> {
    Ok(collect_directory_files(dir, false)?
        .files
        .into_iter()
        .map(|file| file.image)
        .collect())
}

/// Group parsed images by SeriesInstanceUID in ascending UID order.
pub fn group_by_series(images: Vec<DicomImage>) -> BTreeMap<String, Vec<DicomImage>> {
    let mut grouped: BTreeMap<String, Vec<DicomImage>> = BTreeMap::new();
    for image in images {
        grouped
            .entry(image.series_uid.clone())
            .or_default()
            .push(image);
    }
    grouped
}

pub(super) fn scan_directory_with_mode(
    dir: &Path,
    metadata_only: bool,
) -> Result<DirectoryScan, Error> {
    scan_directory_with_mode_options(dir, metadata_only, Scope::Flat)
}

/// Reads the pixels of the images that may be copies of others, so that they
/// can be told.
pub(super) fn compare_copies(paths: &[PathBuf], images: &mut [DicomImage]) {
    let wanted = possible_copies(images.iter());
    let digests = parallel_map(&wanted, |&at| match read_dicom_file_bounded(&paths[at]) {
        BoundedFileRead::Bytes(bytes) => decoded_digests(&bytes, Reading::STRICT).ok(),
        _ => None,
    });
    for (at, digests) in wanted.into_iter().zip(digests) {
        if let Some(digests) = digests {
            images[at].pixel_digests = digests;
        }
    }
}

pub(super) fn series_source_directory(
    paths: &[PathBuf],
    slice_sources: &[(usize, usize)],
) -> Option<PathBuf> {
    let mut directories = slice_sources.iter().filter_map(|(image_index, _)| {
        paths
            .get(*image_index)
            .and_then(|path| path.parent())
            .map(Path::to_path_buf)
    });
    let first = directories.next()?;
    Some(first)
}

pub(super) fn scan_directory_with_mode_options(
    dir: &Path,
    metadata_only: bool,
    scope: Scope,
) -> Result<DirectoryScan, Error> {
    let parsed = collect_directory_files_mode(dir, true, scope)?;
    let mut grouped: BTreeMap<(String, PathBuf), Vec<ScannedFile>> = BTreeMap::new();
    for file in parsed.files {
        let directory = match scope {
            Scope::Everywhere => Some(dir),
            Scope::Flat | Scope::PerFolder => file.path.parent(),
        };
        let directory = directory.map(Path::to_path_buf).unwrap_or_default();
        grouped
            .entry((file.image.series_uid.clone(), directory))
            .or_default()
            .push(file);
    }
    let image_uids: BTreeSet<String> = grouped.keys().map(|(uid, _)| uid.clone()).collect();
    let non_image_reasons = parsed.non_image_reasons_by_key;
    let mut volumes = Vec::new();
    let mut series_skips = Vec::new();
    let skipped_reasons_by_key = parsed.skip_reasons_by_key;
    let mut output_skipped_reasons: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut assembled_uids = BTreeSet::new();
    for ((uid, directory), files) in grouped {
        let unreadable_in_directory: Vec<&str> = parsed
            .unreadable_files
            .iter()
            .filter(|(unreadable_dir, _)| unreadable_dir == &directory)
            .map(|(_, name)| name.as_str())
            .collect();
        if !unreadable_in_directory.is_empty() {
            let reason = format!(
                "directory contains unreadable file(s) ({}) that could belong to this series; refusing to assemble a possibly partial series",
                unreadable_in_directory.join(", ")
            );
            series_skips.push(SkippedEntry::series(uid.clone(), reason.clone()));
            output_skipped_reasons
                .entry(uid.clone())
                .or_default()
                .push(reason);
            continue;
        }
        let file_problems = skipped_reasons_by_key
            .get(&(uid.clone(), directory.clone()))
            .cloned()
            .unwrap_or_default();
        let paths: Vec<PathBuf> = files.iter().map(|file| file.path.clone()).collect();
        let mut images: Vec<DicomImage> = files.into_iter().map(|file| file.image).collect();
        compare_copies(&paths, &mut images);
        if !file_problems.is_empty() && !only_pictures(&images) {
            // Never assemble a partial series whose other member files were
            // unusable: that could silently distort geometry.
            let reason = format!(
                "series contains one or more unusable files: {}",
                file_problems.join("; ")
            );
            series_skips.push(SkippedEntry::series(uid.clone(), reason.clone()));
            output_skipped_reasons
                .entry(uid.clone())
                .or_default()
                .push(reason);
            continue;
        }
        match assemble_series_groups(&images) {
            Ok(mut assembled) => {
                if !file_problems.is_empty() {
                    for group in &mut assembled {
                        warn_missing_files(&mut group.volume, file_problems.len());
                    }
                }
                if metadata_only {
                    for group in assembled {
                        let source_directory =
                            series_source_directory(&paths, &group.slice_sources);
                        let mut volume = group.volume;
                        volume.source_directory = source_directory;
                        volumes.push(volume);
                        assembled_uids.insert(uid.clone());
                    }
                } else {
                    let mut loaded_volumes = Vec::with_capacity(assembled.len());
                    let mut load_error = None;
                    for group in assembled {
                        let source_directory =
                            series_source_directory(&paths, &group.slice_sources);
                        let slice_sources = group
                            .slice_sources
                            .into_iter()
                            .map(|(image_index, frame_index)| SliceSource {
                                path: paths[image_index].clone(),
                                frame_index,
                            })
                            .collect();
                        let mut selected = SelectedSeries {
                            volume: group.volume,
                            slice_sources,
                        };
                        let all: Vec<usize> = (0..selected.volume.slices).collect();
                        if let Err(err) = selected.load_native_slices(&all) {
                            load_error = Some(err.to_string());
                            break;
                        }
                        selected.volume.source_directory = source_directory;
                        loaded_volumes.push(selected.volume);
                    }
                    if let Some(reason) = load_error {
                        series_skips.push(SkippedEntry::series(uid.clone(), reason.clone()));
                        output_skipped_reasons
                            .entry(uid.clone())
                            .or_default()
                            .push(reason);
                    } else {
                        volumes.extend(loaded_volumes);
                        assembled_uids.insert(uid.clone());
                    }
                }
            }
            Err(err) => {
                let reason = err.to_string();
                series_skips.push(SkippedEntry::series(uid.clone(), reason.clone()));
                output_skipped_reasons
                    .entry(uid.clone())
                    .or_default()
                    .push(reason);
            }
        }
    }
    for uid in &assembled_uids {
        output_skipped_reasons.remove(uid);
    }
    for ((uid, _), reasons) in non_image_reasons {
        if !image_uids.contains(&uid) {
            output_skipped_reasons
                .entry(uid)
                .or_default()
                .extend(reasons);
        }
    }
    let mut skipped = parsed.file_skips;
    skipped.extend(series_skips);
    Ok(DirectoryScan {
        volumes,
        skipped,
        skipped_reasons: output_skipped_reasons,
    })
}

/// Scan `dir` and assemble every usable series, reporting all skipped files
/// and series instead of aborting on the first unusable object.
pub fn scan_directory(dir: &Path) -> Result<DirectoryScan, Error> {
    scan_directory_with_mode(dir, false)
}

/// Fast metadata-only directory scan used by the `series` command. Pixel
/// payloads are structurally validated (including JPEG Lossless headers/tables
/// and EOI presence) but not decoded. Returned volumes have empty slice data.
pub(crate) fn scan_series_metadata(dir: &Path) -> Result<DirectoryScan, Error> {
    scan_directory_with_mode(dir, true)
}

/// Recursive metadata-only scan for MCP study/series discovery.
pub(crate) fn scan_series_metadata_recursive(dir: &Path) -> Result<DirectoryScan, Error> {
    scan_directory_with_mode_options(dir, true, Scope::PerFolder)
}

/// The same for the `series` command, with the series that are spread over
/// several folders as one.
pub(crate) fn scan_series_everywhere(dir: &Path) -> Result<DirectoryScan, Error> {
    scan_directory_with_mode_options(dir, true, Scope::Everywhere)
}

/// Load and assemble every usable series in `dir`, sorted by UID, ignoring
/// skipped entries. Use [`scan_directory`] to retrieve the skipped list.
pub fn load_volumes(dir: &Path) -> Result<Vec<Volume>, Error> {
    Ok(scan_directory(dir)?.volumes)
}

/// Load and assemble one selected series from `dir`.
pub fn load_volume(dir: &Path, series_uid: &str) -> Result<Volume, Error> {
    let scan = scan_directory(dir)?;
    let skipped_reason = scan.skipped_reason(series_uid);
    if let Some(volume) = scan
        .volumes
        .into_iter()
        .find(|volume| volume.series_uid == series_uid)
    {
        return Ok(volume);
    }
    if let Some(reason) = skipped_reason {
        return Err(Error::Series(SeriesProblem::Skipped {
            series: series_uid.to_string(),
            reason,
        }));
    }
    Err(Error::Series(SeriesProblem::NotFound {
        series: series_uid.to_string(),
        directory: Some(dir.to_path_buf()),
    }))
}
