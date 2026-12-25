use std::collections::BTreeSet;

use crate::dicom::{DicomSummary, TransferSyntax};
use crate::doctor::media::ReadError;
use crate::doctor::{FileIssue, Issue, Language, Privacy};
use crate::error::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FailKind {
    Truncated,
    Corrupt,
    NoGeometry,
    UnsupportedCompression,
    Unsupported,
    NonImage,
    TooLarge,
    Unreadable,
}

#[derive(Debug, Clone)]
pub(super) struct FailedRecord {
    pub(super) summary: DicomSummary,
    pub(super) kind: FailKind,
    pub(super) compression: Option<String>,
    pub(super) image_like: bool,
    pub(super) issue: FileIssue,
}

fn file_label(lang: Language, index: usize) -> String {
    match lang {
        Language::En => format!("file {}", index + 1),
        Language::Es => format!("archivo {}", index + 1),
    }
}

pub(super) fn non_dicom_label(lang: Language, index: usize) -> String {
    match lang {
        Language::En => format!("non-DICOM file {}", index + 1),
        Language::Es => format!("archivo no DICOM {}", index + 1),
    }
}

pub(super) fn reference_label(lang: Language, index: usize) -> String {
    match lang {
        Language::En => format!("DICOMDIR reference {}", index + 1),
        Language::Es => format!("referencia de DICOMDIR {}", index + 1),
    }
}

pub(super) fn unreferenced_label(lang: Language, index: usize) -> String {
    match lang {
        Language::En => format!("unreferenced file {}", index + 1),
        Language::Es => format!("archivo no referenciado {}", index + 1),
    }
}

pub(super) fn zip_label(lang: Language, index: usize) -> String {
    match lang {
        Language::En => format!("ZIP entry {}", index + 1),
        Language::Es => format!("entrada ZIP {}", index + 1),
    }
}

