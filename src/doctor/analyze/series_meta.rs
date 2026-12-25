use std::collections::BTreeSet;

use crate::doctor::Language;
use crate::error::Error;
use crate::volume::Volume;

pub(super) fn spacing_anomalies(volume: &Volume) -> (usize, bool) {
    let nominal = volume.spacing_mm[0];
    if !nominal.is_finite() || nominal <= 0.0 || volume.z_positions_mm.len() < 2 {
        return (0, false);
    }
    let mut missing = 0usize;
    let mut irregular = false;
    for pair in volume.z_positions_mm.windows(2) {
        let gap = pair[1] - pair[0];
        if !gap.is_finite() || gap <= 0.0 {
            irregular = true;
            continue;
        }
        let ratio = gap / nominal;
        let nearest = ratio.round();
        let residual = (gap - nearest * nominal).abs();
        let tolerance = (1e-3 * (nearest * nominal).abs()).max(1e-4);
        if nearest >= 1.0 && residual <= tolerance {
            if nearest >= 2.0 {
                missing += (nearest - 1.0).round() as usize;
            }
        } else {
            irregular = true;
        }
    }
    (missing, irregular)
}

pub(super) fn format_number(value: f64) -> String {
    if value == 0.0 {
        "0".to_string()
    } else {
        let text = format!("{value:.3}");
        let trimmed = text.trim_end_matches('0').trim_end_matches('.');
        trimmed.to_string()
    }
}

pub(super) struct AssemblyProblem {
    pub(super) code: &'static str,
    pub(super) message: String,
    pub(super) duplicate: bool,
    pub(super) irregular: bool,
    pub(super) no_geometry: bool,
}

pub(super) fn classify_assembly_error(err: &Error, lang: Language) -> AssemblyProblem {
    let lower = err.to_string().to_ascii_lowercase();
    if lower.contains("missing pixelspacing")
        || lower.contains("missing imagepositionpatient")
        || lower.contains("missing imageorientationpatient")
        || lower.contains("pixelspacing must contain")
        || lower.contains("pixelspacing is empty")
        || lower.contains("imagepositionpatient is empty")
        || lower.contains("imageorientationpatient is empty")
    {
        return AssemblyProblem {
            code: "no_geometry",
            message: lang
                .pick(
                    "Las imágenes no tienen geometría DICOM (falta posición, orientación o espaciado de píxel), por lo que no se puede montar la serie.",
                    "Images have no DICOM geometry (position, orientation or pixel spacing is missing), so the series cannot be assembled.",
                )
                .to_string(),
            duplicate: false,
            irregular: false,
            no_geometry: true,
        };
    }
    if lower.contains("duplicate slice") {
        return AssemblyProblem {
            code: "duplicate_slices",
            message: lang
                .pick(
                    "Dos o más cortes ocupan la misma posición con contenido distinto, por lo que la serie no se puede montar sin ambigüedad.",
                    "Two or more slices occupy the same position with different content, so the series cannot be assembled without ambiguity.",
                )
                .to_string(),
            duplicate: true,
            irregular: false,
            no_geometry: false,
        };
    }
    if lower.contains("irregular in-plane slice offsets")
        || lower.contains("gantry tilt shear cannot be fitted")
    {
        return AssemblyProblem {
            code: "irregular_spacing",
            message: lang
                .pick(
                    "Las posiciones de los cortes son irregulares y no encajan en una inclinación sencilla, por lo que no se puede montar la serie.",
                    "Slice positions are irregular and do not fit a simple gantry tilt, so the series cannot be assembled.",
                )
                .to_string(),
            duplicate: false,
            irregular: true,
            no_geometry: false,
        };
    }
    if lower.contains("multi-frame") {
        return AssemblyProblem {
            code: "unsupported_multiframe",
            message: lang
                .pick(
                    "Este objeto DICOM multifotograma no se puede usar para montar un volumen 3D.",
                    "This multi-frame DICOM object is not supported for 3D assembly.",
                )
                .to_string(),
            duplicate: false,
            irregular: false,
            no_geometry: false,
        };
    }
    if lower.contains("inconsistent modality") {
        return AssemblyProblem {
            code: "inconsistent_modality",
            message: lang
                .pick(
                    "Los archivos de esta serie no coinciden en la modalidad de imagen.",
                    "The files in this series disagree about the imaging modality.",
                )
                .to_string(),
            duplicate: false,
            irregular: false,
            no_geometry: false,
        };
    }
    if lower.contains("inconsistent dimensions") {
        return AssemblyProblem {
            code: "inconsistent_dimensions",
            message: lang
                .pick(
                    "Los archivos de esta serie tienen tamaños de imagen distintos.",
                    "The files in this series have different image dimensions.",
                )
                .to_string(),
            duplicate: false,
            irregular: false,
            no_geometry: false,
        };
    }
    if lower.contains("orientation") {
        return AssemblyProblem {
            code: "inconsistent_orientation",
            message: lang
                .pick(
                    "Los archivos de esta serie tienen orientaciones distintas.",
                    "The files in this series have different image orientations.",
                )
                .to_string(),
            duplicate: false,
            irregular: false,
            no_geometry: false,
        };
    }
    if lower.contains("spacing") {
        return AssemblyProblem {
            code: "inconsistent_spacing",
            message: lang
                .pick(
                    "Los archivos de esta serie tienen un espaciado de píxel o de corte incoherente.",
                    "The files in this series have inconsistent pixel or slice spacing.",
                )
                .to_string(),
            duplicate: false,
            irregular: false,
            no_geometry: false,
        };
    }
    if lower.contains("memory budget") {
        return AssemblyProblem {
            code: "memory_limit",
            message: lang
                .pick(
                    "La serie es demasiado grande para el límite de memoria configurado.",
                    "The series is too large for the configured memory limit.",
                )
                .to_string(),
            duplicate: false,
            irregular: false,
            no_geometry: false,
        };
    }
    AssemblyProblem {
        code: "series_unusable",
        message: lang
            .pick(
                "No se pudo montar la serie porque su geometría o sus metadatos no son coherentes.",
                "The series files could not be assembled because their geometry or metadata is inconsistent.",
            )
            .to_string(),
        duplicate: false,
        irregular: false,
        no_geometry: false,
    }
}

