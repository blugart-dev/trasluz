//! Checks of the copy as a whole: ZIP entries, links and the disc's index.

use std::collections::{BTreeMap, BTreeSet};

use crate::dicom::parse_dicomdir;
use crate::doctor::media::{InputKind, MediaInput, MediaProblemKind};
use crate::doctor::zip::ZipEntryProblem;
use crate::doctor::{DicomDirReport, Issue, Language, MediaPathEntry, Severity, ZipReport};
use crate::i18n::Plural;
use crate::privacy::Privacy;

use super::files::is_dicomdir;

fn resolve_reference(base: &str, components: &[String]) -> Option<String> {
    let mut parts: Vec<&str> = base.split('/').filter(|part| !part.is_empty()).collect();
    for component in components {
        for sub in component.split('/') {
            let sub = sub.trim();
            if sub.is_empty() || sub == "." {
                continue;
            }
            if sub == ".." {
                parts.pop()?;
                continue;
            }
            if sub.starts_with('\\') || sub.contains('\0') || sub.as_bytes().get(1) == Some(&b':') {
                return None;
            }
            parts.push(sub);
        }
    }
    Some(parts.join("/"))
}

#[derive(Default)]
pub(super) struct IndexAudit {
    pub(super) report: Option<DicomDirReport>,
    pub(super) issues: Vec<Issue>,
    /// Files the index lists and that are present.
    pub(super) listed: BTreeSet<String>,
}

fn path_entries<'a>(
    paths: impl Iterator<Item = &'a String>,
    privacy: &Privacy,
    label: fn(&str) -> String,
) -> Vec<MediaPathEntry> {
    paths
        .enumerate()
        .map(|(index, path)| MediaPathEntry {
            label: label(&(index + 1).to_string()),
            file: privacy.file(path),
        })
        .collect()
}

/// Compares every DICOMDIR with the files that are really there. `images` are
/// the keys of all DICOM files found.
pub(super) fn audit_index(
    media: &MediaInput,
    images: &BTreeSet<String>,
    lang: Language,
    privacy: &Privacy,
) -> IndexAudit {
    let indexes: Vec<_> = media
        .files
        .iter()
        .filter(|file| is_dicomdir(&file.key))
        .collect();
    if indexes.is_empty() {
        return IndexAudit::default();
    }
    let keys: BTreeSet<&str> = media.files.iter().map(|file| file.key.as_str()).collect();
    // Discs written elsewhere may differ in case from their own index.
    let mut lower: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for key in &keys {
        lower.entry(key.to_ascii_lowercase()).or_default().push(key);
    }
    let find_present = |path: &str| -> Option<String> {
        if keys.contains(path) {
            return Some(path.to_string());
        }
        match lower.get(&path.to_ascii_lowercase())?.as_slice() {
            [only] => Some((*only).to_string()),
            _ => None,
        }
    };
    let folder_of = |key: &str| {
        key.rsplit_once('/')
            .map_or("", |(head, _)| head)
            .to_string()
    };
    let mut issues = Vec::new();
    let mut referenced = BTreeSet::new();
    let mut missing = BTreeSet::new();
    let mut listed = BTreeSet::new();
    let mut readable_bases = Vec::new();
    let mut damaged = 0usize;
    let mut outside = 0usize;
    for file in &indexes {
        let base = folder_of(&file.key);
        let parsed = media
            .read_index(file)
            .ok()
            .and_then(|bytes| parse_dicomdir(&bytes).ok());
        let Some(parsed) = parsed else {
            damaged += 1;
            continue;
        };
        for record in &parsed.records {
            let Some(components) = &record.referenced_file_id else {
                continue;
            };
            let Some(path) = resolve_reference(&base, components) else {
                outside += 1;
                continue;
            };
            match find_present(&path) {
                Some(actual) => {
                    listed.insert(actual);
                }
                None => {
                    missing.insert(path.clone());
                }
            }
            referenced.insert(path);
        }
        readable_bases.push(base);
    }
    // Only images matter: viewers and manuals are never listed.
    let unreferenced: BTreeSet<String> = images
        .iter()
        .filter(|key| !listed.contains(*key))
        .filter(|key| {
            readable_bases
                .iter()
                .any(|base| base.is_empty() || key.starts_with(&format!("{base}/")))
        })
        .cloned()
        .collect();
    let texts = &lang.texts().copy;
    let mut push = |code: &'static str, severity, n: usize, text: &Plural| {
        if n > 0 {
            issues.push(Issue::counted(code, severity, n, lang.count(text, n)));
        }
    };
    push(
        "dicomdir_corrupt",
        Severity::Defect,
        damaged,
        &texts.index_corrupt,
    );
    push(
        "dicomdir_missing_files",
        Severity::Defect,
        missing.len(),
        &texts.index_missing,
    );
    push(
        "dicomdir_unreferenced_files",
        Severity::Notice,
        unreferenced.len(),
        &texts.index_unlisted,
    );
    push(
        "dicomdir_unsafe_reference",
        Severity::Notice,
        outside,
        &texts.index_outside,
    );
    let report = DicomDirReport {
        present: true,
        count: indexes.len(),
        path: match indexes.as_slice() {
            [only] => privacy.file(&only.key),
            _ => None,
        },
        referenced_count: referenced.len(),
        present_referenced_count: referenced.len() - missing.len(),
        missing_count: missing.len(),
        unreferenced_count: unreferenced.len(),
        missing: path_entries(missing.iter(), privacy, lang.texts().words.missing_file),
        unreferenced: path_entries(
            unreferenced.iter(),
            privacy,
            lang.texts().words.unlisted_image,
        ),
    };
    IndexAudit {
        report: Some(report),
        issues,
        listed,
    }
}