fn compression_name_for_uid(uid: &str, lang: Language) -> Option<&'static str> {
    Some(match (uid, lang) {
        ("1.2.840.10008.1.2.1.99", _) => "DEFLATE",
        ("1.2.840.10008.1.2.1.98", Language::Es) => "sin compresión encapsulada",
        ("1.2.840.10008.1.2.1.98", Language::En) => "Encapsulated Uncompressed",
        ("1.2.840.10008.1.2.5", Language::Es) => "RLE sin pérdida",
        ("1.2.840.10008.1.2.5", Language::En) => "RLE Lossless",
        ("1.2.840.10008.1.2.4.50", Language::Es) => "JPEG básico",
        ("1.2.840.10008.1.2.4.50", Language::En) => "JPEG Baseline",
        ("1.2.840.10008.1.2.4.51", Language::Es) => "JPEG extendido secuencial",
        ("1.2.840.10008.1.2.4.51", Language::En) => "JPEG Extended Sequential",
        (
            "1.2.840.10008.1.2.4.52" | "1.2.840.10008.1.2.4.53" | "1.2.840.10008.1.2.4.55",
            Language::Es,
        ) => "JPEG sin pérdida",
        (
            "1.2.840.10008.1.2.4.52" | "1.2.840.10008.1.2.4.53" | "1.2.840.10008.1.2.4.55",
            Language::En,
        ) => "JPEG Lossless",
        ("1.2.840.10008.1.2.4.57", Language::Es) => "JPEG sin pérdida proceso 14",
        ("1.2.840.10008.1.2.4.57", Language::En) => "JPEG Lossless Process 14",
        ("1.2.840.10008.1.2.4.70", Language::Es) => "JPEG sin pérdida SV1",
        ("1.2.840.10008.1.2.4.70", Language::En) => "JPEG Lossless SV1",
        ("1.2.840.10008.1.2.4.80", Language::Es) => "JPEG-LS sin pérdida",
        ("1.2.840.10008.1.2.4.80", Language::En) => "JPEG-LS Lossless",
        ("1.2.840.10008.1.2.4.81", Language::Es) => "JPEG-LS casi sin pérdida",
        ("1.2.840.10008.1.2.4.81", Language::En) => "JPEG-LS Near-Lossless",
        ("1.2.840.10008.1.2.4.90", Language::Es) => "JPEG 2000 sin pérdida",
        ("1.2.840.10008.1.2.4.90", Language::En) => "JPEG 2000 Lossless",
        ("1.2.840.10008.1.2.4.91", _) => "JPEG 2000",
        ("1.2.840.10008.1.2.4.92", Language::Es) => "JPEG 2000 Parte 2",
        ("1.2.840.10008.1.2.4.92", Language::En) => "JPEG 2000 Part 2",
        ("1.2.840.10008.1.2.4.93", Language::Es) => "JPIP referenciado",
        ("1.2.840.10008.1.2.4.93", Language::En) => "JPIP Referenced",
        ("1.2.840.10008.1.2.4.94", Language::Es) => "JPIP referenciado con DEFLATE",
        ("1.2.840.10008.1.2.4.94", Language::En) => "JPIP Referenced Deflate",
        ("1.2.840.10008.1.2.4.100", Language::Es) => "MPEG2 perfil principal / nivel principal",
        ("1.2.840.10008.1.2.4.100", Language::En) => "MPEG2 Main Profile / Main Level",
        ("1.2.840.10008.1.2.4.101", Language::Es) => "MPEG2 perfil principal / nivel alto",
        ("1.2.840.10008.1.2.4.101", Language::En) => "MPEG2 Main Profile / High Level",
        ("1.2.840.10008.1.2.4.102", Language::Es) => "MPEG-4 AVC/H.264 perfil alto / nivel 4.1",
        ("1.2.840.10008.1.2.4.102", Language::En) => "MPEG-4 AVC/H.264 High Profile / Level 4.1",
        ("1.2.840.10008.1.2.4.103", Language::Es) => {
            "MPEG-4 AVC/H.264 perfil alto compatible con BD / nivel 4.1"
        }
        ("1.2.840.10008.1.2.4.103", Language::En) => {
            "MPEG-4 AVC/H.264 BD-compatible High Profile / Level 4.1"
        }
        ("1.2.840.10008.1.2.4.104", Language::Es) => {
            "MPEG-4 AVC/H.264 perfil alto / nivel 4.2 para vídeo 2D"
        }
        ("1.2.840.10008.1.2.4.104", Language::En) => {
            "MPEG-4 AVC/H.264 High Profile / Level 4.2 For 2D Video"
        }
        ("1.2.840.10008.1.2.4.105", Language::Es) => {
            "MPEG-4 AVC/H.264 perfil alto / nivel 4.2 para vídeo 3D"
        }
        ("1.2.840.10008.1.2.4.105", Language::En) => {
            "MPEG-4 AVC/H.264 High Profile / Level 4.2 For 3D Video"
        }
        ("1.2.840.10008.1.2.4.106", Language::Es) => {
            "MPEG-4 AVC/H.264 perfil alto estéreo / nivel 4.2"
        }
        ("1.2.840.10008.1.2.4.106", Language::En) => {
            "MPEG-4 AVC/H.264 Stereo High Profile / Level 4.2"
        }
        ("1.2.840.10008.1.2.4.107", Language::Es) => "HEVC/H.265 perfil principal / nivel 5.1",
        ("1.2.840.10008.1.2.4.107", Language::En) => "HEVC/H.265 Main Profile / Level 5.1",
        ("1.2.840.10008.1.2.4.108", Language::Es) => {
            "HEVC/H.265 perfil principal 10 bits / nivel 5.1"
        }
        ("1.2.840.10008.1.2.4.108", Language::En) => "HEVC/H.265 Main 10 Profile / Level 5.1",
        ("1.2.840.10008.1.2.4.201", Language::Es) => "JPEG 2000 de alto rendimiento sin pérdida",
        ("1.2.840.10008.1.2.4.201", Language::En) => "High-Throughput JPEG 2000 Lossless",
        ("1.2.840.10008.1.2.4.202", Language::Es) => "JPEG 2000 de alto rendimiento con RPCL",
        ("1.2.840.10008.1.2.4.202", Language::En) => "High-Throughput JPEG 2000 with RPCL",
        ("1.2.840.10008.1.2.4.203", Language::Es) => "JPEG 2000 de alto rendimiento",
        ("1.2.840.10008.1.2.4.203", Language::En) => "High-Throughput JPEG 2000",
        _ => return None,
    })
}

