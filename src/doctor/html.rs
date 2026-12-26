//! The report as one HTML file that needs nothing else.

use std::fmt::Write;

use super::report::{lines_of, number, title};
use super::{
    DoctorReport, FileIssue, Issue, Language, MediaPathEntry, SeriesReport, Severity, Status,
    StudyReport,
};
use crate::i18n::Catalog;

/// Series shown open in each study; the rest is one click away.
const SERIES_SHOWN: usize = 4;
/// Studies whose series are in sight. Of the others, what they are.
const STUDIES_SHOWN: usize = 3;
/// Longest list of files; nobody reads further.
const LIST_LIMIT: usize = 100;

const STYLE: &str = "
:root{color-scheme:light dark;--bg:#f5f6f8;--card:#fff;--text:#17202a;--muted:#56626c;--line:#d8dee4;--ok:#1b6e3a;--note:#1d4f91;--warn:#9a5b00;--bad:#a32020;--button:#1d4f91;--p1:#2660b8;--p2:#7a3fb0;--p3:#0f766e;--p4:#b03573}
@media (prefers-color-scheme:dark){:root{--bg:#12161b;--card:#1b222a;--text:#e8edf1;--muted:#a9b4be;--line:#33404c;--ok:#6bd08e;--note:#8fc1ff;--warn:#f0b64a;--bad:#ff8a8a;--button:#2f6db8;--p1:#8fc1ff;--p2:#cba4f5;--p3:#5cd0c4;--p4:#f59ac5}}
*{box-sizing:border-box}
body{margin:0;padding:16px;background:var(--bg);color:var(--text);font:16px/1.5 system-ui,-apple-system,Segoe UI,Roboto,sans-serif;overflow-wrap:anywhere}
main{max-width:880px;margin:0 auto}
h1{font-size:1rem;font-weight:600;color:var(--muted);margin:0 0 10px}
h2{font-size:1.2rem;margin:0 0 8px}h3{font-size:1.1rem;margin:20px 0 4px}h4{font-size:1rem;margin:0}
p{margin:6px 0}ul{margin:6px 0;padding-left:1.3rem}li{margin:4px 0}
.card{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:16px;margin:12px 0}
.ok{--tone:var(--ok)}.note{--tone:var(--note)}.warn{--tone:var(--warn)}.bad{--tone:var(--bad)}.info{--tone:var(--muted)}
.verdict-card{border-left:6px solid var(--tone)}
.level{color:var(--tone);font-size:1.35rem;font-weight:700;line-height:1.3;margin:0}
.verdict{font-size:1.1rem;margin:4px 0 0}
.limits{font-size:.9rem;opacity:.8;margin:10px 0 0}
.closed .images{display:none}
.muted{color:var(--muted);font-size:.9rem}
.series-card{display:flex;gap:14px;padding:14px 0;border-top:1px solid var(--line)}
.series-card .text{flex:1;min-width:0}
.thumb{flex:0 0 150px;height:150px;display:flex;align-items:center;justify-content:center;background:#000;border-radius:8px;overflow:hidden}
.thumb img{max-width:150px;max-height:150px;display:block}
.thumb.none{background:none;border:1px dashed var(--line);color:var(--muted);font-size:.85rem;text-align:center;padding:8px}
.rest .thumb{flex-basis:72px;height:72px}.rest .thumb img{max-width:72px;max-height:72px}.rest .thumb.none{font-size:.7rem;padding:2px}
.tag{display:inline-block;border:1px solid var(--line);border-radius:999px;padding:0 9px;font-size:.85rem;color:var(--muted)}
.tag.state{border-color:var(--tone);color:var(--tone)}.p1{--who:var(--p1)}.p2{--who:var(--p2)}.p3{--who:var(--p3)}.p4{--who:var(--p4)}.whose{border-left:6px solid var(--who,var(--muted));padding-left:8px}.tag.whose{border-radius:4px}.tag.best{border-color:var(--ok);color:var(--ok);font-weight:600}
.findings{list-style:none;padding:0}.findings li{position:relative;padding-left:1.8rem}.findings .icon{position:absolute;left:0;top:.15em}
.icon{display:inline-flex;align-items:center;justify-content:center;width:1.25em;height:1.25em;border-radius:50%;background:var(--tone);color:var(--card);font-size:.85em;font-weight:700;line-height:1}.info .icon{background:none;color:var(--tone)}
textarea{width:100%;height:22rem;font:inherit;padding:10px;border-radius:8px;border:1px solid var(--line);background:var(--bg);color:var(--text);resize:vertical}
button{font:inherit;font-weight:600;padding:10px 16px;border:0;border-radius:8px;background:var(--button);color:#fff;cursor:pointer}
.button{display:inline-block;font-weight:600;padding:10px 16px;border-radius:8px;background:var(--button);color:#fff;text-decoration:none}
details{margin:12px 0}summary{cursor:pointer;font-weight:600;padding:4px 0}
code{font-size:.88em}footer{color:var(--muted);font-size:.85rem;margin:16px 4px}
@media(max-width:520px){body{padding:8px}.card{padding:12px}.series-card{flex-direction:column}.rest .series-card{flex-direction:row}}
";

const SCRIPT: &str = "(function(){var b=document.getElementById('copy-request'),t=document.getElementById('request-text'),s=document.getElementById('copy-status');if(!b||!t)return;function say(ok){s.textContent=b.getAttribute(ok?'data-copied':'data-failed')}function old(){t.focus();t.select();var ok=false;try{ok=document.execCommand('copy')}catch(e){}say(ok)}b.addEventListener('click',function(){if(navigator.clipboard&&navigator.clipboard.writeText){navigator.clipboard.writeText(t.value).then(function(){say(true)},old)}else{old()}})})();";

pub(crate) fn esc(text: &str) -> String {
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

/// CSS class and symbol; never colour alone. Red is only for what cannot be
/// used.
pub(crate) fn tone(status: Status) -> (&'static str, &'static str) {
    match status {
        Status::Ok => ("ok", "✔"),
        Status::Notice => ("note", "i"),
        Status::Problem | Status::Unchecked => ("warn", "!"),
        Status::Unusable => ("bad", "✖"),
        Status::NoStudies => ("info", ""),
    }
}

/// Of a finding about something with this status.
fn finding_tone(severity: Severity, status: Status) -> (&'static str, &'static str) {
    match severity {
        Severity::Defect if status == Status::Unusable => tone(status),
        Severity::Defect => tone(Status::Problem),
        Severity::Notice => tone(Status::Notice),
        Severity::Info => ("info", "·"),
    }
}

/// The symbol of a tone, which is only for the eyes.
pub(crate) fn icon(icon: &str) -> String {
    match icon {
        "" => String::new(),
        _ => format!("<span class=\"icon\" aria-hidden=\"true\">{icon}</span> "),
    }
}

/// A list of findings about things with a status.
pub(crate) fn findings<'a>(items: impl Iterator<Item = (Severity, Status, &'a str)>) -> String {
    marked_findings(items.map(|(severity, status, message)| (severity, status, message, "")))
}

/// The same, with one more class each.
pub(crate) fn marked_findings<'a>(
    items: impl Iterator<Item = (Severity, Status, &'a str, &'static str)>,
) -> String {
    let items = items.map(|(severity, status, message, mark)| {
        let (tone, sign) = finding_tone(severity, status);
        let class = format!("{tone} {mark}");
        let (class, sign, message) = (class.trim_end(), icon(sign), esc(message));
        format!("<li class=\"{class}\">{sign}{message}</li>")
    });
    format!("<ul class=\"findings\">{}</ul>", items.collect::<String>())
}

/// Class with the colour of a patient. There are four; the number says the rest.
pub(crate) fn colour(number: usize) -> String {
    format!("whose p{}", (number - 1) % 4 + 1)
}

struct Page {
    lang: Language,
    /// Whether the viewer is behind, to see every image.
    live: bool,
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

    fn texts(&self) -> &'static Catalog {
        self.lang.texts()
    }

    fn issues(&mut self, issues: &[Issue], status: Status) {
        if !issues.is_empty() {
            let items = issues
                .iter()
                .map(|issue| (issue.severity, status, issue.message.as_str()));
            self.raw(&findings(items));
        }
    }

    fn list<T>(&mut self, items: &[T], mut item: impl FnMut(&mut Self, &T)) {
        self.raw("<ul>");
        for entry in items.iter().take(LIST_LIMIT) {
            self.raw("<li>");
            item(self, entry);
            self.raw("</li>");
        }
        if let Some(more) = items.len().checked_sub(LIST_LIMIT).filter(|more| *more > 0) {
            let text = (self.texts().page.and_more)(&self.lang.integer(more));
            self.element("li", &text);
        }
        self.raw("</ul>");
    }

    fn findings_section(&mut self, report: &DoctorReport, severity: Severity, title: &str) {
        let lines = lines_of(report, self.lang, severity);
        if lines.is_empty() {
            return;
        }
        self.raw("<section class=\"card\">");
        self.element("h2", title);
        let items = lines.iter();
        let items = items.map(|line| (severity, line.status, line.text.as_str()));
        self.raw(&findings(items));
        self.raw("</section>\n");
    }

    fn what_to_do(&mut self, report: &DoctorReport) {
        if report.what_to_do.is_empty() {
            return;
        }
        let texts = &self.texts().page;
        self.raw("<section class=\"card\">");
        self.element("h2", texts.what_to_do);
        for advice in &report.what_to_do {
            self.element("p", advice);
        }
        if !report.request_text.is_empty() {
            let _ = write!(
                self.out,
                "<textarea id=\"request-text\" spellcheck=\"false\" aria-label=\"{}\">{}</textarea><p><button type=\"button\" id=\"copy-request\" data-copied=\"{}\" data-failed=\"{}\">{}</button> <span id=\"copy-status\" class=\"muted\" aria-live=\"polite\"></span></p>",
                esc(texts.request_label),
                esc(&report.request_text),
                esc(texts.copied),
                esc(texts.copy_failed),
                esc(texts.copy),
            );
        }
        self.raw("</section>\n");
    }

    /// To the images of a series, or to the first ones without a number.
    fn images_link(&mut self, series: &str, count: usize) {
        if self.live {
            self.raw("<p class=\"images\">");
            let texts = &self.texts().viewer;
            let text = match count {
                1 => texts.see_image,
                _ => texts.see_images,
            };
            let class = if series.is_empty() {
                "class=\"button\" "
            } else {
                ""
            };
            self.element(&format!("a {class}href=\"./#{series}\""), text);
            self.raw("</p>");
        }
    }

    fn how_to_view(&mut self, report: &DoctorReport) {
        // The first says how to get where the button of the verdict leads.
        let here = self.live && report.summary.open_image_count > 0;
        let advice = report.how_to_view.get(usize::from(here)..);
        let Some(advice @ [_, ..]) = advice else {
            return;
        };
        self.raw("<section class=\"card\">");
        self.element("h2", self.texts().page.how_to_see);
        for advice in advice {
            self.element("p", advice);
        }
        self.raw("</section>\n");
    }

    fn series_card(&mut self, report: &DoctorReport, series: &SeriesReport, several_volumes: bool) {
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
            None => self.element("div class=\"thumb none\"", self.texts().page.no_preview),
        }
        self.raw("<div class=\"text\">");
        self.element("h4", &format!("{}. {}", number(series), series.plain_name));
        self.raw("<p>");
        let whose = series
            .patient
            .and_then(|number| report.patients.get(number - 1));
        if let Some(patient) = whose {
            let class = colour(patient.number);
            self.element(&format!("span class=\"tag {class}\""), &patient.label);
            self.raw(" ");
        }
        if series.preferred_for_3d && several_volumes {
            self.element("span class=\"tag best\"", self.texts().page.best_for_3d);
            self.raw(" ");
        }
        self.element("span class=\"tag\"", &series.role);
        if series.status_code != Status::Ok {
            let (class, sign) = tone(series.status_code);
            self.raw(&format!(" <span class=\"tag state {class}\">"));
            self.raw(&icon(sign));
            self.raw(&esc(&series.status));
            self.raw("</span>");
        }
        self.raw("</p>");
        if let Some(description) = &series.description {
            self.element("p class=\"muted\"", description);
        }
        self.element("p", &series.usable_reason);
        if series.readable_image_count > 0 {
            self.images_link(number(series), series.readable_image_count);
        }
        self.issues(&series.issues, series.status_code);
        self.raw("</div></article>");
    }

    /// With this many of its series in sight.
    fn study(
        &mut self,
        report: &DoctorReport,
        study: &StudyReport,
        title: Option<String>,
        in_sight: usize,
    ) {
        if let Some(title) = title {
            // The patient of its first series: if there are more, each says its own.
            let class = match study.series.first().and_then(|series| series.patient) {
                Some(number) => format!("h3 class=\"{}\"", colour(number)),
                None => "h3".to_string(),
            };
            self.element(&class, &title);
        }
        self.element("p class=\"muted\"", &study.what_it_is);
        if let Some(description) = &study.description {
            self.element("p class=\"muted\"", description);
        }
        self.issues(&study.issues, study.status_code);
        let several_volumes = study.series.iter().filter(|s| s.use_for_3d).count() > 1;
        let (shown, rest) = study.series.split_at(in_sight.min(study.series.len()));
        for series in shown {
            self.series_card(report, series, several_volumes);
        }
        if rest.is_empty() {
            return;
        }
        let texts = self.texts();
        let text = match in_sight {
            0 => &texts.page.see_series,
            _ => &texts.words.more_series,
        };
        let mut summary = self.lang.count(text, rest.len());
        let bad = rest
            .iter()
            .filter(|series| matches!(series.status_code, Status::Problem | Status::Unusable))
            .count();
        if bad > 0 {
            summary.push_str(&(texts.page.with_problems)(&self.lang.integer(bad)));
        }
        self.raw("<details class=\"rest\">");
        self.element("summary", &summary);
        for series in rest {
            self.series_card(report, series, several_volumes);
        }
        self.raw("</details>");
    }

    fn contents(&mut self, report: &DoctorReport) {
        if report.studies.is_empty() {
            return;
        }
        self.raw("<section class=\"card\">");
        let texts = self.texts();
        self.element("h2", texts.page.inside);
        // One image has nothing to do with slices.
        if report.summary.image_file_count > 1 {
            self.element("p class=\"muted\"", texts.page.what_a_series_is);
        }
        if let [only] = report.studies.as_slice() {
            self.study(report, only, None, SERIES_SHOWN);
        } else {
            for (index, study) in report.studies.iter().enumerate() {
                let title = title(report, self.lang, index, &study.series);
                let in_sight = match index < STUDIES_SHOWN {
                    true => SERIES_SHOWN,
                    false => 0,
                };
                self.study(report, study, Some(title), in_sight);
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
            // What goes between a name and its message.
            page.raw(&esc(&page.lang.labelled("", &issue.message)));
            if let Some(compression) = &issue.compression {
                page.raw(&esc(&format!(" ({compression})")));
            }
        });
    }

    fn technical(&mut self, report: &DoctorReport) {
        let lang = self.lang;
        self.raw("<details class=\"card technical\">");
        let texts = self.texts();
        self.element("summary", texts.page.technical);
        let mut facts = vec![lang.count(&texts.words.files, report.input.file_count)];
        if let Some(index) = &report.media.dicomdir {
            facts.push((texts.page.index_counts)(
                &lang.integer(index.referenced_count),
                &lang.integer(index.present_referenced_count),
            ));
        }
        self.element("p", &format!("{}.", facts.join("; ")));
        if let Some(index) = &report.media.dicomdir {
            self.paths(texts.page.missing, &index.missing);
            self.paths(texts.page.unlisted, &index.unreferenced);
        }
        if let Some(zip) = &report.media.zip {
            self.paths(texts.page.zip_not_opened, &zip.unsafe_entries);
        }
        self.file_issues(&report.file_issues);
        if !report.non_dicom.is_empty() {
            self.element("p", texts.page.not_dicom);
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
                    lang.count(&texts.words.images, series.image_count),
                ];
                if let (Some(rows), Some(cols)) = (series.rows, series.cols) {
                    facts.push(format!("{cols}×{rows}"));
                }
                if let Some([slice, row, col]) = series.spacing_mm {
                    let [col, row, slice] = [col, row, slice].map(|mm| lang.decimal(mm, 3));
                    facts.push(format!("{col}×{row}×{slice} mm"));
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
        let mut privacy = texts.privacy.clone();
        if report.has_pictures() {
            self.element("p", self.texts().page.keep_private);
            privacy = format!("{} {privacy}", texts.thumbnails);
        }
        for text in [
            privacy,
            format!("{} {}", texts.medical, texts.no_interpretation),
            texts.completeness.clone(),
        ] {
            self.element("p", &text);
        }
        self.raw("</footer>\n");
    }
}

/// `live` when the viewer gives it instead of a file.
pub(crate) fn render_html(report: &DoctorReport, live: bool) -> String {
    let lang = Language::parse(&report.language).unwrap_or(Language::En);
    let texts = lang.texts();
    let mut page = Page {
        lang,
        live,
        out: String::new(),
    };
    let (scripts, alive) = if live {
        (
            "'self' 'unsafe-inline'; connect-src 'self'",
            "<script src=\"alive.js\" defer></script>\n",
        )
    } else {
        ("'unsafe-inline'", "")
    };
    let _ = write!(
        page.out,
        "<!doctype html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'; script-src {scripts}\">\n{alive}<title>{} · Trasluz</title>\n<style>{STYLE}</style>\n</head>\n<body>\n<main>\n",
        lang.code(),
        esc(texts.page.title)
    );
    page.element("h1", texts.tagline);
    let (class, sign) = tone(report.verdict_code);
    let _ = write!(page.out, "<section class=\"card verdict-card {class}\">");
    if report.verdict_code == Status::NoStudies {
        page.element("p class=\"level\"", &report.verdict);
        let hints = report.issues.iter().map(|issue| &issue.message);
        for hint in hints.chain(&report.what_to_do) {
            page.element("p", hint);
        }
        page.raw("</section>\n<footer>");
        page.element("p", &report.disclaimers.medical);
        page.raw("</footer>\n</main>\n</body>\n</html>\n");
        return page.out;
    }
    page.raw("<p class=\"level\">");
    page.raw(&icon(sign));
    page.raw(&esc(&report.verdict_level));
    page.raw("</p>");
    page.element("p class=\"verdict\"", &report.verdict);
    if report.summary.open_image_count > 0 && report.verdict_code != Status::Unusable {
        page.element("p class=\"limits\"", &report.disclaimers.integrity);
    }
    if report.summary.open_image_count > 0 {
        page.images_link("", report.summary.open_image_count);
    }
    page.raw("</section>\n");
    page.findings_section(report, Severity::Defect, texts.page.what_is_wrong);
    page.what_to_do(report);
    page.findings_section(report, Severity::Notice, texts.page.good_to_know);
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
