use crate::doctor::Language;

pub(super) fn modality_name(lang: Language, raw: &str) -> String {
    let code = raw.trim().to_ascii_uppercase();
    match (code.as_str(), lang) {
        ("CT", Language::Es) => "TAC",
        ("CT", Language::En) => "CT",
        ("MR", Language::Es) => "RM",
        ("MR", Language::En) => "MRI",
        ("US", Language::Es) => "Ecografía",
        ("US", Language::En) => "Ultrasound",
        ("PT", _) => "PET",
        ("NM", Language::Es) => "Gammagrafía",
        ("NM", Language::En) => "Nuclear medicine scan",
        ("CR" | "DX", Language::Es) => "Radiografía",
        ("CR" | "DX", Language::En) => "X-ray",
        ("MG", Language::Es) => "Mamografía",
        ("MG", Language::En) => "Mammogram",
        ("XA" | "RF", Language::Es) => "Fluoroscopia",
        ("XA" | "RF", Language::En) => "Fluoroscopy",
        ("SC", Language::Es) => "Captura secundaria",
        ("SC", Language::En) => "Secondary capture",
        (_, Language::Es) => "Imagen médica",
        (_, Language::En) => "Medical image",
    }
    .to_string()
}

fn body_part_name(lang: Language, raw: &str) -> Option<&'static str> {
    let code = raw.trim().to_ascii_uppercase();
    Some(match (code.as_str(), lang) {
        ("ABDOMEN", Language::Es) => "abdomen",
        ("ABDOMEN", Language::En) => "abdomen",
        ("ABDOMENPELVIS", Language::Es) => "abdomen y pelvis",
        ("ABDOMENPELVIS", Language::En) => "abdomen and pelvis",
        ("ANKLE", Language::Es) => "tobillo",
        ("ANKLE", Language::En) => "ankle",
        ("ARM", Language::Es) => "brazo",
        ("ARM", Language::En) => "arm",
        ("BLADDER", Language::Es) => "vejiga",
        ("BLADDER", Language::En) => "bladder",
        ("BRAIN", Language::Es) => "cerebro",
        ("BRAIN", Language::En) => "brain",
        ("BREAST", Language::Es) => "mama",
        ("BREAST", Language::En) => "breast",
        ("CHEST", Language::Es) => "tórax",
        ("CHEST", Language::En) => "chest",
        ("CSPINE", Language::Es) => "columna cervical",
        ("CSPINE", Language::En) => "cervical spine",
        ("ELBOW", Language::Es) => "codo",
        ("ELBOW", Language::En) => "elbow",
        ("FEMUR", Language::Es) => "fémur",
        ("FEMUR", Language::En) => "femur",
        ("FOOT", Language::Es) => "pie",
        ("FOOT", Language::En) => "foot",
        ("HAND", Language::Es) => "mano",
        ("HAND", Language::En) => "hand",
        ("HEAD", Language::Es) => "cabeza",
        ("HEAD", Language::En) => "head",
        ("HEADNECK", Language::Es) => "cabeza y cuello",
        ("HEADNECK", Language::En) => "head and neck",
        ("HEART", Language::Es) => "corazón",
        ("HEART", Language::En) => "heart",
        ("HIP", Language::Es) => "cadera",
        ("HIP", Language::En) => "hip",
        ("KIDNEY", Language::Es) => "riñón",
        ("KIDNEY", Language::En) => "kidney",
        ("KNEE", Language::Es) => "rodilla",
        ("KNEE", Language::En) => "knee",
        ("LIVER", Language::Es) => "hígado",
        ("LIVER", Language::En) => "liver",
        ("LSPINE", Language::Es) => "columna lumbar",
        ("LSPINE", Language::En) => "lumbar spine",
        ("LUNG", Language::Es) => "pulmón",
        ("LUNG", Language::En) => "lung",
        ("NECK", Language::Es) => "cuello",
        ("NECK", Language::En) => "neck",
        ("PELVIS", Language::Es) => "pelvis",
        ("PELVIS", Language::En) => "pelvis",
        ("PROSTATE", Language::Es) => "próstata",
        ("PROSTATE", Language::En) => "prostate",
        ("SACRUM", Language::Es) => "sacro",
        ("SACRUM", Language::En) => "sacrum",
        ("SHOULDER", Language::Es) => "hombro",
        ("SHOULDER", Language::En) => "shoulder",
        ("SPINE", Language::Es) => "columna",
        ("SPINE", Language::En) => "spine",
        ("SPINE LUMBAR", Language::Es) => "columna lumbar",
        ("SPINE LUMBAR", Language::En) => "lumbar spine",
        ("SPINE THORACIC", Language::Es) => "columna dorsal",
        ("SPINE THORACIC", Language::En) => "thoracic spine",
        ("THYROID", Language::Es) => "tiroides",
        ("THYROID", Language::En) => "thyroid",
        ("TSPINE", Language::Es) => "columna dorsal",
        ("TSPINE", Language::En) => "thoracic spine",
        ("URETER", Language::Es) => "uréter",
        ("URETER", Language::En) => "ureter",
        ("URETHRA", Language::Es) => "uretra",
        ("URETHRA", Language::En) => "urethra",
        ("UTERUS", Language::Es) => "útero",
        ("UTERUS", Language::En) => "uterus",
        ("WRIST", Language::Es) => "muñeca",
        ("WRIST", Language::En) => "wrist",
        _ => return None,
    })
}