fn is_truncated_message(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    [
        "truncated",
        "unexpected end",
        "end of file",
        "outside the input",
        "incomplete",
        "unterminated",
        "missing sequence delimitation",
        "missing item delimitation",
        "exceeds end",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn is_no_geometry_message(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("missing pixelspacing")
        || lower.contains("missing imagepositionpatient")
        || lower.contains("missing imageorientationpatient")
        || lower.contains("pixelspacing must contain")
        || lower.contains("pixelspacing is empty")
        || lower.contains("imagepositionpatient is empty")
        || lower.contains("imageorientationpatient is empty")
}

pub(super) fn classify_failure(
    file_index: usize,
    file_key: &str,
    err: &Error,
    summary: &DicomSummary,
    lang: Language,
    privacy: &Privacy,
) -> FailedRecord {
    let label = file_label(lang, file_index);
    let n = file_index + 1;
    let ts_uid = summary.transfer_syntax_uid.as_deref();
    let compression = ts_uid
        .and_then(|uid| compression_name_for_uid(uid, lang))
        .map(ToOwned::to_owned);
    let mut record_compression = compression.clone();
    let (kind, image_like, message) = match err {
        Error::NotImage(_) => {
            let message = match lang {
                Language::En => format!(
                    "File {n} is a DICOM object that is not an image (for example a report or presentation state)."
                ),
                Language::Es => format!(
                    "El archivo {n} es un objeto DICOM que no es una imagen (por ejemplo un informe o una presentación)."
                ),
            };
            (FailKind::NonImage, false, message)
        }
        Error::Unsupported(raw) => {
            let lower = raw.to_ascii_lowercase();
            let unsupported_ts = lower.contains("unsupported transfer syntax")
                || ts_uid.is_some_and(|uid| TransferSyntax::from_uid(uid).is_err());
            if unsupported_ts {
                let name = compression.clone().unwrap_or_else(|| match ts_uid {
                    Some(uid) if privacy.show_free_text || crate::mcp::privacy_valid_uid(uid) => {
                        format!("unsupported compression ({uid})")
                    }
                    _ => "unsupported compression".to_string(),
                });
                record_compression = Some(name.clone());
                let message = match lang {
                    Language::En => format!("File {n} uses unsupported compression: {name}."),
                    Language::Es => {
                        format!("El archivo {n} usa una compresión no compatible: {name}.")
                    }
                };
                (FailKind::UnsupportedCompression, true, message)
            } else {
                let compression_suffix = compression
                    .as_deref()
                    .map(|name| format!(" ({name})"))
                    .unwrap_or_default();
                let message = match lang {
                    Language::En => format!(
                        "File {n} uses a DICOM feature unsupported by this checker{compression_suffix}."
                    ),
                    Language::Es => format!(
                        "El archivo {n} usa una función DICOM no compatible con este comprobador{compression_suffix}."
                    ),
                };
                (FailKind::Unsupported, true, message)
            }
        }
        Error::Parse(raw) if is_no_geometry_message(raw) => {
            let message = match lang {
                Language::En => format!(
                    "File {n} has images without DICOM geometry (position, orientation or pixel spacing is missing)."
                ),
                Language::Es => format!(
                    "El archivo {n} tiene imágenes sin geometría DICOM (falta posición, orientación o espaciado de píxel)."
                ),
            };
            (FailKind::NoGeometry, true, message)
        }
        Error::Parse(raw) if is_truncated_message(raw) => {
            let message = match lang {
                Language::En => format!("File {n} is truncated or incomplete."),
                Language::Es => format!("El archivo {n} está truncado o incompleto."),
            };
            (FailKind::Truncated, true, message)
        }
        _ => {
            let compression_suffix = compression
                .as_deref()
                .map(|name| format!(" ({name})"))
                .unwrap_or_default();
            let message = match lang {
                Language::En => format!(
                    "File {n} is corrupt or could not be read completely{compression_suffix}."
                ),
                Language::Es => format!(
                    "El archivo {n} está corrupto o no se pudo leer por completo{compression_suffix}."
                ),
            };
            (FailKind::Corrupt, true, message)
        }
    };
    let kind_name = match kind {
        FailKind::Truncated => "truncated",
        FailKind::Corrupt => "corrupt",
        FailKind::NoGeometry => "no_geometry",
        FailKind::UnsupportedCompression => "unsupported_compression",
        FailKind::Unsupported => "unsupported",
        FailKind::NonImage => "non_image",
        FailKind::TooLarge => "too_large",
        FailKind::Unreadable => "unreadable",
    };
    FailedRecord {
        summary: summary.clone(),
        kind,
        compression: record_compression.clone(),
        image_like,
        issue: FileIssue {
            label,
            file: privacy.file(file_key),
            kind: kind_name.to_string(),
            message,
            compression: record_compression,
        },
    }
}

pub(super) fn failure_from_read_error(
    file_index: usize,
    file_key: &str,
    error: &ReadError,
    image_like: bool,
    lang: Language,
    privacy: &Privacy,
) -> FailedRecord {
    let label = file_label(lang, file_index);
    let n = file_index + 1;
    let (kind, kind_name, message) = match error {
        ReadError::TooLarge => (
            FailKind::TooLarge,
            "too_large",
            match lang {
                Language::En => format!("File {n} is too large to check safely."),
                Language::Es => {
                    format!("El archivo {n} es demasiado grande para comprobarlo de forma segura.")
                }
            },
        ),
        ReadError::Unsupported => (
            FailKind::UnsupportedCompression,
            "unsupported_compression",
            match lang {
                Language::En => format!("File {n} uses an unsupported archive compression method."),
                Language::Es => {
                    format!("El archivo {n} usa un método de compresión de archivo no compatible.")
                }
            },
        ),
        ReadError::Io => (
            FailKind::Unreadable,
            "unreadable",
            match lang {
                Language::En => format!("File {n} could not be read."),
                Language::Es => format!("No se pudo leer el archivo {n}."),
            },
        ),
        ReadError::Parse => (
            FailKind::Corrupt,
            "corrupt",
            match lang {
                Language::En => format!("File {n} is corrupt or could not be decompressed."),
                Language::Es => format!("El archivo {n} está corrupto o no se pudo descomprimir."),
            },
        ),
    };
    FailedRecord {
        summary: DicomSummary::default(),
        kind,
        compression: None,
        image_like,
        issue: FileIssue {
            label,
            file: privacy.file(file_key),
            kind: kind_name.to_string(),
            message,
            compression: None,
        },
    }
}

pub(super) fn non_dicom_category(key: &str, prefix: &[u8]) -> &'static str {
    let lower = key.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let ext = name.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    if name == "autorun.inf" || ext == "inf" {
        return "autorun";
    }
    if ext == "pdf" || prefix.starts_with(b"%PDF-") {
        return "pdf";
    }
    if ext == "jpg" || ext == "jpeg" || prefix.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return "jpeg";
    }
    let executable_exts = [
        "exe", "msi", "bat", "cmd", "com", "scr", "app", "dmg", "sh", "run", "bin", "dll", "so",
        "jar",
    ];
    if executable_exts.contains(&ext) || prefix.starts_with(b"MZ") || prefix.starts_with(b"\x7FELF")
    {
        return "viewer_executable";
    }
    if ext == "zip" || prefix.starts_with(b"PK\x03\x04") {
        return "archive";
    }
    if matches!(
        ext,
        "txt" | "md" | "nfo" | "rst" | "log" | "html" | "htm" | "xml" | "csv" | "json"
    ) {
        return "text";
    }
    if prefix.is_empty() {
        return "empty";
    }
    if prefix.len() < 132 {
        return "truncated";
    }
    if prefix.iter().all(|&byte| byte == 0) {
        return "zeroed";
    }
    "unrecognized"
}

