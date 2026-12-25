//! The report as one HTML file that needs nothing else.

use std::fmt::Write;

use super::report::finding_lines;
use super::text::{count, images};
use super::{
    DoctorReport, FileIssue, Issue, Language, MediaPathEntry, SeriesReport, Severity, Status,
    StudyReport,
};

/// Series shown open in each study; the rest is one click away.
const SERIES_SHOWN: usize = 4;
/// Studies shown open.
const STUDIES_SHOWN: usize = 3;
/// Longest list of files; nobody reads further.
const LIST_LIMIT: usize = 100;

const STYLE: &str = "
:root{color-scheme:light dark;--bg:#f5f6f8;--card:#fff;--text:#17202a;--muted:#56626c;--line:#d8dee4;--ok:#1b6e3a;--notice:#8a5a00;--bad:#a32020;--button:#1d4f91}
@media (prefers-color-scheme:dark){:root{--bg:#12161b;--card:#1b222a;--text:#e8edf1;--muted:#a9b4be;--line:#33404c;--ok:#6bd08e;--notice:#e5b95c;--bad:#ff8a8a;--button:#2f6db8}}
*{box-sizing:border-box}
body{margin:0;padding:16px;background:var(--bg);color:var(--text);font:16px/1.5 system-ui,-apple-system,Segoe UI,Roboto,sans-serif;overflow-wrap:anywhere}
main{max-width:880px;margin:0 auto}
h1{font-size:1rem;font-weight:600;color:var(--muted);margin:0 0 10px}
h2{font-size:1.2rem;margin:0 0 8px}h3{font-size:1.1rem;margin:20px 0 4px}h4{font-size:1rem;margin:0}
p{margin:6px 0}ul{margin:6px 0;padding-left:1.3rem}li{margin:4px 0}
.card{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:16px;margin:12px 0}
.ok{--tone:var(--ok)}.notice{--tone:var(--notice)}.bad{--tone:var(--bad)}.info{--tone:var(--muted)}
.verdict-card{border-left:6px solid var(--tone)}
.level{color:var(--tone);font-size:1.35rem;font-weight:700;line-height:1.3;margin:0}
.verdict{font-size:1.1rem;margin:4px 0 0}
.limits{font-size:.9rem;opacity:.8;margin:10px 0 0}
.muted{color:var(--muted);font-size:.9rem}
.series-card{display:flex;gap:14px;padding:14px 0;border-top:1px solid var(--line)}
.series-card .text{flex:1;min-width:0}
.thumb{flex:0 0 150px;height:150px;display:flex;align-items:center;justify-content:center;background:#000;border-radius:8px;overflow:hidden}
.thumb img{max-width:150px;max-height:150px;display:block}
.thumb.none{background:none;border:1px dashed var(--line);color:var(--muted);font-size:.85rem;text-align:center;padding:8px}
.rest .thumb{flex-basis:72px;height:72px}.rest .thumb img{max-width:72px;max-height:72px}.rest .thumb.none{font-size:.7rem;padding:2px}
.tag{display:inline-block;border:1px solid var(--line);border-radius:999px;padding:0 9px;font-size:.85rem;color:var(--muted)}
.tag.state{border-color:var(--tone);color:var(--tone)}.tag.best{border-color:var(--ok);color:var(--ok);font-weight:600}
.findings{list-style:none;padding:0}.findings li{padding-left:1.4rem;text-indent:-1.4rem}.findings .icon{display:inline-block;width:1.4rem;text-indent:0;color:var(--tone)}
textarea{width:100%;height:22rem;font:inherit;padding:10px;border-radius:8px;border:1px solid var(--line);background:var(--bg);color:var(--text);resize:vertical}
button{font:inherit;font-weight:600;padding:10px 16px;border:0;border-radius:8px;background:var(--button);color:#fff;cursor:pointer}
details{margin:12px 0}summary{cursor:pointer;font-weight:600;padding:4px 0}
code{font-size:.88em}footer{color:var(--muted);font-size:.85rem;margin:16px 4px}
@media(max-width:520px){body{padding:8px}.card{padding:12px}.series-card{flex-direction:column}.rest .series-card{flex-direction:row}}
";

const SCRIPT: &str = "(function(){var b=document.getElementById('copy-request'),t=document.getElementById('request-text'),s=document.getElementById('copy-status');if(!b||!t)return;function say(ok){s.textContent=b.getAttribute(ok?'data-copied':'data-failed')}function old(){t.focus();t.select();var ok=false;try{ok=document.execCommand('copy')}catch(e){}say(ok)}b.addEventListener('click',function(){if(navigator.clipboard&&navigator.clipboard.writeText){navigator.clipboard.writeText(t.value).then(function(){say(true)},old)}else{old()}})})();";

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

/// CSS class and symbol; never colour alone.
fn tone(status: Status) -> (&'static str, &'static str) {
    match status {
        Status::Ok => ("ok", "✔"),
        Status::Notice | Status::Unchecked => ("notice", "!"),
        Status::Problem | Status::Unusable => ("bad", "✖"),
        Status::NoStudies => ("info", ""),
    }
}

fn severity_tone(severity: Severity) -> (&'static str, &'static str) {
    match severity {
        Severity::Defect => ("bad", "✖"),
        Severity::Notice => ("notice", "!"),
        Severity::Info => ("info", "·"),
    }
}

struct Page {
    lang: Language,
    out: String,
}

impl Page {
    fn raw(&mut self, html: &str) {
        self.out.push_str(html);
    }

    fn element(&mut self, open: &str, text: &str) {
        let name = open.split(' ').next().unwrap_or(open);
        // Writing to a String cannot fail.
        let _ = write!(self.out, "<{open}>{}</{name}>", esc(text));
    }

    fn pick(&self, es: &'static str, en: &'static str) -> &'static str {
        self.lang.pick(es, en)
    }

    fn findings<'a>(&mut self, items: impl Iterator<Item = (Severity, &'a str)>) {
        self.raw("<ul class=\"findings\">");
        for (severity, message) in items {
            let (class, icon) = severity_tone(severity);
            let _ = write!(
                self.out,
                "<li class=\"{class}\"><span class=\"icon\" aria-hidden=\"true\">{icon}</span>{}</li>",
                esc(message)
            );
        }
        self.raw("</ul>");
    }

    fn list<T>(&mut self, items: &[T], mut item: impl FnMut(&mut Self, &T)) {
        self.raw("<ul>");
        for entry in items.iter().take(LIST_LIMIT) {
            self.raw("<li>");
            item(self, entry);
            self.raw("</li>");
        }
        if let Some(more) = items.len().checked_sub(LIST_LIMIT).filter(|more| *more > 0) {
            let text = match self.lang {
                Language::Es => format!("… y {more} más."),
                Language::En => format!("… and {more} more."),
            };
            self.element("li", &text);
        }
        self.raw("</ul>");
    }

    fn findings_section(&mut self, report: &DoctorReport, severity: Severity, title: &str) {
        let lines = finding_lines(self.lang, &report.issues, &report.studies, severity);
        if lines.is_empty() {
            return;
        }
        self.raw("<section class=\"card\">");
        self.element("h2", title);
        self.findings(lines.iter().map(|line| (severity, line.as_str())));
        self.raw("</section>\n");
    }

    fn what_to_do(&mut self, report: &DoctorReport) {
        if report.what_to_do.is_empty() {
            return;
        }
        self.raw("<section class=\"card\">");
        self.element("h2", self.pick("Qué hacer", "What to do"));
        for advice in &report.what_to_do {
            self.element("p", advice);
        }
        if !report.request_text.is_empty() {
            let _ = write!(
                self.out,
                "<textarea id=\"request-text\" spellcheck=\"false\" aria-label=\"{}\">{}</textarea><p><button type=\"button\" id=\"copy-request\" data-copied=\"{}\" data-failed=\"{}\">{}</button> <span id=\"copy-status\" class=\"muted\" aria-live=\"polite\"></span></p>",
                self.lang.pick(
                    "Texto para pedir otra copia",
                    "Text to ask for another copy"
                ),
                esc(&report.request_text),
                self.lang.pick("Copiado", "Copied"),
                self.lang.pick(
                    "No se ha podido copiar: seleccione el texto y pulse Ctrl+C.",
                    "Could not copy: select the text and press Ctrl+C."
                ),
                self.lang.pick("Copiar solicitud", "Copy request"),
            );
        }
        self.raw("</section>\n");
    }

    fn how_to_view(&mut self, report: &DoctorReport) {
        if report.how_to_view.is_empty() {
            return;
        }
        self.raw("<section class=\"card\">");
        self.element(
            "h2",
            self.pick("Cómo ver las imágenes", "How to see the images"),
        );
        for advice in &report.how_to_view {
            self.element("p", advice);
        }
        self.raw("</section>\n");
    }

    fn series_card(&mut self, series: &SeriesReport, several_volumes: bool) {
        self.raw("<article class=\"series-card\">");
        match &series.thumbnail_data_uri {
            Some(uri) => {
                let _ = write!(
                    self.out,
                    "<div class=\"thumb\"><img src=\"{}\" alt=\"{}\"></div>",
                    esc(uri),
                    esc(&series.plain_name)
                );
            }
            None => self.element(
                "div class=\"thumb none\"",
                self.pick("Sin vista previa", "No preview"),
            ),
        }
        self.raw("<div class=\"text\">");
        self.element("h4", &series.plain_name);
        self.raw("<p>");
        if series.preferred_for_3d && several_volumes {
            self.element(
                "span class=\"tag best\"",
                self.pick("Mejor para 3D", "Best for 3D"),
            );
            self.raw(" ");
        }
        self.element("span class=\"tag\"", &series.role);
        if series.status_code != Status::Ok {
            let (class, icon) = tone(series.status_code);
            self.raw(" ");
            self.element(
                &format!("span class=\"tag state {class}\""),
                &format!("{icon} {}", series.status),
            );
        }
        self.raw("</p>");
        if let Some(description) = &series.description {
            self.element("p class=\"muted\"", description);
        }
        self.element("p", &series.usable_reason);
        if !series.issues.is_empty() {
            self.findings(
                series
                    .issues
                    .iter()
                    .map(|issue| (issue.severity, issue.message.as_str())),
            );
        }
        self.raw("</div></article>");
    }

    fn study(&mut self, study: &StudyReport, title: Option<String>) {
        if let Some(title) = title {
            self.element("h3", &title);
        }
        self.element("p class=\"muted\"", &study.what_it_is);
        if let Some(description) = &study.description {
            self.element("p class=\"muted\"", description);
        }
        if !study.issues.is_empty() {
            self.findings(
                study
                    .issues
                    .iter()
                    .map(|issue| (issue.severity, issue.message.as_str())),
            );
        }
        let several_volumes = study.series.iter().filter(|s| s.use_for_3d).count() > 1;
        let (shown, rest) = study.series.split_at(SERIES_SHOWN.min(study.series.len()));
        for series in shown {
            self.series_card(series, several_volumes);
        }
        if rest.is_empty() {
            return;
        }
        let mut summary = count(
            self.lang,
            rest.len(),
            ("serie más", "series más"),
            ("more series", "more series"),
        );
        let bad = rest
            .iter()
            .filter(|series| matches!(series.status_code, Status::Problem | Status::Unusable))
            .count();
        if bad > 0 {
            summary.push_str(&match self.lang {
                Language::Es => format!(" ({bad} con problemas)"),
                Language::En => format!(" ({bad} with problems)"),
            });
        }
        self.raw("<details class=\"rest\">");
        self.element("summary", &summary);
        for series in rest {
            self.series_card(series, several_volumes);
        }
        self.raw("</details>");
    }

    fn contents(&mut self, report: &DoctorReport) {
        if report.studies.is_empty() {
            return;
        }
        self.raw("<section class=\"card\">");
        self.element("h2", self.pick("Qué hay dentro", "What is inside"));
        self.element(
            "p class=\"muted\"",
            self.pick(
                "Cada serie es un grupo de imágenes tomadas seguidas. En un TAC o una resonancia, cada imagen es un corte: una rebanada fina del cuerpo.",
                "Each series is a group of images taken in a row. In a CT or MRI scan each image is a slice: a thin cut of the body.",
            ),
        );
        let lang = self.lang;
        let title = |index: usize| match lang {
            Language::Es => format!("Estudio {}", index + 1),
            Language::En => format!("Study {}", index + 1),
        };
        if let [only] = report.studies.as_slice() {
            self.study(only, None);
        } else {
            for (index, study) in report.studies.iter().enumerate() {
                let title = title(index);
                if index < STUDIES_SHOWN {
                    self.study(study, Some(title));
                } else {
                    self.raw("<details>");
                    self.element("summary", &format!("{title} · {}", study.what_it_is));
                    self.study(study, None);
                    self.raw("</details>");
                }
            }
        }
        self.raw("</section>\n");
    }

    fn paths(&mut self, title: &str, entries: &[MediaPathEntry]) {
        if entries.is_empty() {
            return;
        }
        self.element("p", title);
        self.list(entries, |page, entry| match &entry.file {
            Some(file) => page.element("code", file),
            None => page.raw(&esc(&entry.label)),
        });
    }

    fn file_issues(&mut self, issues: &[FileIssue]) {
        if issues.is_empty() {
            return;
        }
        self.list(issues, |page, issue| {
            match &issue.file {
                Some(file) => page.element("code", file),
                None => page.raw(&esc(&issue.label)),
            }
            page.raw(": ");
            page.raw(&esc(&issue.message));
            if let Some(compression) = &issue.compression {
                page.raw(&esc(&format!(" ({compression})")));
            }
        });
    }

    fn technical(&mut self, report: &DoctorReport) {
        let lang = self.lang;
        self.raw("<details class=\"card technical\">");
        self.element(
            "summary",
            self.pick("Detalles técnicos", "Technical details"),
        );
        let mut facts = vec![count(
            lang,
            report.input.file_count,
            ("archivo", "archivos"),
            ("file", "files"),
        )];
        if let Some(index) = &report.media.dicomdir {
            facts.push(match lang {
                Language::Es => format!(
                    "el DICOMDIR nombra {} y están {}",
                    index.referenced_count, index.present_referenced_count
                ),
                Language::En => format!(
                    "the DICOMDIR names {}, of which {} are present",
                    index.referenced_count, index.present_referenced_count
                ),
            });
        }
        self.element("p", &format!("{}.", facts.join("; ")));
        if let Some(index) = &report.media.dicomdir {
            self.paths(
                self.pick("Faltan (según el DICOMDIR):", "Missing (by the DICOMDIR):"),
                &index.missing,
            );
            self.paths(
                self.pick(
                    "Están, pero el DICOMDIR no las nombra:",
                    "Present, but not in the DICOMDIR:",
                ),
                &index.unreferenced,
            );
        }
        if let Some(zip) = &report.media.zip {
            self.paths(
                self.pick("Archivos del ZIP no abiertos:", "ZIP files not opened:"),
                &zip.unsafe_entries,
            );
        }
        if !report.non_dicom.is_empty() {
            self.element(
                "p",
                self.pick("Archivos que no son DICOM:", "Files that are not DICOM:"),
            );
            // The ones that matter first.
            let mut entries: Vec<_> = report.non_dicom.iter().collect();
            entries.sort_by_key(|entry| !entry.suspicious);
            self.list(&entries, |page, entry| {
                match &entry.file {
                    Some(file) => page.element("code", file),
                    None => page.raw(&esc(&entry.label)),
                }
                page.raw(&esc(&format!(" — {}. {}", entry.category, entry.message)));
            });
        }
        for study in &report.studies {
            let mut title = study.what_it_is.clone();
            if let Some(uid) = study.uid.as_ref().filter(|_| !report.uids_replaced) {
                title.push_str(&format!(" · UID {uid}"));
            }
            self.element("p", &title);
            self.file_issues(&study.file_issues);
            self.raw("<ul>");
            for series in &study.series {
                let mut facts = vec![
                    format!("{} ({})", series.plain_name, series.role),
                    images(lang, series.image_count),
                ];
                if let (Some(rows), Some(cols)) = (series.rows, series.cols) {
                    facts.push(format!("{cols}×{rows}"));
                }
                if let Some([slice, row, col]) = series.spacing_mm {
                    facts.push(format!("{col:.3}×{row:.3}×{slice:.3} mm"));
                }
                if !report.uids_replaced {
                    facts.push(format!("UID {}", series.uid));
                }
                self.raw("<li>");
                self.raw(&esc(&facts.join(" · ")));
                self.file_issues(&series.file_issues);
                self.raw("</li>");
            }
            self.raw("</ul>");
        }
        self.raw("</details>\n");
    }

    fn footer(&mut self, report: &DoctorReport) {
        let texts = &report.disclaimers;
        self.raw("<footer>");
        self.element(
            "p",
            self.pick(
                "Este informe contiene imágenes del paciente. Guárdelo y compártalo como un documento médico.",
                "This report contains images of the patient. Keep and share it as a medical document.",
            ),
        );
        for text in [
            format!("{} {}", texts.thumbnails, texts.privacy),
            format!("{} {}", texts.medical, texts.no_interpretation),
            texts.completeness.clone(),
        ] {
            self.element("p", &text);
        }
        self.raw("</footer>\n");
    }
}

pub(crate) fn render_html(report: &DoctorReport) -> String {
    let lang = Language::parse(&report.language).unwrap_or(Language::Es);
    let mut page = Page {
        lang,
        out: String::new(),
    };
    let title = page.pick("Comprobación de su copia", "Check of your copy");
    let _ = write!(
        page.out,
        "<!doctype html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'\">\n<title>{title}</title>\n<style>{STYLE}</style>\n</head>\n<body>\n<main>\n",
        lang.code()
    );
    page.element("h1", title);
    let (class, icon) = tone(report.verdict_code);
    let _ = write!(page.out, "<section class=\"card verdict-card {class}\">");
    if report.verdict_code == Status::NoStudies {
        page.element("p class=\"level\"", &report.verdict);
        let hints: Vec<&Issue> = report.issues.iter().collect();
        for hint in hints {
            page.element("p", &hint.message);
        }
        page.raw("</section>\n</main>\n</body>\n</html>\n");
        return page.out;
    }
    page.element(
        "p class=\"level\"",
        &format!("{icon} {}", report.verdict_level),
    );
    page.element("p class=\"verdict\"", &report.verdict);
    if report.summary.open_image_count > 0 {
        page.element("p class=\"limits\"", &report.disclaimers.integrity);
    }
    page.raw("</section>\n");
    page.findings_section(
        report,
        Severity::Defect,
        lang.pick("Qué está mal", "What is wrong"),
    );
    page.what_to_do(report);
    page.findings_section(
        report,
        Severity::Notice,
        lang.pick("Conviene saber", "Good to know"),
    );
    page.how_to_view(report);
    page.contents(report);
    page.technical(report);
    page.footer(report);
    if !report.request_text.is_empty() {
        let _ = writeln!(page.out, "<script>{SCRIPT}</script>");
    }
    page.raw("</main>\n</body>\n</html>\n");
    page.out
}
