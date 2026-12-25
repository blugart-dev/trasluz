use std::collections::{BTreeMap, BTreeSet};

use crate::dicom::parse_dicomdir;
use crate::doctor::{DicomDirReport, Issue, Language, MediaPathEntry, Privacy, ZipReport};

use super::super::media::{InputKind, MediaInput, MediaProblemKind};
use super::MAX_IMAGE_BYTES;
use super::failures::{
    is_auxiliary_media_key, reference_label, unreferenced_label, zip_label,
};

fn safe_record_type(value: &Option<String>, show_free_text: bool) -> Option<String> {
    if show_free_text {
        return value.clone();
    }
    value.as_ref().and_then(|text| {
        matches!(
            text.as_str(),
            "PATIENT"
                | "STUDY"
                | "SERIES"
                | "IMAGE"
                | "PRESENTATION"
                | "SR DOCUMENT"
                | "KEY OBJECT DOC"
                | "PRIVATE"
                | "RT DOSE"
                | "RT STRUCTURE SET"
                | "RT PLAN"
                | "RT TREAT RECORD"
                | "WAVEFORM"
                | "ENCAP DOC"
                | "MRDR"
                | "OVERLAY"
                | "CURVE"
                | "TOPIC"
                | "VISIT"
                | "RESULTS"
                | "INTERPRETATION"
                | "MEASUREMENT"
                | "SURFACE"
                | "REGISTRATION"
                | "FIDUCIAL"
                | "HANGING PROTOCOL"
                | "PALETTE"
                | "IMPLANT"
                | "IMPLANT ASSEMBLY"
                | "ASSESSMENT"
                | "DICOMDIR"
                | "OTHER"
        )
        .then(|| text.clone())
    })
}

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

