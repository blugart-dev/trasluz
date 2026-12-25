use crate::doctor::{
    DicomDirReport, Disclaimers, Issue, Language, MediaReport, NonDicomEntry, StudyReport,
};

pub(crate) fn disclaimers(lang: Language, show_free_text: bool) -> Disclaimers {
    let medical = lang
        .pick(
            "Este informe no es un dispositivo médico ni una opinión médica; no interpreta las imágenes.",
            "This report is not a medical device or medical advice; it does not interpret images.",
        )
        .to_string();
    let no_interpretation = lang
        .pick(
            "No se ofrece ninguna interpretación médica.",
            "No medical interpretation is provided.",
        )
        .to_string();
    let completeness = lang
        .pick(
            "La integridad del estudio no se puede determinar a partir de esta copia: pueden faltar cortes fuera del rango observado o archivos que no aparezcan en ningún índice.",
            "Completeness cannot be determined from this copy: slices outside the observed range or files not referenced by any index may be missing.",
        )
        .to_string();
    let privacy = if show_free_text {
        lang.pick(
            "El modo de texto libre está activado: se muestran descripciones, nombres de archivo y rutas. Los valores de identidad del paciente nunca se muestran.",
            "Free-text mode is enabled: descriptions, file names and paths are shown. Patient identity values are never shown.",
        )
        .to_string()
    } else {
        lang.pick(
            "La salida predeterminada omite descripciones, nombres de archivo, rutas y datos de identidad del paciente; las inconsistencias de identidad se indican sin mostrar sus valores.",
            "Default output omits descriptions, file names, paths and patient identity data; identity inconsistencies are reported without showing their values.",
        )
        .to_string()
    };
    let thumbnails = lang
        .pick(
            "Las miniaturas se generan a partir de los píxeles de las imágenes y pueden contener texto o anotaciones grabadas en la imagen (texto quemado).",
            "Thumbnails are rendered from image pixels and may contain burned-in text or annotations.",
        )
        .to_string();
    Disclaimers {
        medical,
        no_interpretation,
        completeness,
        privacy,
        thumbnails,
    }
}

fn push_issue_lines(out: &mut Vec<String>, prefix: &str, issues: &[Issue], lang: Language) {
    for issue in issues {
        if issue.severity == "info" {
            continue;
        }
        let label = if issue.severity == "error" {
            lang.pick("error", "error")
        } else {
            lang.pick("aviso", "warning")
        };
        out.push(format!("- {prefix}: [{}] {}", label, issue.message));
    }
}

