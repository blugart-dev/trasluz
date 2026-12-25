use super::{DoctorReport, Issue, MediaPathEntry, SeriesReport, StudyReport};

fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

fn pick(lang: &str, es: &'static str, en: &'static str) -> &'static str {
    if lang == "es" { es } else { en }
}

fn render_issues(issues: &[Issue], lang: &str) -> String {
    if issues.is_empty() {
        return String::new();
    }
    let mut out = String::from("<ul class=\"issues\">");
    for issue in issues {
        let severity = esc(&issue.severity);
        let label = match issue.severity.as_str() {
            "error" => pick(lang, "error", "error"),
            "warning" => pick(lang, "aviso", "warning"),
            _ => pick(lang, "info", "info"),
        };
        out.push_str(&format!(
            "<li class=\"issue {severity}\"><span class=\"badge {severity}\">{}</span> {}</li>",
            esc(label),
            esc(&issue.message)
        ));
    }
    out.push_str("</ul>");
    out
}

fn render_path_entries(entries: &[MediaPathEntry], _lang: &str, empty: &'static str) -> String {
    if entries.is_empty() {
        return format!("<p class=\"muted\">{}</p>", esc(empty));
    }
    let mut out = String::from("<ul class=\"paths\">");
    for entry in entries {
        out.push_str("<li>");
        if let Some(file) = &entry.file {
            out.push_str(&format!("<code>{}</code> ", esc(file)));
        } else {
            out.push_str(&format!(
                "<span class=\"muted\">{}</span> ",
                esc(&entry.label)
            ));
        }
        if let Some(record_type) = &entry.record_type {
            out.push_str(&format!("<span class=\"tag\">{}</span>", esc(record_type)));
        }
        out.push_str("</li>");
    }
    out.push_str("</ul>");
    out
}

