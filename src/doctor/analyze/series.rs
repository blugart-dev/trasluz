use crate::dicom::DicomImage;
use crate::doctor::media::MediaInput;
use crate::doctor::thumbnail::thumbnail_data_uri;
use crate::error::Error;
use crate::volume::assemble_volumes_from_images;

use super::super::{FileIssue, Issue, Language, Privacy, SeriesReport};
use super::SeriesDraft;
use super::failures::add_common_failure_issues;
use super::names::{
    body_part_label, modality_name, open_images_phrase, plain_series_name, role_label,
    status_cannot, status_complete, status_problems,
};
use super::series_meta::{classify_assembly_error, format_number, series_role, spacing_anomalies};

fn role_reason(lang: Language, role_code: &str, geometry_available: bool) -> String {
    match (role_code, lang) {
        ("localizer", Language::Es) => {
            "Se puede ver, pero no se usa para 3D porque parece una serie localizadora.".to_string()
        }
        ("localizer", Language::En) => {
            "It can be viewed, but it is not used for 3D because it looks like a localizer series.".to_string()
        }
        ("derived", Language::Es) => {
            "Se puede ver, pero no se usa para 3D porque es una serie derivada; use la adquisición original si existe.".to_string()
        }
        ("derived", Language::En) => {
            "It can be viewed, but it is not used for 3D because it is a derived series; use the original acquisition if available.".to_string()
        }
        ("single_image", Language::Es) => {
            "Se puede ver, pero no se usa para 3D porque solo tiene una imagen.".to_string()
        }
        ("single_image", Language::En) => {
            "It can be viewed, but it is not used for 3D because it has only one image.".to_string()
        }
        ("color", Language::Es) if geometry_available => {
            "Se puede ver corte a corte, pero no se usa para 3D porque es una serie en color.".to_string()
        }
        ("color", Language::En) if geometry_available => {
            "It can be viewed slice by slice, but it is not used for 3D because it is a colour series.".to_string()
        }
        ("color", Language::Es) => {
            "Se puede ver corte a corte, pero no se usa para 3D porque no tiene geometría DICOM.".to_string()
        }
        ("color", Language::En) => {
            "It can be viewed slice by slice, but it is not used for 3D because it has no DICOM geometry.".to_string()
        }
        (_, Language::Es) => "No se usa para 3D.".to_string(),
        (_, Language::En) => "Not used for 3D.".to_string(),
    }
}

fn what_it_is_text(lang: Language, plain_name: &str, image_count: usize) -> String {
    match (lang, image_count) {
        (Language::Es, 0) => format!("{plain_name} (sin imágenes)"),
        (Language::En, 0) => format!("{plain_name} (no images)"),
        (Language::Es, count) => format!("{plain_name}, {count} imagen(es)"),
        (Language::En, count) => format!("{plain_name}, {count} image(s)"),
    }
}

