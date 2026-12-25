use std::collections::BTreeSet;

use super::{DoctorReport, Issue, MediaPathEntry, SeriesReport};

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

fn is_problem(issue: &Issue) -> bool {
    issue.severity == "error" || issue.severity == "warning"
}

fn collect_problems(report: &DoctorReport, lang: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut push = |text: String| {
        if seen.insert(text.clone()) {
            out.push(text);
        }
    };
    for issue in report
        .media
        .problems
        .iter()
        .filter(|issue| is_problem(issue))
    {
        push(issue.message.clone());
    }
    for issue in report.issues.iter().filter(|issue| is_problem(issue)) {
        push(issue.message.clone());
    }
    for (study_index, study) in report.studies.iter().enumerate() {
        let study_label = match lang {
            "es" => format!("Estudio {}", study_index + 1),
            _ => format!("Study {}", study_index + 1),
        };
        for issue in study.issues.iter().filter(|issue| is_problem(issue)) {
            push(format!("{study_label}: {}", issue.message));
        }
        for series in &study.series {
            for issue in series.issues.iter().filter(|issue| is_problem(issue)) {
                push(format!("{}: {}", series.plain_name, issue.message));
            }
        }
    }
    out
}

fn render_series_card(series: &SeriesReport, lang: &str) -> String {
    let mut out = String::new();
    out.push_str("<article class=\"series-card\">");
    out.push_str(&format!("<h3>{}</h3>", esc(&series.plain_name)));
    out.push_str(&format!(
        "<p class=\"badges\"><span class=\"badge\">{}</span> <span class=\"tag\">{}</span></p>",
        esc(&series.status),
        esc(&series.role)
    ));
    out.push_str(&format!(
        "<p class=\"series-reason\">{}</p>",
        esc(&series.usable_reason)
    ));
    if let Some(description) = &series.description {
        out.push_str(&format!(
            "<p class=\"description\">{}</p>",
            esc(description)
        ));
    }
    if let Some(uri) = &series.thumbnail_data_uri {
        out.push_str("<figure class=\"thumb\">");
        out.push_str(&format!(
            "<img src=\"{}\" alt=\"{}\" loading=\"lazy\">",
            esc(uri),
            esc(&series.plain_name)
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

fn render_path_entries(entries: &[MediaPathEntry]) -> String {
    let mut out = String::from("<ul class=\"paths\">");
    for entry in entries {
        out.push_str("<li>");
        if let Some(file) = &entry.file {
            out.push_str(&format!("<code>{}</code>", esc(file)));
        } else {
            out.push_str(&esc(&entry.label));
        }
        out.push_str("</li>");
    }
    out.push_str("</ul>");
    out
}

fn render_issue_messages(issues: &[Issue]) -> String {
    if issues.is_empty() {
        return String::new();
    }
    let mut out = String::from("<ul class=\"issues\">");
    for issue in issues {
        out.push_str(&format!("<li>{}</li>", esc(&issue.message)));
    }
    out.push_str("</ul>");
    out
}

fn count_item(lang: &str, count: usize, es: &'static str, en: &'static str) -> Option<String> {
    (count > 0).then(|| format!("{}: {count}", pick(lang, es, en)))
}

fn render_technical(report: &DoctorReport, lang: &str) -> String {
    let mut sections = Vec::new();
    let mut input_items = Vec::new();
    if let Some(item) = count_item(lang, report.input.file_count, "Archivos", "Files") {
        input_items.push(item);
    }
    for item in [
        count_item(lang, report.summary.study_count, "Estudios", "Studies"),
        count_item(lang, report.summary.series_count, "Series", "Series"),
        count_item(lang, report.summary.image_file_count, "Imágenes", "Images"),
    ]
    .into_iter()
    .flatten()
    {
        input_items.push(item);
    }
    if input_items.is_empty() {
        input_items
            .push(pick(lang, "No se encontraron archivos.", "No files were found.").to_string());
    }
    sections.push(format!(
        "<p><strong>{}</strong> {}</p>",
        pick(lang, "Soporte:", "Media:"),
        esc(&input_items.join(" · "))
    ));
    if let Some(zip) = &report.media.zip {
        let mut zip_items = Vec::new();
        if zip.entry_count > 0 {
            zip_items.push(format!(
                "{}: {}",
                pick(lang, "Entradas ZIP", "ZIP entries"),
                zip.entry_count
            ));
        }
        if !zip_items.is_empty() {
            sections.push(format!("<p>{}</p>", esc(&zip_items.join(" · "))));
        }
        if !zip.unsafe_entries.is_empty() {
            sections.push(format!(
                "<p><strong>{}</strong></p>{}",
                pick(lang, "Entradas ZIP bloqueadas", "Blocked ZIP entries"),
                render_path_entries(&zip.unsafe_entries)
            ));
        }
    }
    if let Some(dir) = &report.media.dicomdir {
        let mut lines = Vec::new();
        if dir.referenced_count > 0 {
            lines.push(format!(
                "{}: {}",
                pick(lang, "Referenciados por DICOMDIR", "Referenced by DICOMDIR"),
                dir.referenced_count
            ));
        }
        if dir.present_referenced_count > 0 {
            lines.push(format!(
                "{}: {}",
                pick(lang, "Presentes", "Present"),
                dir.present_referenced_count
            ));
        }
        if !lines.is_empty() {
            sections.push(format!("<p>{}</p>", esc(&lines.join(" · "))));
        }
        if let Some(path) = &dir.path {
            sections.push(format!("<p><code>{}</code></p>", esc(path)));
        }
        if !dir.missing.is_empty() {
            sections.push(format!(
                "<p><strong>{}</strong></p>{}",
                pick(
                    lang,
                    "Archivos faltantes de DICOMDIR",
                    "Missing DICOMDIR files"
                ),
                render_path_entries(&dir.missing)
            ));
        }
        if !dir.unreferenced.is_empty() {
            sections.push(format!(
                "<p><strong>{}</strong></p>{}",
                pick(
                    lang,
                    "Archivos presentes no referenciados",
                    "Present but unreferenced files"
                ),
                render_path_entries(&dir.unreferenced)
            ));
        }
    }
    if !report.media.problems.is_empty() {
        sections.push(format!(
            "<p><strong>{}</strong></p>{}",
            pick(lang, "Problemas del soporte", "Media problems"),
            render_issue_messages(&report.media.problems)
        ));
    }
    if !report.non_dicom.is_empty() {
        let mut out = String::from("<p><strong>");
        out.push_str(pick(lang, "Contenido que no es DICOM", "Non-DICOM content"));
        out.push_str("</strong></p><ul>");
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
        out.push_str("</ul>");
        sections.push(out);
    }
    if !report.issues.is_empty() {
        sections.push(format!(
            "<p><strong>{}</strong></p>{}",
            pick(lang, "Otros problemas", "Other problems"),
            render_issue_messages(&report.issues)
        ));
    }
    for (study_index, study) in report.studies.iter().enumerate() {
        let mut out = String::from("<div class=\"technical-study\">");
        out.push_str(&format!(
            "<p><strong>{}</strong></p>",
            match lang {
                "es" => format!("Estudio {}", study_index + 1),
                _ => format!("Study {}", study_index + 1),
            }
        ));
        if let Some(uid) = &study.uid {
            out.push_str(&format!("<p>UID: <code>{}</code></p>", esc(uid)));
        }
        if let Some(item) = count_item(
            lang,
            study.image_count,
            "Imágenes del estudio",
            "Study images",
        ) {
            out.push_str(&format!("<p>{}</p>", esc(&item)));
        }
        for series in &study.series {
            out.push_str(&format!(
                "<p><strong>{}</strong></p>",
                esc(&series.plain_name)
            ));
            out.push_str(&format!("<p>UID: <code>{}</code></p>", esc(&series.uid)));
            let mut facts = Vec::new();
            if let Some(item) = count_item(lang, series.image_count, "Imágenes", "Images") {
                facts.push(item);
            }
            if let Some(item) = count_item(lang, series.file_count, "Archivos", "Files") {
                facts.push(item);
            }
            if let (Some(rows), Some(cols)) = (series.rows, series.cols) {
                facts.push(format!("{rows}×{cols}"));
            }
            if let Some(spacing) = series.spacing_mm
                && spacing.iter().any(|value| *value > 0.0)
            {
                facts.push(format!(
                    "{}: {} × {} × {} mm",
                    pick(lang, "Espaciado", "Spacing"),
                    spacing[0],
                    spacing[1],
                    spacing[2]
                ));
            }
            if !facts.is_empty() {
                out.push_str(&format!("<p>{}</p>", esc(&facts.join(" · "))));
            }
            if !series.issues.is_empty() {
                out.push_str(&render_issue_messages(&series.issues));
            }
            if !series.file_issues.is_empty() {
                out.push_str(&render_file_issues(&series.file_issues, lang));
            }
        }
        out.push_str("</div>");
        sections.push(out);
    }
    format!(
        "<details class=\"technical\"><summary>{}</summary>{}</details>",
        pick(lang, "Detalles técnicos", "Technical details"),
        sections.join("")
    )
}

fn render_file_issues(issues: &[super::FileIssue], lang: &str) -> String {
    let mut out = String::from("<ul class=\"issues\">");
    for issue in issues {
        out.push_str("<li>");
        if let Some(file) = &issue.file {
            out.push_str(&format!("<code>{}</code>: ", esc(file)));
        } else {
            out.push_str(&format!("{}: ", esc(&issue.label)));
        }
        out.push_str(&esc(&issue.message));
        if let Some(compression) = &issue.compression {
            out.push_str(&format!(" ({})", esc(compression)));
        }
        out.push_str("</li>");
    }
    out.push_str("</ul>");
    let _ = lang;
    out
}

pub(crate) fn render_html(report: &DoctorReport) -> String {
    let lang = report.language.as_str();
    let title = pick(
        lang,
        "voxel doctor — comprobación del estudio",
        "voxel doctor — study check",
    );
    let top_line = pick(
        lang,
        "No es un dispositivo médico. La integridad total no se puede confirmar.",
        "Not a medical device. Full completeness cannot be confirmed.",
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
main{max-width:920px;margin:0 auto}h1{font-size:1.4rem;line-height:1.2;margin:0 0 6px}h2{font-size:1.2rem;margin:1.2rem 0 .5rem}h3{font-size:1.1rem;margin:.1rem 0 .5rem}\
.topline{font-size:.85rem;color:var(--muted);margin:0 0 12px}.card,.series-card{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:14px;margin:12px 0;overflow-wrap:anywhere}\
.verdict-card{border-left:5px solid var(--warn)}.verdict-label{font-size:.85rem;font-weight:700;color:var(--warn);margin:0 0 4px}.verdict{margin:0;font-size:1.1rem;font-weight:600}\
.muted{color:var(--muted)}.tag{display:inline-block;border:1px solid var(--line);border-radius:999px;padding:1px 8px;font-size:.85rem}\
.badge{display:inline-block;border-radius:999px;padding:1px 8px;font-size:.8rem;font-weight:600;color:#fff;background:var(--muted)}\
ul{padding-left:1.2rem}li{margin:.3rem 0}code{font-size:.88em;word-break:break-all}textarea{width:100%;min-height:230px;font:inherit;padding:10px;border-radius:8px;border:1px solid var(--line);background:var(--bg);color:var(--text);resize:vertical}\
button{font:inherit;padding:10px 14px;border-radius:10px;border:1px solid var(--line);background:var(--ok);color:#fff;font-weight:600;margin-top:8px}\
.copy-row{display:flex;align-items:center;gap:10px;flex-wrap:wrap}.status-text{font-size:.9rem;color:var(--muted)}\
figure{margin:12px 0 0}img{display:block;max-width:100%;height:auto;border:1px solid var(--line);border-radius:8px;background:#000}figcaption{font-size:.85rem;color:var(--muted);margin-top:6px}\
details{margin:14px 0;background:var(--card);border:1px solid var(--line);border-radius:10px;padding:10px}summary{cursor:pointer;font-weight:600}\
footer{font-size:.85rem;color:var(--muted);margin:16px 0 8px}footer p{margin:.35rem 0}.series-reason{margin:.4rem 0 0}\
@media(max-width:520px){body{padding:8px}.card,.series-card{padding:10px;border-radius:10px}h1{font-size:1.25rem}}\
",
    );
    out.push_str("</style>\n</head>\n<body>\n<main>\n");
    out.push_str("<h1>");
    out.push_str(&esc(title));
    out.push_str("</h1>\n");
    out.push_str(&format!("<p class=\"topline\">{}</p>\n", esc(top_line)));
    out.push_str("<section class=\"card verdict-card\">");
    out.push_str(&format!(
        "<p class=\"verdict-label\">{}</p>",
        esc(&report.verdict_level)
    ));
    out.push_str(&format!(
        "<p class=\"verdict\">{}</p>",
        esc(&report.verdict)
    ));
    out.push_str("</section>\n");

    let problems = collect_problems(report, lang);
    out.push_str("<section class=\"card\">");
    out.push_str(&format!(
        "<h2>{}</h2>",
        pick(lang, "Qué está mal", "What is wrong")
    ));
    if problems.is_empty() {
        out.push_str(&format!(
            "<p>{}</p>",
            pick(
                lang,
                "No se encontraron problemas en lo que se puede comprobar.",
                "No problems were found in what can be checked."
            )
        ));
    } else {
        out.push_str("<ul class=\"problems\">");
        for problem in &problems {
            out.push_str(&format!("<li>{}</li>", esc(problem)));
        }
        out.push_str("</ul>");
    }
    out.push_str("</section>\n");

    out.push_str("<section class=\"card\">");
    out.push_str(&format!(
        "<h2>{}</h2>",
        pick(lang, "Qué hacer", "What to do")
    ));
    out.push_str(&format!(
        "<p>{}</p>",
        pick(
            lang,
            "Copie y envíe este texto al centro emisor para pedir una copia correcta.",
            "Copy and send this text to the issuing centre to request a correct copy."
        )
    ));
    out.push_str(&format!(
        "<textarea id=\"request-text\" readonly aria-label=\"{}\">{}</textarea>",
        esc(pick(
            lang,
            "Solicitud para el centro emisor",
            "Request to the issuing centre"
        )),
        esc(&report.request_text)
    ));
    out.push_str("<div class=\"copy-row\">");
    out.push_str(&format!(
        "<button type=\"button\" id=\"copy-request\" data-copied=\"{}\">{}</button><span id=\"copy-status\" class=\"status-text\" aria-live=\"polite\"></span>",
        esc(pick(lang, "Copiado", "Copied")),
        esc(pick(lang, "Copiar solicitud", "Copy request"))
    ));
    out.push_str("</div></section>\n");

    let series_cards: Vec<&SeriesReport> = report
        .studies
        .iter()
        .flat_map(|study| &study.series)
        .collect();
    if !series_cards.is_empty() {
        out.push_str("<section class=\"card\">");
        out.push_str(&format!(
            "<h2>{}</h2>",
            pick(lang, "Qué hay dentro", "What is inside")
        ));
        for series in series_cards {
            out.push_str(&render_series_card(series, lang));
        }
        if !report.non_dicom.is_empty() {
            let mut cats = BTreeSet::new();
            for entry in &report.non_dicom {
                cats.insert(entry.category.clone());
            }
            let list: Vec<String> = cats.into_iter().collect();
            out.push_str(&format!(
                "<p class=\"muted\">{} {}</p>",
                pick(
                    lang,
                    "También hay archivos que no son imagen:",
                    "There are also non-image files:"
                ),
                esc(&list.join(", "))
            ));
        }
        out.push_str("</section>\n");
    }

    out.push_str(&render_technical(report, lang));
    out.push('\n');
    out.push_str("<footer>");
    out.push_str(&format!(
        "<p>{} {}</p>",
        esc(&report.disclaimers.medical),
        esc(&report.disclaimers.no_interpretation)
    ));
    out.push_str(&format!(
        "<p>{} {}</p>",
        esc(&report.disclaimers.completeness),
        esc(&report.disclaimers.thumbnails)
    ));
    out.push_str(&format!("<p>{}</p>", esc(&report.disclaimers.privacy)));
    out.push_str("</footer>\n");
    out.push_str(
        "<script>(function(){var b=document.getElementById('copy-request');var t=document.getElementById('request-text');var s=document.getElementById('copy-status');if(!b||!t)return;b.addEventListener('click',function(){var text=t.value;var done=function(){if(s)s.textContent=b.getAttribute('data-copied')||'';};var fallback=function(){t.focus();t.select();try{document.execCommand('copy');}catch(e){}done();};if(navigator.clipboard&&navigator.clipboard.writeText){navigator.clipboard.writeText(text).then(done,fallback);}else{fallback();}});})();</script>\n",
    );
    out.push_str("</main>\n</body>\n</html>\n");
    out
}
