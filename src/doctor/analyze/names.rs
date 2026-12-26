use crate::doctor::Language;

pub(super) fn modality_name(lang: Language, raw: &str) -> String {
    let texts = &lang.texts().modalities;
    match raw.trim().to_ascii_uppercase().as_str() {
        "CT" => texts.ct,
        "MR" => texts.mr,
        "US" => texts.ultrasound,
        "PT" => texts.pet,
        "NM" => texts.nuclear,
        "CR" | "DX" => texts.xray,
        "MG" => texts.mammogram,
        "XA" | "RF" => texts.fluoroscopy,
        "SC" => texts.capture,
        _ => texts.other,
    }
    .to_string()
}

fn body_part_name(lang: Language, raw: &str) -> Option<&'static str> {
    let texts = &lang.texts().body;
    Some(match raw.trim().to_ascii_uppercase().as_str() {
        "ABDOMEN" => texts.abdomen,
        "ABDOMENPELVIS" => texts.abdomen_pelvis,
        "ANKLE" => texts.ankle,
        "ARM" => texts.arm,
        "BLADDER" => texts.bladder,
        "BRAIN" => texts.brain,
        "BREAST" => texts.breast,
        "CHEST" => texts.chest,
        "CSPINE" => texts.cervical_spine,
        "ELBOW" => texts.elbow,
        "FEMUR" => texts.femur,
        "FOOT" => texts.foot,
        "HAND" => texts.hand,
        "HEAD" => texts.head,
        "HEADNECK" => texts.head_neck,
        "HEART" => texts.heart,
        "HIP" => texts.hip,
        "KIDNEY" => texts.kidney,
        "KNEE" => texts.knee,
        "LIVER" => texts.liver,
        "LSPINE" | "SPINE LUMBAR" => texts.lumbar_spine,
        "LUNG" => texts.lung,
        "NECK" => texts.neck,
        "PELVIS" => texts.pelvis,
        "PROSTATE" => texts.prostate,
        "SACRUM" => texts.sacrum,
        "SHOULDER" => texts.shoulder,
        "SPINE" => texts.spine,
        "TSPINE" | "SPINE THORACIC" => texts.thoracic_spine,
        "THYROID" => texts.thyroid,
        "URETER" => texts.ureter,
        "URETHRA" => texts.urethra,
        "UTERUS" => texts.uterus,
        "WRIST" => texts.wrist,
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
    match body_part.and_then(|part| body_part_name(lang, part)) {
        Some(part) => (lang.texts().body.scan_of)(&modality, part),
        None => modality,
    }
}

pub(super) fn open_images_phrase(lang: Language, open: usize, total: usize) -> String {
    let texts = &lang.texts().opens;
    match (open, total) {
        (0, _) => texts.none.to_string(),
        (1, 1) => texts.the_only_one.to_string(),
        _ if open >= total => (texts.all)(&lang.integer(total)),
        _ => lang.count_with(&texts.some, open, &lang.integer(total)),
    }
}