/// Problems found while listing the copy, one issue per kind.
pub(super) fn listing_issues(
    media: &MediaInput,
    lang: Language,
    privacy: &Privacy,
) -> (Vec<Issue>, Option<ZipReport>) {
    let count = |kind: &MediaProblemKind| {
        media
            .problems
            .iter()
            .filter(|problem| problem.kind == *kind)
            .count()
    };
    let texts = &lang.texts().copy;
    let mut general = Vec::new();
    let mut zip_issues = Vec::new();
    let mut push = |code: &'static str, severity, kind: &MediaProblemKind, text: &Plural| {
        let n = count(kind);
        if n > 0 {
            general.push(Issue::counted(code, severity, n, lang.count(text, n)));
        }
    };
    push(
        "link_skipped",
        Severity::Notice,
        &MediaProblemKind::LinkSkipped,
        &texts.links,
    );
    push(
        "media_read_problem",
        Severity::Defect,
        &MediaProblemKind::ReadProblem,
        &texts.unreadable,
    );
    if count(&MediaProblemKind::ZipCountMismatch) > 0 {
        zip_issues.push(Issue::new(
            "zip_count_mismatch",
            Severity::Defect,
            texts.zip_count.to_string(),
        ));
    }
    let entry_problems: Vec<&ZipEntryProblem> = media
        .problems
        .iter()
        .filter_map(|problem| match &problem.kind {
            MediaProblemKind::ZipEntry(problem) => Some(problem),
            _ => None,
        })
        .collect();
    let mut push = |code: &'static str, severity, kind: &ZipEntryProblem, text: &Plural| {
        let n = entry_problems
            .iter()
            .filter(|problem| **problem == kind)
            .count();
        if n > 0 {
            zip_issues.push(Issue::counted(code, severity, n, lang.count(text, n)));
        }
    };
    push(
        "zip_encrypted_entry",
        Severity::Notice,
        &ZipEntryProblem::Encrypted,
        &texts.zip_password,
    );
    push(
        "zip_entry_corrupt",
        Severity::Defect,
        &ZipEntryProblem::Corrupt,
        &texts.zip_corrupt,
    );
    push(
        "zip_entry_too_large",
        Severity::Notice,
        &ZipEntryProblem::TooLarge,
        &texts.zip_too_large,
    );
    push(
        "zip_unsafe_path",
        Severity::Notice,
        &ZipEntryProblem::UnsafePath,
        &texts.zip_outside,
    );
    let methods: BTreeSet<&str> = entry_problems
        .iter()
        .filter_map(|problem| match problem {
            ZipEntryProblem::UnsupportedMethod(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    for method in methods {
        zip_issues.push(Issue::new(
            "zip_unsupported_compression",
            Severity::Notice,
            (texts.zip_compression)(method),
        ));
    }
    let unsafe_paths = media
        .problems
        .iter()
        .filter(|problem| problem.kind == MediaProblemKind::ZipEntry(ZipEntryProblem::UnsafePath))
        .filter_map(|problem| problem.path.as_ref());
    let zip = (media.kind == InputKind::Zip).then(|| ZipReport {
        entry_count: media.zip.as_ref().map_or(0, |zip| zip.entries.len()),
        file_count: media.files.len(),
        unsafe_entries: path_entries(unsafe_paths, privacy, lang.texts().words.file),
        problems: zip_issues.clone(),
    });
    general.extend(zip_issues);
    (general, zip)
}