pub(super) fn is_suspicious_category(category: &str) -> bool {
    matches!(
        category,
        "archive" | "empty" | "truncated" | "zeroed" | "unrecognized"
    )
}

pub(super) fn is_auxiliary_media_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let ext = name.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    if name == "autorun.inf" || ext == "inf" {
        return true;
    }
    matches!(
        ext,
        "pdf"
            | "jpg"
            | "jpeg"
            | "txt"
            | "md"
            | "nfo"
            | "rst"
            | "log"
            | "html"
            | "htm"
            | "xml"
            | "csv"
            | "json"
            | "exe"
            | "msi"
            | "bat"
            | "cmd"
            | "com"
            | "scr"
            | "app"
            | "dmg"
            | "sh"
            | "run"
            | "bin"
            | "dll"
            | "so"
            | "jar"
    )
}

pub(super) fn non_dicom_message(category: &str, lang: Language) -> String {
    match (category, lang) {
        ("autorun", Language::En) => {
            "Startup information file found (normal media content, not a DICOM image)."
                .to_string()
        }
        ("autorun", Language::Es) => {
            "Se encontró un archivo de inicio automático (contenido normal del soporte, no es una imagen DICOM)."
                .to_string()
        }
        ("text", Language::En) => {
            "Text or readme file found (normal media content, not a DICOM image).".to_string()
        }
        ("text", Language::Es) => {
            "Se encontró un archivo de texto o léame (contenido normal del soporte, no es una imagen DICOM)."
                .to_string()
        }
        ("archive", Language::En) => {
            "Archive or ZIP file found inside the media (its contents were not checked)."
                .to_string()
        }
        ("archive", Language::Es) => {
            "Se encontró un archivo comprimido o ZIP dentro del soporte (no se comprobó su contenido)."
                .to_string()
        }
        ("empty", Language::En) => {
            "Empty file found (not a valid DICOM image).".to_string()
        }
        ("empty", Language::Es) => {
            "Se encontró un archivo vacío (no es una imagen DICOM válida).".to_string()
        }
        ("truncated", Language::En) => {
            "Truncated or incomplete file found (not a valid DICOM image).".to_string()
        }
        ("truncated", Language::Es) => {
            "Se encontró un archivo truncado o incompleto (no es una imagen DICOM válida)."
                .to_string()
        }
        ("zeroed", Language::En) => {
            "Blank or zero-filled file found (not a valid DICOM image).".to_string()
        }
        ("zeroed", Language::Es) => {
            "Se encontró un archivo en blanco o relleno con ceros (no es una imagen DICOM válida)."
                .to_string()
        }
        ("unrecognized", Language::En) => {
            "Unrecognized file found (not a valid DICOM image or known media content)."
                .to_string()
        }
        ("unrecognized", Language::Es) => {
            "Se encontró un archivo no reconocido (no es una imagen DICOM válida ni contenido habitual del soporte)."
                .to_string()
        }
        ("viewer_executable", Language::En) => {
            "Viewer or executable file found (not a DICOM image).".to_string()
        }
        ("viewer_executable", Language::Es) => {
            "Se encontró un visor o ejecutable (no es una imagen DICOM).".to_string()
        }
        ("pdf", Language::En) => "PDF document found (not a DICOM image).".to_string(),
        ("pdf", Language::Es) => {
            "Se encontró un documento PDF (no es una imagen DICOM).".to_string()
        }
        ("jpeg", Language::En) => "JPEG image found (not a DICOM image).".to_string(),
        ("jpeg", Language::Es) => {
            "Se encontró una imagen JPEG (no es una imagen DICOM).".to_string()
        }
        (_, Language::En) => "Other non-DICOM file found.".to_string(),
        (_, Language::Es) => "Se encontró otro archivo que no es DICOM.".to_string(),
    }
}
pub(super) fn add_common_failure_issues(
    failed: &[FailedRecord],
    lang: Language,
    issues: &mut Vec<Issue>,
    truncated_or_corrupt: &mut usize,
    images_without_geometry: &mut usize,
    unsupported_compression: &mut Vec<String>,
) {
    let mut truncated = 0usize;
    let mut no_geometry = 0usize;
    let mut unsupported_count = 0usize;
    let mut non_image_count = 0usize;
    let mut too_large = 0usize;
    let mut unreadable = 0usize;
    let mut names = BTreeSet::new();
    for failed in failed {
        match failed.kind {
            FailKind::Truncated | FailKind::Corrupt => truncated += 1,
            FailKind::NoGeometry => no_geometry += 1,
            FailKind::UnsupportedCompression => {
                unsupported_count += 1;
                if let Some(name) = &failed.compression {
                    names.insert(name.clone());
                } else {
                    names.insert(
                        lang.pick("compresión no compatible", "unsupported compression")
                            .to_string(),
                    );
                }
            }
            FailKind::Unsupported => unsupported_count += 1,
            FailKind::NonImage => non_image_count += 1,
            FailKind::TooLarge => too_large += 1,
            FailKind::Unreadable => unreadable += 1,
        }
    }
    *truncated_or_corrupt += truncated;
    *images_without_geometry += no_geometry;
    for name in &names {
        if !unsupported_compression.contains(name) {
            unsupported_compression.push(name.clone());
        }
    }
    if truncated > 0 {
        issues.push(Issue {
            code: "truncated_or_corrupt_files".to_string(),
            severity: "error".to_string(),
            message: match lang {
                Language::En => {
                    format!("{truncated} file(s) in this series are truncated or corrupt.")
                }
                Language::Es => {
                    format!("{truncated} archivo(s) de esta serie están truncados o corruptos.")
                }
            },
            count: Some(truncated),
        });
    }
    if no_geometry > 0 {
        issues.push(Issue {
            code: "no_geometry".to_string(),
            severity: "error".to_string(),
            message: match lang {
                Language::En => {
                    format!("{no_geometry} image file(s) in this series have no DICOM geometry.")
                }
                Language::Es => format!(
                    "{no_geometry} archivo(s) de imagen de esta serie no tienen geometría DICOM."
                ),
            },
            count: Some(no_geometry),
        });
    }
    for name in &names {
        issues.push(Issue {
            code: "unsupported_compression".to_string(),
            severity: "error".to_string(),
            message: match lang {
                Language::En => format!("Unsupported compression: {name}."),
                Language::Es => format!("Compresión no compatible: {name}."),
            },
            count: Some(1),
        });
    }
    let unsupported_other = unsupported_count.saturating_sub(
        failed
            .iter()
            .filter(|f| f.kind == FailKind::UnsupportedCompression)
            .count(),
    );
    if unsupported_other > 0 {
        issues.push(Issue {
            code: "unsupported_feature".to_string(),
            severity: "error".to_string(),
            message: match lang {
                Language::En => format!(
                    "{unsupported_other} file(s) in this series use an unsupported DICOM feature."
                ),
                Language::Es => format!(
                    "{unsupported_other} archivo(s) de esta serie usan una función DICOM no compatible."
                ),
            },
            count: Some(unsupported_other),
        });
    }
    if non_image_count > 0 {
        issues.push(Issue {
            code: "non_image_object".to_string(),
            severity: "warning".to_string(),
            message: match lang {
                Language::En => {
                    format!("{non_image_count} non-image DICOM object(s) found in this series.")
                }
                Language::Es => format!(
                    "{non_image_count} objeto(s) DICOM que no son imagen encontrados en esta serie."
                ),
            },
            count: Some(non_image_count),
        });
    }
    if too_large > 0 {
        issues.push(Issue {
            code: "file_too_large".to_string(),
            severity: "error".to_string(),
            message: match lang {
                Language::En => format!("{too_large} file(s) are too large to check safely."),
                Language::Es => format!(
                    "{too_large} archivo(s) son demasiado grandes para comprobarlos de forma segura."
                ),
            },
            count: Some(too_large),
        });
    }
    if unreadable > 0 {
        issues.push(Issue {
            code: "file_unreadable".to_string(),
            severity: "error".to_string(),
            message: match lang {
                Language::En => format!("{unreadable} file(s) could not be read."),
                Language::Es => format!("No se pudo leer {unreadable} archivo(s)."),
            },
            count: Some(unreadable),
        });
    }
}