fn render_series(series: &SeriesReport, index: usize, lang: &str) -> String {
    let mut out = String::new();
    out.push_str("<article class=\"series-card\">");
    let title = match lang {
        "es" => format!("Serie {} ({})", index + 1, series.modality),
        _ => format!("Series {} ({})", index + 1, series.modality),
    };
    out.push_str(&format!("<h3>{}</h3>", esc(&title)));
    let usable_label = if series.usable {
        pick(lang, "utilizable", "usable")
    } else {
        pick(lang, "no utilizable", "not usable")
    };
    let role_label = match series.role.as_str() {
        "primary_volume" => pick(lang, "volumen 3D", "3D volume"),
        "localizer" => pick(lang, "localizador/scout", "localizer/scout"),
        "derived" => pick(lang, "derivada", "derived"),
        "single_image" => pick(lang, "imagen única", "single image"),
        "color" => pick(lang, "color / solo cortes", "colour / slice-only"),
        _ => pick(lang, "no utilizable", "unusable"),
    };
    out.push_str(&format!(
        "<p><span class=\"badge {}\">{}</span> <span class=\"tag\">{}</span> <code>{}</code></p>",
        if series.usable { "ok" } else { "error" },
        esc(usable_label),
        esc(role_label),
        esc(&series.uid)
    ));
    if let Some(description) = &series.description {
        out.push_str(&format!(
            "<p class=\"description\">{}</p>",
            esc(description)
        ));
    }
    out.push_str(&format!("<p>{}</p>", esc(&series.what_it_is)));
    let mut facts = vec![
        format!(
            "{}: {}",
            pick(lang, "Imágenes", "Images"),
            series.image_count
        ),
        format!("{}: {}", pick(lang, "Archivos", "Files"), series.file_count),
    ];
    if let (Some(rows), Some(cols)) = (series.rows, series.cols) {
        facts.push(format!("{rows}×{cols}"));
    }
    if let Some(spacing) = series.spacing_mm {
        facts.push(format!(
            "{}: {} × {} × {} mm",
            pick(lang, "Espaciado", "Spacing"),
            spacing[0],
            spacing[1],
            spacing[2]
        ));
    }
    if !series.geometry_available {
        facts.push(pick(lang, "sin geometría DICOM", "no DICOM geometry").to_string());
    }
    facts.push(format!(
        "{}: {}",
        pick(lang, "para 3D", "for 3D"),
        if series.use_for_3d {
            pick(lang, "sí", "yes")
        } else {
            pick(lang, "no", "no")
        }
    ));
    if series.preferred_for_3d {
        facts.push(pick(lang, "preferida para 3D", "preferred for 3D").to_string());
    }
    out.push_str(&format!(
        "<p class=\"facts\">{}</p>",
        esc(&facts.join(" · "))
    ));
    out.push_str(&format!(
        "<p><strong>{}</strong> {}</p>",
        pick(lang, "Estado:", "Status:"),
        esc(&series.usable_reason)
    ));
    if let Some(reason) = &series.not_for_3d_reason {
        out.push_str(&format!(
            "<p><strong>{}</strong> {}</p>",
            pick(lang, "Por qué no para 3D:", "Why not for 3D:"),
            esc(reason)
        ));
    }
    if series.missing_slices > 0
        || series.duplicate_slices > 0
        || series.irregular_spacing
        || series.truncated_or_corrupt_files > 0
        || !series.unsupported_compression.is_empty()
        || series.images_without_geometry > 0
    {
        let mut signals = Vec::new();
        if series.missing_slices > 0 {
            signals.push(format!(
                "{}: {}",
                pick(lang, "cortes faltantes", "missing slices"),
                series.missing_slices
            ));
        }
        if series.duplicate_slices > 0 {
            signals.push(format!(
                "{}: {}",
                pick(lang, "cortes duplicados", "duplicate slices"),
                series.duplicate_slices
            ));
        }
        if series.irregular_spacing {
            signals.push(pick(lang, "espaciado irregular", "irregular spacing").to_string());
        }
        if series.truncated_or_corrupt_files > 0 {
            signals.push(format!(
                "{}: {}",
                pick(
                    lang,
                    "archivos truncados/corruptos",
                    "truncated/corrupt files"
                ),
                series.truncated_or_corrupt_files
            ));
        }
        if !series.unsupported_compression.is_empty() {
            signals.push(format!(
                "{}: {}",
                pick(lang, "compresión no compatible", "unsupported compression"),
                series.unsupported_compression.join(", ")
            ));
        }
        if series.images_without_geometry > 0 {
            signals.push(format!(
                "{}: {}",
                pick(lang, "imágenes sin geometría", "images without geometry"),
                series.images_without_geometry
            ));
        }
        out.push_str(&format!(
            "<p class=\"signals\">{}</p>",
            esc(&signals.join(" · "))
        ));
    }
    out.push_str(&render_issues(&series.issues, lang));
    if !series.file_issues.is_empty() {
        out.push_str("<details><summary>");
        out.push_str(pick(lang, "Archivos con problemas", "Files with problems"));
        out.push_str("</summary><ul class=\"issues\">");
        for file_issue in &series.file_issues {
            out.push_str("<li>");
            if let Some(file) = &file_issue.file {
                out.push_str(&format!("<code>{}</code>: ", esc(file)));
            } else {
                out.push_str(&format!(
                    "<span class=\"muted\">{}</span>: ",
                    esc(&file_issue.label)
                ));
            }
            out.push_str(&esc(&file_issue.message));
            if let Some(compression) = &file_issue.compression {
                out.push_str(&format!(" ({})", esc(compression)));
            }
            out.push_str("</li>");
        }
        out.push_str("</ul></details>");
    }
    if let Some(uri) = &series.thumbnail_data_uri {
        out.push_str("<figure class=\"thumb\">");
        out.push_str(&format!(
            "<img src=\"{}\" alt=\"{}\" loading=\"lazy\">",
            esc(uri),
            esc(pick(lang, "Vista previa de la serie", "Series preview"))
        ));
        out.push_str(&format!(
            "<figcaption>{}</figcaption>",
            esc(&series.thumbnail_warning)
        ));
        out.push_str("</figure>");
    } else {
        out.push_str(&format!(
            "<p class=\"muted\">{}</p>",
            pick(
                lang,
                "No hay vista previa disponible para esta serie.",
                "No preview is available for this series."
            )
        ));
    }
    out.push_str("</article>");
    out
}