pub(super) fn audit_dicomdir(
    media: &MediaInput,
    lang: Language,
    privacy: &Privacy,
) -> (Option<DicomDirReport>, Vec<Issue>, BTreeSet<String>) {
    let dicomdir_keys: BTreeSet<String> = media
        .files
        .iter()
        .filter(|file| {
            file.key
                .rsplit('/')
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case("DICOMDIR"))
        })
        .map(|file| file.key.clone())
        .collect();
    if dicomdir_keys.is_empty() {
        return (None, Vec::new(), dicomdir_keys);
    }
    let mut issues = Vec::new();
    let bases: Vec<(String, String)> = dicomdir_keys
        .iter()
        .map(|key| {
            let base = key
                .rsplit_once('/')
                .map(|(head, _)| head)
                .unwrap_or("")
                .to_string();
            (key.clone(), base)
        })
        .collect();
    let keys: BTreeSet<String> = media.files.iter().map(|file| file.key.clone()).collect();
    let mut lower: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for key in &keys {
        lower
            .entry(key.to_ascii_lowercase())
            .or_default()
            .push(key.clone());
    }
    let find_present = |path: &str| -> Option<String> {
        if keys.contains(path) {
            return Some(path.to_string());
        }
        let candidates = lower.get(&path.to_ascii_lowercase())?;
        (candidates.len() == 1).then(|| candidates[0].clone())
    };
    let in_base = |key: &str, base: &str| -> bool {
        base.is_empty()
            || (key.starts_with(base)
                && key.as_bytes().get(base.len()) == Some(&b'/'))
    };
    let owner_of = |key: &str| -> Option<&str> {
        bases
            .iter()
            .filter(|(_, base)| in_base(key, base))
            .max_by_key(|(_, base)| base.len())
            .map(|(key, _)| key.as_str())
    };
    let mut referenced_total = 0usize;
    let mut unsafe_references = 0usize;
    let mut missing_map: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut unreferenced_raw: Vec<String> = Vec::new();
    for (dicomdir_key, base) in &bases {
        let Some(file) = media.files.iter().find(|file| &file.key == dicomdir_key) else {
            continue;
        };
        let bytes = match media.read_full(file, MAX_IMAGE_BYTES) {
            Ok(bytes) => bytes,
            Err(_) => {
                issues.push(Issue {
                    code: "dicomdir_unreadable".to_string(),
                    severity: "error".to_string(),
                    message: lang
                        .pick(
                            "No se pudo leer DICOMDIR, por lo que no se pudieron comprobar los archivos a los que hace referencia.",
                            "DICOMDIR could not be read, so its referenced files could not be checked.",
                        )
                        .to_string(),
                    count: None,
                });
                continue;
            }
        };
        let parsed = match parse_dicomdir(&bytes) {
            Ok(parsed) => parsed,
            Err(_) => {
                issues.push(Issue {
                    code: "dicomdir_corrupt".to_string(),
                    severity: "error".to_string(),
                    message: lang
                        .pick(
                            "DICOMDIR está corrupto o no es un índice DICOMDIR válido.",
                            "DICOMDIR is corrupt or not a valid DICOMDIR index.",
                        )
                        .to_string(),
                    count: None,
                });
                continue;
            }
        };
        let mut referenced: BTreeMap<String, Option<String>> = BTreeMap::new();
        for record in &parsed.records {
            if let Some(components) = &record.referenced_file_id {
                match resolve_reference(base, components) {
                    Some(path) => {
                        referenced
                            .entry(path)
                            .or_insert_with(|| record.record_type.clone());
                    }
                    None => unsafe_references += 1,
                }
            }
        }
        referenced_total += referenced.len();
        let mut present_paths = BTreeSet::new();
        for (path, record_type) in &referenced {
            if let Some(actual) = find_present(path) {
                present_paths.insert(actual);
            } else {
                missing_map
                    .entry(path.clone())
                    .or_insert_with(|| record_type.clone());
            }
        }
        for key in &keys {
            if dicomdir_keys.contains(key)
                || is_auxiliary_media_key(key)
                || present_paths.contains(key)
            {
                continue;
            }
            if owner_of(key) == Some(dicomdir_key.as_str()) {
                unreferenced_raw.push(key.clone());
            }
        }
    }
    let mut missing_raw: Vec<(String, Option<String>)> = missing_map.into_iter().collect();
    missing_raw.sort_by(|a, b| a.0.cmp(&b.0));
    let missing: Vec<MediaPathEntry> = missing_raw
        .into_iter()
        .enumerate()
        .map(|(index, (path, record_type))| MediaPathEntry {
            label: reference_label(lang, index),
            file: privacy.file(&path),
            record_type: safe_record_type(&record_type, privacy.show_free_text),
        })
        .collect();
    unreferenced_raw.sort();
    unreferenced_raw.dedup();
    unreferenced_raw.sort();
    let unreferenced: Vec<MediaPathEntry> = unreferenced_raw
        .into_iter()
        .enumerate()
        .map(|(index, path)| MediaPathEntry {
            label: unreferenced_label(lang, index),
            file: privacy.file(&path),
            record_type: None,
        })
        .collect();
    let present_referenced_count = referenced_total.saturating_sub(missing.len());
    if !missing.is_empty() {
        issues.push(Issue {
            code: "dicomdir_missing_files".to_string(),
            severity: "error".to_string(),
            message: match lang {
                Language::En => format!(
                    "{} file(s) referenced by DICOMDIR are missing from the media.",
                    missing.len()
                ),
                Language::Es => format!(
                    "Faltan {} archivo(s) referenciado(s) por DICOMDIR en el soporte.",
                    missing.len()
                ),
            },
            count: Some(missing.len()),
        });
    }
    if !unreferenced.is_empty() {
        issues.push(Issue {
            code: "dicomdir_unreferenced_files".to_string(),
            severity: "warning".to_string(),
            message: match lang {
                Language::En => format!(
                    "{} file(s) are present on the media but not referenced by DICOMDIR.",
                    unreferenced.len()
                ),
                Language::Es => format!(
                    "{} archivo(s) están presentes en el soporte pero no están referenciados por DICOMDIR.",
                    unreferenced.len()
                ),
            },
            count: Some(unreferenced.len()),
        });
    }
    if unsafe_references > 0 {
        issues.push(Issue {
            code: "dicomdir_unsafe_reference".to_string(),
            severity: "error".to_string(),
            message: match lang {
                Language::En => format!(
                    "{} DICOMDIR reference(s) use an unsafe path and were not followed.",
                    unsafe_references
                ),
                Language::Es => format!(
                    "{} referencia(s) de DICOMDIR usan una ruta insegura y no se siguieron.",
                    unsafe_references
                ),
            },
            count: Some(unsafe_references),
        });
    }
    let report = DicomDirReport {
        present: true,
        count: bases.len(),
        path: if bases.len() == 1 {
            privacy.file(&bases[0].0)
        } else {
            None
        },
        referenced_count: referenced_total,
        present_referenced_count,
        missing_count: missing.len(),
        unreferenced_count: unreferenced.len(),
        missing,
        unreferenced,
    };
    (Some(report), issues, dicomdir_keys)
}