pub(crate) fn build_request_text(
    lang: Language,
    studies: &[StudyReport],
    media: &MediaReport,
    global_issues: &[Issue],
    non_dicom: &[NonDicomEntry],
    dicomdir: Option<&DicomDirReport>,
) -> String {
    let mut lines = Vec::new();
    match lang {
        Language::En => {
            lines.push("Subject: Request for a correct copy of the imaging study".to_string());
            lines.push(String::new());
            lines.push("Hello,".to_string());
            lines.push(String::new());
            lines.push(
                "I received a copy of a DICOM imaging study, but it is not fully usable. Please send a correct, complete export (all DICOM files, including the DICOMDIR if the medium has one) on new media or as a ZIP download."
                    .to_string(),
            );
            lines.push(String::new());
        }
        Language::Es => {
            lines.push("Asunto: Solicitud de una copia correcta del estudio de imagen".to_string());
            lines.push(String::new());
            lines.push("Hola:".to_string());
            lines.push(String::new());
            lines.push(
                "He recibido una copia de un estudio de imagen DICOM, pero no se puede usar completamente. Por favor, envíen una exportación correcta y completa (todos los archivos DICOM, incluido DICOMDIR si el soporte lo contiene) en un soporte nuevo o como descarga ZIP."
                    .to_string(),
            );
            lines.push(String::new());
        }
    }
    let mut problem_lines = Vec::new();
    for (study_index, study) in studies.iter().enumerate() {
        let study_label = match lang {
            Language::En => format!("Study {}", study_index + 1),
            Language::Es => format!("Estudio {}", study_index + 1),
        };
        push_issue_lines(&mut problem_lines, &study_label, &study.issues, lang);
        for (series_index, series) in study.series.iter().enumerate() {
            let series_label = match lang {
                Language::En => format!(
                    "{} / Series {} ({}, {} image(s))",
                    study_label,
                    series_index + 1,
                    series.modality,
                    series.image_count
                ),
                Language::Es => format!(
                    "{} / Serie {} ({}, {} imagen(es))",
                    study_label,
                    series_index + 1,
                    series.modality,
                    series.image_count
                ),
            };
            push_issue_lines(&mut problem_lines, &series_label, &series.issues, lang);
        }
    }
    let media_prefix = match lang {
        Language::En => "Media",
        Language::Es => "Soporte",
    };
    let media_problem_lines: Vec<Issue> = media
        .problems
        .iter()
        .filter(|issue| {
            issue.code != "dicomdir_missing_files" && issue.code != "dicomdir_unreferenced_files"
        })
        .cloned()
        .collect();
    push_issue_lines(&mut problem_lines, media_prefix, &media_problem_lines, lang);
    push_issue_lines(
        &mut problem_lines,
        match lang {
            Language::En => "Other",
            Language::Es => "Otros",
        },
        global_issues,
        lang,
    );
    if let Some(dir) = dicomdir {
        if dir.missing_count > 0 {
            problem_lines.push(match lang {
                Language::En => format!(
                    "- Media: {} file(s) referenced by DICOMDIR are missing.",
                    dir.missing_count
                ),
                Language::Es => format!(
                    "- Soporte: faltan {} archivo(s) referenciado(s) por DICOMDIR.",
                    dir.missing_count
                ),
            });
        }
        if dir.unreferenced_count > 0 {
            problem_lines.push(match lang {
                Language::En => format!(
                    "- Media: {} present file(s) are not referenced by DICOMDIR.",
                    dir.unreferenced_count
                ),
                Language::Es => format!(
                    "- Soporte: {} archivo(s) presente(s) no están referenciado(s) por DICOMDIR.",
                    dir.unreferenced_count
                ),
            });
        }
    }
    if non_dicom.is_empty() {
        // Nothing extra to list.
    } else {
        let extra = non_dicom
            .iter()
            .filter(|item| item.category != "other")
            .count();
        if extra > 0 {
            problem_lines.push(match lang {
                Language::En => format!(
                    "- Media: {} non-DICOM file(s) found (viewer/executable, PDF or JPEG).",
                    extra
                ),
                Language::Es => format!(
                    "- Soporte: se encontraron {} archivo(s) que no son DICOM (visor/ejecutable, PDF o JPEG).",
                    extra
                ),
            });
        }
    }
    let heading = match lang {
        Language::En => "Problems found:",
        Language::Es => "Problemas encontrados:",
    };
    lines.push(heading.to_string());
    if problem_lines.is_empty() {
        lines.push(match lang {
            Language::En => {
                "- No structural defects were detected in the supplied files, but completeness cannot be determined."
                    .to_string()
            }
            Language::Es => {
                "- No se detectaron defectos estructurales en los archivos recibidos, pero la integridad no se puede determinar."
                    .to_string()
            }
        });
    } else {
        lines.extend(problem_lines);
    }
    lines.push(String::new());
    lines.push(match lang {
        Language::En => {
            "Please do not include patient data in any reply or in the file names. Completeness cannot be determined from this copy; missing slices outside the observed range cannot be detected from the files alone."
                .to_string()
        }
        Language::Es => {
            "Por favor, no incluyan datos de pacientes en la respuesta ni en los nombres de archivo. La integridad no se puede determinar a partir de esta copia; no es posible detectar cortes que falten fuera del rango observado."
                .to_string()
        }
    });
    lines.push(String::new());
    lines.push(match lang {
        Language::En => "Thank you.".to_string(),
        Language::Es => "Gracias.".to_string(),
    });
    lines.join("\n")
}