fn render_study(study: &StudyReport, index: usize, lang: &str) -> String {
    let mut out = String::from("<section class=\"study-card\">");
    let heading = match lang {
        "es" => format!("Estudio {}", index + 1),
        _ => format!("Study {}", index + 1),
    };
    out.push_str(&format!("<h2>{}</h2>", esc(&heading)));
    if let Some(uid) = &study.uid {
        out.push_str(&format!(
            "<p class=\"muted\">UID: <code>{}</code></p>",
            esc(uid)
        ));
    }
    if let Some(description) = &study.description {
        out.push_str(&format!(
            "<p class=\"description\">{}</p>",
            esc(description)
        ));
    }
    out.push_str(&format!("<p>{}</p>", esc(&study.what_it_is)));
    out.push_str(&format!(
        "<p><strong>{}</strong> {}</p>",
        pick(lang, "Estado:", "Status:"),
        esc(&study.usable_reason)
    ));
    if study.identity_inconsistent {
        let fields = study
            .identity_inconsistent_fields
            .iter()
            .map(|field| match (field.as_str(), lang) {
                ("patient_name", "es") => "nombre del paciente",
                ("patient_name", _) => "patient name",
                ("patient_id", "es") => "ID de paciente",
                ("patient_id", _) => "patient ID",
                ("patient_birth_date", "es") => "fecha de nacimiento",
                ("patient_birth_date", _) => "date of birth",
                ("accession_number", "es") => "número de acceso",
                ("accession_number", _) => "accession number",
                (_, "es") => "campo de identificación",
                _ => "identification field",
            })
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!(
            "<p class=\"notice error\">{} {}</p>",
            pick(
                lang,
                "Datos de identificación incoherentes en el estudio:",
                "Inconsistent identification data in the study:"
            ),
            esc(&fields)
        ));
    }
    if !study.recommended_series_ids.is_empty() {
        out.push_str(&format!(
            "<p><strong>{}</strong> {}</p>",
            pick(
                lang,
                "Series recomendadas para 3D:",
                "Series recommended for 3D:"
            ),
            esc(&study.recommended_series_ids.join(", "))
        ));
    }
    out.push_str(&render_issues(&study.issues, lang));
    if !study.file_issues.is_empty() {
        out.push_str("<details><summary>");
        out.push_str(pick(lang, "Archivos con problemas", "Files with problems"));
        out.push_str("</summary><ul class=\"issues\">");
        for file_issue in &study.file_issues {
            out.push_str(&format!(
                "<li>{}: {}</li>",
                esc(file_issue.file.as_deref().unwrap_or(&file_issue.label)),
                esc(&file_issue.message)
            ));
        }
        out.push_str("</ul></details>");
    }
    for (series_index, series) in study.series.iter().enumerate() {
        out.push_str(&render_series(series, series_index, lang));
    }
    out.push_str("</section>");
    out
}

