//! Checks of the copy as a whole: ZIP entries, links and the disc's index.

use std::collections::{BTreeMap, BTreeSet};

use crate::dicom::parse_dicomdir;
use crate::doctor::media::{InputKind, MediaInput, MediaProblemKind};
use crate::doctor::text::sentence;
use crate::doctor::zip::{MAX_DICOM_FILE_BYTES, ZipEntryProblem};
use crate::doctor::{
    DicomDirReport, Issue, Language, MediaPathEntry, Privacy, Severity, ZipReport,
};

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
    label: &str,
) -> Vec<MediaPathEntry> {
    paths
        .enumerate()
        .map(|(index, path)| MediaPathEntry {
            label: format!("{label} {}", index + 1),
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
            .read_full(file, MAX_DICOM_FILE_BYTES)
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
    let mut push = |code: &'static str, severity, n: usize, es, en| {
        if n > 0 {
            issues.push(Issue::counted(code, severity, n, sentence(lang, n, es, en)));
        }
    };
    push(
        "dicomdir_corrupt",
        Severity::Defect,
        damaged,
        (
            "El índice del disco (DICOMDIR) está dañado; algunos visores no abrirán el disco.",
            "{} índices del disco (DICOMDIR) están dañados; algunos visores no abrirán el disco.",
        ),
        (
            "The disc index (DICOMDIR) is corrupt; some viewers will not open the disc.",
            "{} disc indexes (DICOMDIR) are corrupt; some viewers will not open the disc.",
        ),
    );
    push(
        "dicomdir_missing_files",
        Severity::Defect,
        missing.len(),
        (
            "Falta 1 archivo que el índice del disco (DICOMDIR) nombra.",
            "Faltan {} archivos que el índice del disco (DICOMDIR) nombra.",
        ),
        (
            "1 file named by the disc index (DICOMDIR) is missing.",
            "{} files named by the disc index (DICOMDIR) are missing.",
        ),
    );
    push(
        "dicomdir_unreferenced_files",
        Severity::Notice,
        unreferenced.len(),
        (
            "1 imagen está en la copia pero no en el índice del disco (DICOMDIR); algunos visores no la mostrarán.",
            "{} imágenes están en la copia pero no en el índice del disco (DICOMDIR); algunos visores no las mostrarán.",
        ),
        (
            "1 image is in the copy but not in the disc index (DICOMDIR); some viewers will not show it.",
            "{} images are in the copy but not in the disc index (DICOMDIR); some viewers will not show them.",
        ),
    );
    push(
        "dicomdir_unsafe_reference",
        Severity::Notice,
        outside,
        (
            "El índice del disco (DICOMDIR) nombra 1 archivo fuera del disco; no se ha abierto.",
            "El índice del disco (DICOMDIR) nombra {} archivos fuera del disco; no se han abierto.",
        ),
        (
            "The disc index (DICOMDIR) names 1 file outside the disc; it was not opened.",
            "The disc index (DICOMDIR) names {} files outside the disc; they were not opened.",
        ),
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
        missing: path_entries(
            missing.iter(),
            privacy,
            lang.pick("archivo que falta", "missing file"),
        ),
        unreferenced: path_entries(
            unreferenced.iter(),
            privacy,
            lang.pick("imagen no listada", "unlisted image"),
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
    let mut general = Vec::new();
    let mut zip_issues = Vec::new();
    let n = count(&MediaProblemKind::LinkSkipped);
    if n > 0 {
        general.push(Issue::counted(
            "link_skipped",
            Severity::Notice,
            n,
            sentence(
                lang,
                n,
                (
                    "Hay 1 enlace a otra carpeta; no se ha seguido.",
                    "Hay {} enlaces a otras carpetas; no se han seguido.",
                ),
                (
                    "There is 1 link to another folder; it was not followed.",
                    "There are {} links to other folders; they were not followed.",
                ),
            ),
        ));
    }
    let n = count(&MediaProblemKind::ReadProblem);
    if n > 0 {
        general.push(Issue::counted(
            "media_read_problem",
            Severity::Defect,
            n,
            sentence(
                lang,
                n,
                (
                    "1 carpeta o archivo no se puede leer.",
                    "{} carpetas o archivos no se pueden leer.",
                ),
                (
                    "1 folder or file cannot be read.",
                    "{} folders or files cannot be read.",
                ),
            ),
        ));
    }
    if count(&MediaProblemKind::ZipCountMismatch) > 0 {
        zip_issues.push(Issue::new(
            "zip_count_mismatch",
            Severity::Defect,
            lang.pick(
                "El ZIP dice contener un número de archivos distinto del que tiene. Puede estar incompleto; vuelva a descargarlo.",
                "The ZIP claims a different number of files than it has. It may be incomplete; download it again.",
            )
            .to_string(),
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
    let entries = |matching: &dyn Fn(&ZipEntryProblem) -> bool| {
        entry_problems
            .iter()
            .filter(|problem| matching(problem))
            .count()
    };
    let mut push = |code: &'static str, severity, n: usize, es, en| {
        if n > 0 {
            zip_issues.push(Issue::counted(code, severity, n, sentence(lang, n, es, en)));
        }
    };
    push(
        "zip_encrypted_entry",
        Severity::Notice,
        entries(&|problem| *problem == ZipEntryProblem::Encrypted),
        (
            "1 archivo del ZIP tiene contraseña. Descomprímalo con ella y arrastre la carpeta.",
            "{} archivos del ZIP tienen contraseña. Descomprímalo con ella y arrastre la carpeta.",
        ),
        (
            "1 file in the ZIP has a password. Extract it with the password and drop the folder.",
            "{} files in the ZIP have a password. Extract it with the password and drop the folder.",
        ),
    );
    push(
        "zip_entry_corrupt",
        Severity::Defect,
        entries(&|problem| *problem == ZipEntryProblem::Corrupt),
        (
            "1 archivo del ZIP está dañado. Vuelva a descargar el ZIP.",
            "{} archivos del ZIP están dañados. Vuelva a descargar el ZIP.",
        ),
        (
            "1 file in the ZIP is corrupt. Download the ZIP again.",
            "{} files in the ZIP are corrupt. Download the ZIP again.",
        ),
    );
    push(
        "zip_entry_too_large",
        Severity::Notice,
        entries(&|problem| *problem == ZipEntryProblem::TooLarge),
        (
            "1 archivo del ZIP es demasiado grande para comprobarlo.",
            "{} archivos del ZIP son demasiado grandes para comprobarlos.",
        ),
        (
            "1 file in the ZIP is too large to check.",
            "{} files in the ZIP are too large to check.",
        ),
    );
    push(
        "zip_unsafe_path",
        Severity::Notice,
        entries(&|problem| *problem == ZipEntryProblem::UnsafePath),
        (
            "1 archivo del ZIP apunta fuera de su carpeta; no se ha abierto.",
            "{} archivos del ZIP apuntan fuera de su carpeta; no se han abierto.",
        ),
        (
            "1 file in the ZIP points outside its folder; it was not opened.",
            "{} files in the ZIP point outside their folder; they were not opened.",
        ),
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
            match lang {
                Language::Es => format!(
                    "El ZIP usa una compresión que voxel no sabe leer ({method}). Descomprímalo y arrastre la carpeta."
                ),
                Language::En => format!(
                    "The ZIP uses a compression voxel cannot read ({method}). Extract it and drop the folder."
                ),
            },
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
        unsafe_entries: path_entries(unsafe_paths, privacy, lang.pick("archivo", "file")),
        problems: zip_issues.clone(),
    });
    general.extend(zip_issues);
    (general, zip)
}