#[allow(clippy::too_many_arguments)]
fn three_d_affected_text(
    lang: Language,
    missing: usize,
    duplicate: usize,
    irregular: bool,
    truncated_corrupt: usize,
    failed_image_count: usize,
    unsupported_names: &[String],
    no_geometry_count: usize,
    lossy: bool,
) -> Option<String> {
    let mut reasons = Vec::new();
    match lang {
        Language::Es => {
            if missing > 0 {
                reasons.push(format!("faltan {missing} corte(s)"));
            }
            if duplicate > 0 {
                reasons.push(format!("se descartaron {duplicate} corte(s) duplicado(s)"));
            }
            if irregular {
                reasons.push("el espaciado es irregular".to_string());
            }
            if truncated_corrupt > 0 {
                reasons.push(format!("{truncated_corrupt} archivo(s) están dañados"));
            } else if failed_image_count > 0 {
                reasons.push("uno o más archivos no se pueden leer".to_string());
            }
            if !unsupported_names.is_empty() {
                reasons.push(format!(
                    "hay compresión no compatible ({})",
                    unsupported_names.join(", ")
                ));
            }
            if no_geometry_count > 0 {
                reasons.push(format!(
                    "{no_geometry_count} imagen(es) no tienen geometría"
                ));
            }
            if lossy {
                reasons.push("la imagen tiene compresión con pérdida".to_string());
            }
            if reasons.is_empty() {
                None
            } else {
                Some(format!(
                    "El trabajo en 3D se ve afectado: {}.",
                    reasons.join(", ")
                ))
            }
        }
        Language::En => {
            if missing > 0 {
                reasons.push(format!("{missing} slice(s) are missing"));
            }
            if duplicate > 0 {
                reasons.push(format!("{duplicate} duplicate slice(s) were dropped"));
            }
            if irregular {
                reasons.push("spacing is irregular".to_string());
            }
            if truncated_corrupt > 0 {
                reasons.push(format!("{truncated_corrupt} file(s) are damaged"));
            } else if failed_image_count > 0 {
                reasons.push("one or more files cannot be read".to_string());
            }
            if !unsupported_names.is_empty() {
                reasons.push(format!(
                    "unsupported compression is present ({})",
                    unsupported_names.join(", ")
                ));
            }
            if no_geometry_count > 0 {
                reasons.push(format!("{no_geometry_count} image(s) have no geometry"));
            }
            if lossy {
                reasons.push("the image is lossily compressed".to_string());
            }
            if reasons.is_empty() {
                None
            } else {
                Some(format!("3D work is affected: {}.", reasons.join(", ")))
            }
        }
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
    let modality_label = modality_name(lang, &raw_modality);
    let modality = modality_label.clone();
    let raw_body_part_value = privacy.body_part(raw_body_part.as_deref());
    let body_part = body_part_label(lang, raw_body_part_value.as_deref());
    let description = privacy.free_text(raw_description.as_deref());
    let plain_name = plain_series_name(lang, &raw_modality, raw_body_part_value.as_deref());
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
    let mut base = SeriesReport {
        series_id: first_series_id,
        study_id: study_id.to_string(),
        uid: String::new(),
        modality,
        modality_label: modality_label.clone(),
        body_part,
        description,
        what_it_is: what_it_is_text(lang, &plain_name, parsed_image_count + failed_image_count),
        plain_name: plain_name.clone(),
        status: status_cannot(lang).to_string(),
        image_count: parsed_image_count + failed_image_count,
        readable_image_count: parsed_image_count,
        file_count,
        usable: false,
        usable_reason: String::new(),
        role: role_label(lang, "unusable"),
        role_code: "unusable".to_string(),
        use_for_3d: false,
        preferred_for_3d: false,
        three_d_affected: false,
        three_d_impact: String::new(),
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
        thumbnail_data_uri: thumbnail.clone(),
        thumbnail_warning: lang
            .pick(
                "Las miniaturas pueden contener texto grabado en la imagen.",
                "Thumbnails may contain burned-in text.",
            )
            .to_string(),
    };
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
    let has_parsed = !parsed_images.is_empty();
    if !has_parsed {
        base.uid = privacy.uid(&raw_series_uid);
        base.image_count = failed_image_count;
        base.readable_image_count = 0;
        base.truncated_or_corrupt_files = truncated_corrupt;
        base.unsupported_compression = unsupported_names.clone();
        base.images_without_geometry = no_geometry_count;
        base.issues = common_issues;
        base.what_it_is = what_it_is_text(lang, &plain_name, failed_image_count);
        if no_geometry_count > 0 {
            return return_no_usable(
                base,
                lang,
                lang.pick(
                    "Las imágenes no tienen geometría DICOM.",
                    "The images have no DICOM geometry.",
                ),
            );
        }
        if truncated_corrupt > 0 {
            return return_no_usable(
                base,
                lang,
                lang.pick(
                    "Uno o más archivos están truncados o corruptos.",
                    "One or more files are truncated or corrupt.",
                ),
            );
        }
        if !unsupported_names.is_empty() {
            let reason = match lang {
                Language::Es => format!(
                    "Compresión no compatible ({}).",
                    unsupported_names.join(", ")
                ),
                Language::En => format!(
                    "Unsupported compression ({}).",
                    unsupported_names.join(", ")
                ),
            };
            return return_no_usable(base, lang, &reason);
        }
        return return_no_usable(
            base,
            lang,
            lang.pick(
                "No se encontraron imágenes legibles.",
                "No readable images were found.",
            ),
        );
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
                report.what_it_is = what_it_is_text(lang, &plain_name, report.image_count);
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
                let usable = true;
                report.usable = usable;
                let role_code = series_role(
                    raw_description.as_deref(),
                    &image_types,
                    usable,
                    volume.color,
                    report.geometry_available,
                    report.image_count,
                );
                report.role_code = role_code.to_string();
                report.role = role_label(lang, role_code);
                report.use_for_3d = role_code == "primary_volume";
                let has_problems = issues
                    .iter()
                    .any(|issue| issue.severity == "error" || issue.severity == "warning");
                report.status = if has_problems {
                    status_problems(lang)
                } else {
                    status_complete(lang)
                }
                .to_string();
                let open_phrase =
                    open_images_phrase(lang, report.readable_image_count, report.image_count);
                if report.use_for_3d {
                    let lossy = issues.iter().any(|issue| issue.code == "lossy_compression");
                    let impact = three_d_affected_text(
                        lang,
                        missing,
                        duplicate,
                        irregular,
                        truncated_corrupt,
                        failed_image_count,
                        &unsupported_names,
                        no_geometry_count,
                        lossy,
                    );
                    report.three_d_affected = impact.is_some();
                    report.three_d_impact = impact.unwrap_or_else(|| {
                        lang.pick(
                            "El trabajo en 3D no parece afectado.",
                            "3D work does not appear to be affected.",
                        )
                        .to_string()
                    });
                    report.usable_reason = format!("{} {}", open_phrase, report.three_d_impact);
                } else {
                    report.three_d_affected = false;
                    let reason = role_reason(lang, role_code, report.geometry_available);
                    report.three_d_impact = reason.clone();
                    report.not_for_3d_reason = Some(reason.clone());
                    report.usable_reason = format!("{} {}", open_phrase, reason);
                }
                report.issues = issues;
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
            base.status = status_cannot(lang).to_string();
            let open_phrase = open_images_phrase(lang, base.readable_image_count, base.image_count);
            base.usable_reason = format!("{} {}", open_phrase, problem.message);
            base.role = role_label(lang, "unusable");
            base.role_code = "unusable".to_string();
            base.use_for_3d = false;
            base.three_d_affected = false;
            base.three_d_impact = lang
                .pick(
                    "No hay un volumen 3D utilizable.",
                    "No usable 3D volume is available.",
                )
                .to_string();
            base.not_for_3d_reason = Some(problem.message);
            vec![base]
        }
    }
}

fn return_no_usable(mut base: SeriesReport, lang: Language, reason: &str) -> Vec<SeriesReport> {
    let open_phrase = open_images_phrase(lang, 0, 0);
    base.status = status_cannot(lang).to_string();
    base.usable = false;
    base.role = role_label(lang, "unusable");
    base.role_code = "unusable".to_string();
    base.use_for_3d = false;
    base.three_d_affected = false;
    base.three_d_impact = lang
        .pick(
            "No hay un volumen 3D utilizable.",
            "No usable 3D volume is available.",
        )
        .to_string();
    base.usable_reason = format!("{} {}", open_phrase, reason);
    base.not_for_3d_reason = Some(base.usable_reason.clone());
    vec![base]
}

pub(super) fn study_modality_label(series: &[SeriesReport]) -> Option<String> {
    series
        .iter()
        .map(|series| series.modality_label.clone())
        .find(|label| !label.is_empty())
}

pub(super) fn study_body_part(series: &[SeriesReport]) -> Option<String> {
    series.iter().find_map(|series| series.body_part.clone())
}