pub(super) fn identity_field_label(lang: Language, field: &str) -> &'static str {
    match (field, lang) {
        ("patient_name", Language::En) => "patient name",
        ("patient_name", Language::Es) => "nombre del paciente",
        ("patient_id", Language::En) => "patient ID",
        ("patient_id", Language::Es) => "ID de paciente",
        ("patient_birth_date", Language::En) => "date of birth",
        ("patient_birth_date", Language::Es) => "fecha de nacimiento",
        ("accession_number", Language::En) => "accession number",
        ("accession_number", Language::Es) => "número de acceso",
        (_, Language::En) => "identification field",
        (_, Language::Es) => "campo de identificación",
    }
}

pub(super) fn series_role(
    raw_description: Option<&str>,
    image_types: &BTreeSet<String>,
    usable: bool,
    color: bool,
    geometry_available: bool,
    image_count: usize,
) -> &'static str {
    if !usable {
        return "unusable";
    }
    let desc = raw_description.unwrap_or("").to_ascii_lowercase();
    let localizer = image_types.iter().any(|token| {
        token.contains("LOCALIZER")
            || matches!(
                token.as_str(),
                "SCOUT" | "TOP" | "TOPOGRAM" | "SURVIEW" | "SCANOGRAM"
            )
    }) || ["localizer", "scout", "topogram", "surview", "scanogram"]
        .iter()
        .any(|word| desc.contains(word));
    if localizer {
        return "localizer";
    }
    let derived = image_types
        .iter()
        .any(|token| token == "DERIVED" || token.contains("DERIVED"))
        || [
            "derived",
            "reformat",
            "reconstructed",
            "subtraction",
            "fusion",
            "mip",
            "mpr",
        ]
        .iter()
        .any(|word| desc.contains(word));
    if derived {
        return "derived";
    }
    if color || !geometry_available {
        return "color";
    }
    if image_count <= 1 {
        return "single_image";
    }
    "primary_volume"
}