pub(super) fn body_part_label(lang: Language, raw: Option<&str>) -> Option<String> {
    raw.map(|raw| {
        body_part_name(lang, raw)
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| raw.to_string())
    })
}

pub(super) fn plain_series_name(
    lang: Language,
    raw_modality: &str,
    body_part: Option<&str>,
) -> String {
    let modality = modality_name(lang, raw_modality);
    let Some(part) = body_part.and_then(|part| body_part_name(lang, part)) else {
        return modality;
    };
    match lang {
        Language::Es => format!("{modality} de {part}"),
        Language::En => format!("{modality} of the {part}"),
    }
}

pub(super) fn role_label(lang: Language, code: &str) -> String {
    match (code, lang) {
        ("primary_volume", Language::Es) => "Volumen 3D",
        ("primary_volume", Language::En) => "3D volume",
        ("localizer", Language::Es) => "Localizador",
        ("localizer", Language::En) => "Localizer",
        ("derived", Language::Es) => "Serie derivada",
        ("derived", Language::En) => "Derived series",
        ("single_image", Language::Es) => "Imagen única",
        ("single_image", Language::En) => "Single image",
        ("color", Language::Es) => "Serie en color",
        ("color", Language::En) => "Colour series",
        (_, Language::Es) => "No se puede usar",
        (_, Language::En) => "Cannot be used",
    }
    .to_string()
}

pub(super) fn status_complete(lang: Language) -> &'static str {
    lang.pick(
        "Completo hasta donde se puede comprobar",
        "Complete as far as can be known",
    )
}

pub(super) fn status_problems(lang: Language) -> &'static str {
    lang.pick("Se puede usar, con problemas", "Usable with problems")
}

pub(super) fn status_cannot(lang: Language) -> &'static str {
    lang.pick("No se puede usar", "Cannot be used")
}

pub(super) fn open_images_phrase(lang: Language, open: usize, total: usize) -> String {
    if open == 0 || total == 0 {
        return lang
            .pick(
                "No se puede abrir ninguna imagen.",
                "No images can be opened.",
            )
            .to_string();
    }
    if open >= total {
        return match lang {
            Language::Es => format!("Se abren {open} de {total} imágenes."),
            Language::En => format!("{open} of {total} images open."),
        };
    }
    match lang {
        Language::Es => format!("Se abren {open} de {total} imágenes; el resto no se puede abrir."),
        Language::En => format!("{open} of {total} images open; the rest cannot be opened."),
    }
}

pub(super) fn open_images_clause(lang: Language, open: usize, total: usize) -> String {
    let phrase = open_images_phrase(lang, open, total);
    let phrase = phrase.trim_end_matches('.').to_string();
    let mut chars = phrase.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_lowercase(), chars.as_str()),
        None => String::new(),
    }
}

pub(super) fn non_dicom_category_label(category: &str, lang: Language) -> String {
    match (category, lang) {
        ("autorun", Language::Es) => "archivo de inicio automático",
        ("autorun", Language::En) => "startup information file",
        ("text", Language::Es) => "documento de texto",
        ("text", Language::En) => "text document",
        ("archive", Language::Es) => "archivo comprimido",
        ("archive", Language::En) => "archive file",
        ("empty", Language::Es) => "archivo vacío",
        ("empty", Language::En) => "empty file",
        ("truncated", Language::Es) => "archivo truncado o incompleto",
        ("truncated", Language::En) => "truncated or incomplete file",
        ("zeroed", Language::Es) => "archivo en blanco o con ceros",
        ("zeroed", Language::En) => "blank or zero-filled file",
        ("unrecognized", Language::Es) => "archivo no reconocido",
        ("unrecognized", Language::En) => "unrecognized file",
        ("viewer_executable", Language::Es) => "visor o ejecutable",
        ("viewer_executable", Language::En) => "viewer or executable",
        ("pdf", Language::Es) => "documento PDF",
        ("pdf", Language::En) => "PDF document",
        ("jpeg", Language::Es) => "imagen JPEG",
        ("jpeg", Language::En) => "JPEG image",
        (_, Language::Es) => "otro archivo",
        (_, Language::En) => "other file",
    }
    .to_string()
}
