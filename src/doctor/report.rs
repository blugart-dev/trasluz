use crate::doctor::{
    DicomDirReport, Disclaimers, Issue, Language, MediaReport, NonDicomEntry, StudyReport,
};

pub(crate) fn disclaimers(lang: Language, show_free_text: bool) -> Disclaimers {
    let medical = lang
        .pick(
            "No es un dispositivo médico ni una opinión médica.",
            "Not a medical device or medical advice.",
        )
        .to_string();
    let no_interpretation = lang
        .pick(
            "No ofrece interpretación médica.",
            "No medical interpretation is provided.",
        )
        .to_string();
    let completeness = lang
        .pick(
            "La integridad total no se puede confirmar con esta copia.",
            "Full completeness cannot be confirmed from this copy.",
        )
        .to_string();
    let privacy = if show_free_text {
        lang.pick(
            "Se muestran textos y rutas; los datos de identidad nunca se muestran.",
            "Free text and paths are shown; identity values are never shown.",
        )
        .to_string()
    } else {
        lang.pick(
            "Por defecto se ocultan textos, nombres y rutas; los datos de identidad nunca se muestran.",
            "Free text, names and paths are hidden by default; identity values are never shown.",
        )
        .to_string()
    };
    let thumbnails = lang
        .pick(
            "Las miniaturas pueden contener texto grabado en la imagen.",
            "Thumbnails may contain burned-in text.",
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
                    series.plain_name,
                    series.image_count
                ),
                Language::Es => format!(
                    "{} / Serie {} ({}, {} imagen(es))",
                    study_label,
                    series_index + 1,
                    series.plain_name,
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
    let suspicious_non_dicom = non_dicom.iter().filter(|entry| entry.suspicious).count();
    if suspicious_non_dicom > 0 {
        let extra = suspicious_non_dicom;
        problem_lines.push(match lang {
            Language::En => format!(
                "- Media: {extra} suspicious or unrecognized file(s) found."
            ),
            Language::Es => format!(
                "- Soporte: se encontraron {extra} archivo(s) sospechoso(s) o no reconocido(s)."
            ),
        });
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