pub(super) fn media_issues(
    media: &MediaInput,
    lang: Language,
    privacy: &Privacy,
) -> (Vec<Issue>, Option<ZipReport>) {
    let mut issues = Vec::new();
    let mut unsafe_entries = Vec::new();
    let mut zip_problems = Vec::new();
    for (index, problem) in media.problems.iter().enumerate() {
        let label = zip_label(lang, index);
        let issue = match &problem.kind {
            MediaProblemKind::SymlinkSkipped => Issue {
                code: "symlink_skipped".to_string(),
                severity: "warning".to_string(),
                message: lang
                    .pick(
                        "Se omitió un enlace simbólico o punto de reanálisis.",
                        "A symbolic link or reparse point was skipped.",
                    )
                    .to_string(),
                count: None,
            },
            MediaProblemKind::NonRegularSkipped => Issue {
                code: "non_regular_skipped".to_string(),
                severity: "warning".to_string(),
                message: lang
                    .pick(
                        "Se omitió un archivo que no es regular.",
                        "A non-regular file was skipped.",
                    )
                    .to_string(),
                count: None,
            },
            MediaProblemKind::UnsafeZipPath => {
                unsafe_entries.push(MediaPathEntry {
                    label: label.clone(),
                    file: problem.path.as_deref().and_then(|path| privacy.file(path)),
                    record_type: None,
                });
                Issue {
                    code: "zip_unsafe_path".to_string(),
                    severity: "error".to_string(),
                    message: lang
                        .pick(
                            "Se bloqueó una entrada ZIP con una ruta insegura; no se permite salir de la carpeta.",
                            "A ZIP entry with an unsafe path was blocked; path traversal is not allowed.",
                        )
                        .to_string(),
                    count: None,
                }
            }
            MediaProblemKind::EncryptedZipEntry => Issue {
                code: "zip_encrypted_entry".to_string(),
                severity: "error".to_string(),
                message: lang
                    .pick(
                        "Una entrada ZIP está cifrada y no se puede comprobar.",
                        "A ZIP entry is encrypted and cannot be checked.",
                    )
                    .to_string(),
                count: None,
            },
            MediaProblemKind::UnsupportedZipMethod(method) => Issue {
                code: "zip_unsupported_compression".to_string(),
                severity: "error".to_string(),
                message: match lang {
                    Language::En => format!("A ZIP entry uses unsupported compression: {method}."),
                    Language::Es => {
                        format!("Una entrada ZIP usa una compresión no compatible: {method}.")
                    }
                },
                count: None,
            },
            MediaProblemKind::UnsupportedZipEntry(message) => Issue {
                code: "zip_unsupported_entry".to_string(),
                severity: "error".to_string(),
                message: match lang {
                    Language::En => format!("A ZIP entry is not supported: {message}."),
                    Language::Es => format!("Una entrada ZIP no es compatible: {message}."),
                },
                count: None,
            },
            MediaProblemKind::TooLargeZipEntry => Issue {
                code: "zip_entry_too_large".to_string(),
                severity: "error".to_string(),
                message: lang
                    .pick(
                        "Una entrada ZIP es demasiado grande para comprobarla de forma segura.",
                        "A ZIP entry is too large to check safely.",
                    )
                    .to_string(),
                count: None,
            },
            MediaProblemKind::CorruptZipEntry => Issue {
                code: "zip_entry_corrupt".to_string(),
                severity: "error".to_string(),
                message: lang
                    .pick(
                        "Una entrada ZIP está corrupta o tiene una cabecera local incoherente.",
                        "A ZIP entry is corrupt or has an inconsistent local header.",
                    )
                    .to_string(),
                count: None,
            },
            MediaProblemKind::ReadProblem => Issue {
                code: "media_read_problem".to_string(),
                severity: "warning".to_string(),
                message: lang
                    .pick(
                        "No se pudo inspeccionar una entrada del soporte y se omitió.",
                        "A media entry could not be inspected and was skipped.",
                    )
                    .to_string(),
                count: None,
            },
        };
        issues.push(issue.clone());
        if matches!(
            problem.kind,
            MediaProblemKind::UnsafeZipPath
                | MediaProblemKind::EncryptedZipEntry
                | MediaProblemKind::UnsupportedZipMethod(_)
                | MediaProblemKind::UnsupportedZipEntry(_)
                | MediaProblemKind::TooLargeZipEntry
                | MediaProblemKind::CorruptZipEntry
        ) {
            zip_problems.push(issue);
        }
    }
    let zip = (media.kind == InputKind::Zip).then(|| ZipReport {
        entry_count: media.zip.as_ref().map_or(0, |zip| zip.entries.len()),
        file_count: media.files.len(),
        unsafe_entries,
        problems: zip_problems,
    });
    (issues, zip)
}