pub(crate) fn render_html(report: &DoctorReport) -> String {
    let lang = report.language.as_str();
    let title = pick(
        lang,
        "voxel doctor — comprobación de salud del estudio",
        "voxel doctor — study health check",
    );
    let mut out = String::new();
    out.push_str("<!doctype html>\n<html lang=\"");
    out.push_str(&esc(lang));
    out.push_str("\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str("<title>");
    out.push_str(&esc(title));
    out.push_str("</title>\n<style>");
    out.push_str(
        ":root{color-scheme:light dark;--bg:#f6f7f9;--card:#fff;--text:#17202a;--muted:#5b6770;--line:#d6dce1;--ok:#1b6e3a;--warn:#8a5a00;--err:#a32020}\
@media (prefers-color-scheme:dark){:root{--bg:#12161b;--card:#1b222a;--text:#e8edf1;--muted:#a9b4be;--line:#33404c;--ok:#6bd08e;--warn:#e5b95c;--err:#ff8a8a}}\
*{box-sizing:border-box}body{margin:0;padding:12px;background:var(--bg);color:var(--text);font:16px/1.5 system-ui,-apple-system,Segoe UI,Roboto,sans-serif}\
main{max-width:920px;margin:0 auto}h1{font-size:1.5rem;line-height:1.2}h2{font-size:1.25rem;margin:1.4rem 0 .6rem}h3{font-size:1.1rem;margin:.2rem 0 .6rem}\
.card,.study-card,.series-card{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:14px;margin:12px 0;overflow-wrap:anywhere}\
.notice{border-left:4px solid var(--warn);padding:8px 10px;background:color-mix(in srgb,var(--warn) 10%,transparent);border-radius:6px}\
.notice.error{border-left-color:var(--err);background:color-mix(in srgb,var(--err) 10%,transparent)}\
.muted{color:var(--muted)}.tag{display:inline-block;border:1px solid var(--line);border-radius:999px;padding:1px 8px;font-size:.85rem}\
.badge{display:inline-block;border-radius:999px;padding:1px 8px;font-size:.8rem;font-weight:600;color:#fff;background:var(--muted)}\
.badge.ok{background:var(--ok)}.badge.error{background:var(--err)}.badge.warning{background:var(--warn)}.badge.info{background:var(--muted)}\
ul{padding-left:1.2rem}li{margin:.3rem 0}code{font-size:.88em;word-break:break-all}pre{white-space:pre-wrap;overflow-wrap:anywhere;background:var(--bg);padding:12px;border-radius:8px;border:1px solid var(--line)}\
figure{margin:12px 0 0}img{display:block;max-width:100%;height:auto;border:1px solid var(--line);border-radius:8px;background:#000}figcaption{font-size:.85rem;color:var(--muted);margin-top:6px}\
.facts{font-size:.92rem;color:var(--muted)}details{margin-top:8px}.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:8px}.metric{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:10px}.metric b{display:block;font-size:1.3rem}\
@media(max-width:520px){body{padding:8px}.card,.study-card,.series-card{padding:10px;border-radius:10px}h1{font-size:1.3rem}.series-card{margin-left:0}}\
",
    );
    out.push_str("</style>\n</head>\n<body>\n<main>\n");
    out.push_str("<h1>");
    out.push_str(&esc(title));
    out.push_str("</h1>");
    out.push_str(&format!(
        "<p class=\"muted\">{}: {} · {}</p>",
        pick(lang, "Idioma", "Language"),
        esc(&report.language),
        esc(&report.input.kind)
    ));
    out.push_str(&format!(
        "<div class=\"notice\">{}</div>",
        esc(&report.disclaimers.medical)
    ));
    out.push_str(&format!(
        "<div class=\"notice\">{}</div>",
        esc(&report.disclaimers.no_interpretation)
    ));
    out.push_str(&format!(
        "<div class=\"notice\">{}</div>",
        esc(&report.disclaimers.completeness)
    ));
    out.push_str(&format!(
        "<div class=\"notice\">{}</div>",
        esc(&report.disclaimers.thumbnails)
    ));
    out.push_str(&format!(
        "<div class=\"notice\">{}</div>",
        esc(&report.disclaimers.privacy)
    ));

    out.push_str("<section class=\"card\">");
    out.push_str(&format!("<h2>{}</h2>", pick(lang, "Resumen", "Summary")));
    out.push_str(&format!("<p>{}</p>", esc(&report.summary.headline)));
    out.push_str("<div class=\"grid\">");
    let metrics = [
        (
            pick(lang, "Estudios", "Studies"),
            report.summary.study_count.to_string(),
        ),
        (
            pick(lang, "Series", "Series"),
            report.summary.series_count.to_string(),
        ),
        (
            pick(lang, "Series utilizables", "Usable series"),
            report.summary.usable_series_count.to_string(),
        ),
        (
            pick(lang, "Series no utilizables", "Unusable series"),
            report.summary.unusable_series_count.to_string(),
        ),
        (
            pick(lang, "Imágenes", "Images"),
            report.summary.image_file_count.to_string(),
        ),
        (
            pick(lang, "Contenido no DICOM", "Non-DICOM content"),
            report.summary.non_dicom_count.to_string(),
        ),
    ];
    for (label, value) in metrics {
        out.push_str(&format!(
            "<div class=\"metric\"><b>{}</b>{}</div>",
            esc(&value),
            esc(label)
        ));
    }
    out.push_str("</div>");
    if !report.recommended_for_3d_series.is_empty() {
        out.push_str(&format!(
            "<p><strong>{}</strong> {}</p>",
            pick(lang, "Mejor para trabajo 3D:", "Best for 3D work:"),
            esc(&report.recommended_for_3d_series.join(", "))
        ));
    } else {
        out.push_str(&format!(
            "<p><strong>{}</strong> {}</p>",
            pick(lang, "Trabajo 3D:", "3D work:"),
            pick(
                lang,
                "Ninguna serie es adecuada para 3D.",
                "No series is suitable for 3D."
            )
        ));
    }
    out.push_str("</section>");

    out.push_str("<section class=\"card\">");
    out.push_str(&format!(
        "<h2>{}</h2>",
        pick(lang, "Soporte y DICOMDIR", "Media and DICOMDIR")
    ));
    out.push_str(&format!(
        "<p>{}: {} · {}: {}</p>",
        pick(lang, "Tipo", "Kind"),
        esc(&report.media.kind),
        pick(lang, "Archivos", "Files"),
        report.media.file_count
    ));
    if let Some(zip) = &report.media.zip {
        out.push_str(&format!(
            "<p>{}: {} · {}: {}</p>",
            pick(lang, "Entradas ZIP", "ZIP entries"),
            zip.entry_count,
            pick(lang, "Entradas no seguras", "Unsafe entries"),
            zip.unsafe_entries.len()
        ));
        out.push_str(&render_path_entries(
            &zip.unsafe_entries,
            lang,
            pick(lang, "No hay entradas no seguras.", "No unsafe entries."),
        ));
    }
    if let Some(dir) = &report.media.dicomdir {
        out.push_str(&format!("<h3>{}</h3>", pick(lang, "DICOMDIR", "DICOMDIR")));
        out.push_str(&format!(
            "<p>{}: {} · {}: {} · {}: {}</p>",
            pick(lang, "Referenciados", "Referenced"),
            dir.referenced_count,
            pick(lang, "Presentes", "Present"),
            dir.present_referenced_count,
            pick(lang, "Faltantes", "Missing"),
            dir.missing_count
        ));
        out.push_str(&format!(
            "<p><strong>{}</strong></p>",
            pick(
                lang,
                "Archivos faltantes referenciados",
                "Missing referenced files"
            )
        ));
        out.push_str(&render_path_entries(
            &dir.missing,
            lang,
            pick(lang, "Ninguno.", "None."),
        ));
        out.push_str(&format!(
            "<p><strong>{}</strong></p>",
            pick(
                lang,
                "Archivos presentes no referenciados",
                "Present but unreferenced files"
            )
        ));
        out.push_str(&render_path_entries(
            &dir.unreferenced,
            lang,
            pick(lang, "Ninguno.", "None."),
        ));
    }
    out.push_str(&render_issues(&report.media.problems, lang));
    out.push_str("</section>");

    if !report.non_dicom.is_empty() {
        out.push_str("<section class=\"card\">");
        out.push_str(&format!(
            "<h2>{}</h2>",
            pick(lang, "Contenido no DICOM", "Non-DICOM content")
        ));
        out.push_str("<ul>");
        for entry in &report.non_dicom {
            out.push_str("<li>");
            out.push_str(&format!(
                "<span class=\"tag\">{}</span> ",
                esc(&entry.category)
            ));
            if let Some(file) = &entry.file {
                out.push_str(&format!("<code>{}</code> ", esc(file)));
            }
            out.push_str(&esc(&entry.message));
            out.push_str("</li>");
        }
        out.push_str("</ul></section>");
    }

    if !report.issues.is_empty() {
        out.push_str("<section class=\"card\">");
        out.push_str(&format!(
            "<h2>{}</h2>",
            pick(lang, "Otros problemas", "Other problems")
        ));
        out.push_str(&render_issues(&report.issues, lang));
        out.push_str("</section>");
    }

    for (index, study) in report.studies.iter().enumerate() {
        out.push_str(&render_study(study, index, lang));
    }

    out.push_str("<section class=\"card\">");
    out.push_str(&format!(
        "<h2>{}</h2>",
        pick(lang, "Solicitud lista para enviar", "Ready-to-send request")
    ));
    out.push_str("<pre>");
    out.push_str(&esc(&report.request_text));
    out.push_str("</pre></section>");
    out.push_str(&format!(
        "<footer class=\"muted\"><p>{}</p></footer>",
        esc(&report.disclaimers.completeness)
    ));
    out.push_str("</main>\n</body>\n</html>\n");
    out
}
