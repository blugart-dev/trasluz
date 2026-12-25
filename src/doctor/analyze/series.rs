use std::collections::BTreeSet;

use crate::dicom::DicomImage;
use crate::doctor::media::MediaInput;
use crate::doctor::thumbnail::thumbnail_data_uri;
use crate::error::Error;
use crate::volume::{Volume, assemble_volumes_from_images};

use super::super::{FileIssue, Issue, Language, Privacy, SeriesReport};
use super::SeriesDraft;
use super::failures::add_common_failure_issues;

fn spacing_anomalies(volume: &Volume) -> (usize, bool) {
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

fn format_number(value: f64) -> String {
    if value == 0.0 {
        "0".to_string()
    } else {
        let text = format!("{value:.3}");
        let trimmed = text.trim_end_matches('0').trim_end_matches('.');
        trimmed.to_string()
    }
}

struct AssemblyProblem {
    code: &'static str,
    message: String,
    duplicate: bool,
    irregular: bool,
    no_geometry: bool,
}

fn classify_assembly_error(err: &Error, lang: Language) -> AssemblyProblem {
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
                    "Images have no DICOM geometry (position, orientation or pixel spacing is missing), so the series cannot be assembled.",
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
                    "Two or more slices occupy the same position with different content, so the series cannot be assembled without ambiguity.",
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
                    "Slice positions are irregular and do not fit a simple gantry tilt, so the series cannot be assembled.",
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
                    "This multi-frame DICOM object is not supported for 3D assembly.",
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
                    "The files in this series disagree about the imaging modality.",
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
                    "The files in this series have different image dimensions.",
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
                    "The files in this series have different image orientations.",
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
                    "The files in this series have inconsistent pixel or slice spacing.",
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
                    "The series is too large for the configured memory limit.",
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
                "The series files could not be assembled because their geometry or metadata is inconsistent.",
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

fn short_modality(raw: &str) -> &str {
    if raw.is_empty() { "DICOM" } else { raw }
}

fn series_role(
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
#[allow(clippy::too_many_arguments)]
fn base_series_report(
    series_id: String,
    study_id: &str,
    file_issues: Vec<FileIssue>,
    image_count: usize,
    readable_image_count: usize,
    file_count: usize,
    modality: &str,
    body_part: Option<String>,
    description: Option<String>,
    lang: Language,
) -> SeriesReport {
    let what_it_is = match lang {
        Language::En => format!(
            "{} series with {} image(s)",
            short_modality(modality),
            image_count
        ),
        Language::Es => format!(
            "Serie {} con {} imagen(es)",
            short_modality(modality),
            image_count
        ),
    };
    SeriesReport {
        series_id,
        study_id: study_id.to_string(),
        uid: String::new(),
        modality: modality.to_string(),
        body_part,
        description,
        what_it_is,
        image_count,
        readable_image_count,
        file_count,
        usable: false,
        usable_reason: String::new(),
        role: "unusable".to_string(),
        use_for_3d: false,
        preferred_for_3d: false,
        not_for_3d_reason: None,
        rows: None,
        cols: None,
        spacing_mm: None,
        geometry_available: false,
        missing_slices: 0,
        duplicate_slices: 0,
        irregular_spacing: false,
        truncated_or_corrupt_files: 0,
        unsupported_compression: Vec::new(),
        images_without_geometry: 0,
        issues: Vec::new(),
        file_issues,
        thumbnail_data_uri: None,
        thumbnail_warning: lang
            .pick(
                "Las miniaturas pueden contener texto grabado en la imagen (texto quemado).",
                "Thumbnails may contain burned-in text.",
            )
            .to_string(),
    }
}

pub(super) fn build_series_reports(
    series_counter: &mut usize,
    study_id: &str,
    draft: SeriesDraft,
    lang: Language,
    privacy: &Privacy,
    media: &MediaInput,
) -> Vec<SeriesReport> {
    let SeriesDraft {
        raw_series_uid,
        raw_modality,
        raw_body_part,
        raw_description,
        image_types,
        parsed,
        failed,
    } = draft;
    let first_series_id = {
        let id = format!("series-{}", *series_counter);
        *series_counter += 1;
        id
    };
    let modality = privacy.modality(&raw_modality);
    let body_part = privacy.body_part(raw_body_part.as_deref());
    let description = privacy.free_text(raw_description.as_deref());
    let parsed_keys: Vec<String> = parsed.iter().map(|(key, _)| key.clone()).collect();
    let parsed_images: Vec<DicomImage> = parsed.into_iter().map(|(_, image)| image).collect();
    let parsed_file_count = parsed_images.len();
    let parsed_image_count: usize = parsed_images
        .iter()
        .map(|image| image.number_of_frames.max(1))
        .sum();
    let failed_image_count = failed.iter().filter(|failed| failed.image_like).count();
    let file_count = parsed_file_count + failed.len();
    let file_issues: Vec<FileIssue> = failed.iter().map(|failed| failed.issue.clone()).collect();
    let thumbnail = parsed_keys
        .first()
        .and_then(|key| media.files.iter().find(|file| &file.key == key))
        .and_then(|file| thumbnail_data_uri(media, file));
    let mut base = base_series_report(
        first_series_id,
        study_id,
        file_issues,
        parsed_image_count + failed_image_count,
        parsed_image_count,
        file_count,
        &modality,
        body_part.clone(),
        description.clone(),
        lang,
    );
    base.thumbnail_data_uri = thumbnail.clone();
    let failures = failed;
    let mut common_issues = Vec::new();
    let mut truncated_corrupt = 0usize;
    let mut no_geometry_count = 0usize;
    let mut unsupported_names = Vec::new();
    add_common_failure_issues(
        &failures,
        lang,
        &mut common_issues,
        &mut truncated_corrupt,
        &mut no_geometry_count,
        &mut unsupported_names,
    );
    let poisoned = failures.iter().any(|failed| failed.image_like);
    let has_parsed = !parsed_images.is_empty();
    if !has_parsed {
        base.uid = privacy.uid(&raw_series_uid);
        base.image_count = failed_image_count;
        base.readable_image_count = 0;
        base.truncated_or_corrupt_files = truncated_corrupt;
        base.unsupported_compression = unsupported_names.clone();
        base.images_without_geometry = no_geometry_count;
        base.issues = common_issues;
        let reason = if no_geometry_count > 0 {
            lang.pick(
                "Not usable: the images have no DICOM geometry.",
                "Not usable: the images have no DICOM geometry.",
            )
            .to_string()
        } else if truncated_corrupt > 0 {
            lang.pick(
                "Not usable: one or more files are truncated or corrupt.",
                "Not usable: one or more files are truncated or corrupt.",
            )
            .to_string()
        } else if !unsupported_names.is_empty() {
            match lang {
                Language::En => format!(
                    "Not usable: unsupported compression ({}).",
                    unsupported_names.join(", ")
                ),
                Language::Es => format!(
                    "No utilizable: compresión no compatible ({}).",
                    unsupported_names.join(", ")
                ),
            }
        } else {
            lang.pick(
                "Not usable: no readable image data was found.",
                "Not usable: no readable image data was found.",
            )
            .to_string()
        };
        base.usable = false;
        base.usable_reason = reason.clone();
        base.role = "unusable".to_string();
        base.use_for_3d = false;
        base.not_for_3d_reason = Some(reason);
        return vec![base];
    }
    match assemble_volumes_from_images(&parsed_images) {
        Ok(volumes) if !volumes.is_empty() => {
            let mut reports = Vec::with_capacity(volumes.len());
            for (volume_index, volume) in volumes.into_iter().enumerate() {
                let mut report = if volume_index == 0 {
                    base.clone()
                } else {
                    let mut extra = base.clone();
                    extra.series_id = format!("series-{}", *series_counter);
                    *series_counter += 1;
                    extra.image_count = volume.slices;
                    extra.readable_image_count = volume.slices;
                    extra.thumbnail_data_uri = thumbnail.clone();
                    extra
                };
                report.uid = privacy.uid(&volume.series_uid);
                report.rows = Some(volume.rows);
                report.cols = Some(volume.cols);
                report.geometry_available = volume.has_geometry;
                report.spacing_mm = Some(if volume.color && !volume.has_geometry {
                    [0.0, 0.0, 0.0]
                } else {
                    volume.spacing_mm
                });
                report.readable_image_count = volume.slices;
                report.image_count = volume.slices
                    + if volume_index == 0 {
                        failed_image_count
                    } else {
                        0
                    };
                report.truncated_or_corrupt_files = truncated_corrupt;
                report.unsupported_compression = unsupported_names.clone();
                report.images_without_geometry = no_geometry_count;
                let mut issues = common_issues.clone();
                let (missing, mut irregular) = spacing_anomalies(&volume);
                let mut duplicate = 0usize;
                let mut no_geom_volume = !volume.has_geometry;
                for warning in &volume.warnings {
                    let lower = warning.to_ascii_lowercase();
                    if lower.contains("dropped duplicate slice") {
                        duplicate += 1;
                    } else if lower.contains("non-uniform slice spacing") {
                        irregular = true;
                    } else if lower.contains("no dicom geometry") {
                        no_geom_volume = true;
                    } else if lower.contains("tilted") {
                        issues.push(Issue {
                            code: "tilted".to_string(),
                            severity: "info".to_string(),
                            message: lang
                                .pick(
                                    "La serie está inclinada respecto a los ejes del paciente.",
                                    "The series is tilted relative to the patient axes.",
                                )
                                .to_string(),
                            count: None,
                        });
                    } else if lower.contains("gantry tilt") {
                        issues.push(Issue {
                            code: "gantry_tilt".to_string(),
                            severity: "info".to_string(),
                            message: lang
                                .pick(
                                    "La serie tiene inclinación de gantry; las vistas no axiales se corrigen por cizallamiento.",
                                    "The series has a gantry tilt; non-axial views are shear-corrected.",
                                )
                                .to_string(),
                            count: None,
                        });
                    } else if lower.contains("lossy") {
                        issues.push(Issue {
                            code: "lossy_compression".to_string(),
                            severity: "warning".to_string(),
                            message: lang
                                .pick(
                                    "Los datos de imagen se comprimieron con pérdida; los valores son aproximados.",
                                    "The image data was lossily compressed; reconstructed values are approximate.",
                                )
                                .to_string(),
                            count: None,
                        });
                    } else if lower.contains("burned-in") {
                        issues.push(Issue {
                            code: "burned_in_text".to_string(),
                            severity: "info".to_string(),
                            message: lang
                                .pick(
                                    "Las imágenes pueden contener texto grabado; no se interpreta ni se oculta.",
                                    "Images may contain burned-in text; it is not interpreted or redacted.",
                                )
                                .to_string(),
                            count: None,
                        });
                    }
                }
                if missing > 0 {
                    report.missing_slices = missing;
                    issues.push(Issue {
                        code: "missing_slices".to_string(),
                        severity: "warning".to_string(),
                        message: match lang {
                            Language::En => format!(
                                "{missing} slice(s) are missing between observed slices (expected spacing {} mm).",
                                format_number(volume.spacing_mm[0])
                            ),
                            Language::Es => format!(
                                "Faltan {missing} corte(s) entre los cortes observados (espaciado esperado {} mm).",
                                format_number(volume.spacing_mm[0])
                            ),
                        },
                        count: Some(missing),
                    });
                }
                if irregular {
                    report.irregular_spacing = true;
                    issues.push(Issue {
                        code: "irregular_spacing".to_string(),
                        severity: "warning".to_string(),
                        message: lang
                            .pick(
                                "El espaciado entre los cortes observados no es uniforme.",
                                "Slice spacing is irregular between the observed slices.",
                            )
                            .to_string(),
                        count: None,
                    });
                }
                if duplicate > 0 {
                    report.duplicate_slices = duplicate;
                    issues.push(Issue {
                        code: "duplicate_slices".to_string(),
                        severity: "warning".to_string(),
                        message: match lang {
                            Language::En => format!(
                                "{duplicate} duplicate slice(s) with identical pixels were dropped."
                            ),
                            Language::Es => format!(
                                "Se descartaron {duplicate} corte(s) duplicado(s) con píxeles idénticos."
                            ),
                        },
                        count: Some(duplicate),
                    });
                }
                if no_geom_volume {
                    report.geometry_available = false;
                    report.images_without_geometry =
                        report.images_without_geometry.max(volume.slices);
                    if !issues.iter().any(|issue| issue.code == "no_geometry") {
                        issues.push(Issue {
                            code: "no_geometry".to_string(),
                            severity: "warning".to_string(),
                            message: lang
                                .pick(
                                    "Las imágenes no tienen geometría DICOM (posición, orientación o espaciado de píxel); solo se pueden ver corte a corte.",
                                    "Images have no DICOM geometry (position, orientation or pixel spacing); they can only be viewed slice by slice.",
                                )
                                .to_string(),
                            count: None,
                        });
                    }
                }
                let usable = !poisoned;
                report.usable = usable;
                report.issues = issues;
                report.role = series_role(
                    raw_description.as_deref(),
                    &image_types,
                    usable,
                    volume.color,
                    report.geometry_available,
                    report.image_count,
                )
                .to_string();
                report.use_for_3d = report.role == "primary_volume";
                if !usable {
                    let reason = if no_geom_volume || no_geometry_count > 0 {
                        lang.pick(
                            "No utilizable: faltan datos de geometría DICOM.",
                            "Not usable: one or more images have no DICOM geometry.",
                        )
                    } else if truncated_corrupt > 0 {
                        lang.pick(
                            "No utilizable: uno o más archivos están truncados o corruptos.",
                            "Not usable: one or more files are truncated or corrupt.",
                        )
                    } else if !unsupported_names.is_empty() {
                        lang.pick(
                            "No utilizable: uno o más archivos usan una compresión no compatible.",
                            "Not usable: one or more files use unsupported compression.",
                        )
                    } else {
                        lang.pick(
                            "No utilizable: uno o más archivos no se pueden leer.",
                            "Not usable: one or more files could not be read.",
                        )
                    };
                    report.usable_reason = format!(
                        "{} {}",
                        reason,
                        match lang {
                            Language::En => "Use the series issues list for details.",
                            Language::Es =>
                                "Consulte la lista de problemas de la serie para más detalles.",
                        }
                    );
                    report.not_for_3d_reason = Some(report.usable_reason.clone());
                } else {
                    report.usable_reason = match report.role.as_str() {
                        "primary_volume" => {
                            let has_warnings = report.issues.iter().any(|issue| {
                                issue.severity == "error" || issue.severity == "warning"
                            });
                            if has_warnings {
                                lang.pick(
                                    "Utilizable para trabajo 3D, con avisos; revise la lista de problemas.",
                                    "Usable for 3D work, with warnings; check the issues list.",
                                )
                            } else {
                                lang.pick(
                                    "Utilizable para trabajo 3D.",
                                    "Usable for 3D work.",
                                )
                            }
                            .to_string()
                        }
                        "localizer" => lang
                            .pick(
                                "Utilizable para ver, pero parece una serie localizadora/scout y no un volumen 3D.",
                                "Usable for viewing, but this looks like a localizer/scout series, not a 3D volume.",
                            )
                            .to_string(),
                        "derived" => lang
                            .pick(
                                "Utilizable para ver, pero es una serie derivada; para trabajo 3D use la adquisición original si existe.",
                                "Usable for viewing, but this is a derived series; use the original acquisition for 3D work if available.",
                            )
                            .to_string(),
                        "single_image" => lang
                            .pick(
                                "Utilizable para ver, pero solo tiene una imagen y no puede formar un volumen 3D.",
                                "Usable for viewing, but it has only one image and cannot form a 3D volume.",
                            )
                            .to_string(),
                        "color" => {
                            if report.geometry_available {
                                lang.pick(
                                    "Utilizable para ver corte a corte (color); no se usa para trabajo 3D.",
                                    "Usable for slice-by-slice viewing (colour); not used for 3D volume work.",
                                )
                            } else {
                                lang.pick(
                                    "Utilizable solo para ver corte a corte; las imágenes no tienen geometría DICOM y no sirven para trabajo 3D.",
                                    "Usable for slice-by-slice viewing only; images have no DICOM geometry and cannot be used for 3D work.",
                                )
                            }
                            .to_string()
                        }
                        _ => lang
                            .pick(
                                "Utilizable para ver.",
                                "Usable for viewing.",
                            )
                            .to_string(),
                    };
                    if !report.use_for_3d {
                        report.not_for_3d_reason = Some(report.usable_reason.clone());
                    }
                }
                reports.push(report);
            }
            reports
        }
        other => {
            let problem = match other {
                Err(err) => classify_assembly_error(&err, lang),
                Ok(_) => classify_assembly_error(
                    &Error::Geometry("cannot assemble an empty series".to_string()),
                    lang,
                ),
            };
            base.uid = privacy.uid(&raw_series_uid);
            base.image_count = parsed_image_count + failed_image_count;
            base.readable_image_count = parsed_image_count;
            base.truncated_or_corrupt_files = truncated_corrupt;
            base.unsupported_compression = unsupported_names;
            base.images_without_geometry = no_geometry_count
                + if problem.no_geometry {
                    parsed_image_count
                } else {
                    0
                };
            if problem.duplicate {
                base.duplicate_slices = 1;
            }
            if problem.irregular {
                base.irregular_spacing = true;
            }
            if problem.no_geometry {
                base.geometry_available = false;
            }
            base.issues.push(Issue {
                code: problem.code.to_string(),
                severity: "error".to_string(),
                message: problem.message.clone(),
                count: None,
            });
            base.issues.extend(common_issues);
            base.usable = false;
            base.usable_reason = problem.message.clone();
            base.role = "unusable".to_string();
            base.use_for_3d = false;
            base.not_for_3d_reason = Some(problem.message);
            vec![base]
        }
    }
}

pub(super) fn study_modality(series: &[SeriesReport]) -> Option<String> {
    series
        .iter()
        .map(|series| series.modality.clone())
        .find(|modality| !modality.is_empty())
}

pub(super) fn study_body_part(series: &[SeriesReport]) -> Option<String> {
    series.iter().find_map(|series| series.body_part.clone())
}
