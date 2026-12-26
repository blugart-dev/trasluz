//! The page of the viewer. What it does is in `viewer.js`; the texts are here
//! because they come from the catalogues.

use std::fmt::Write;

use crate::doctor::{
    Album, DoctorReport, Language, SeriesReport, Severity, Status, colour, esc, findings, icon,
    number, reasons, title, tone,
};

/// Reasons of the verdict in sight; the rest is one click away.
const REASONS_SHOWN: usize = 3;

/// Some series of one study and one patient that have something to show,
/// numbered as in the report. `title` says whose they are.
fn options(
    report: &DoctorReport,
    series: &[SeriesReport],
    albums: &[Album],
    lang: Language,
    title: Option<&str>,
) -> String {
    let mut out = String::new();
    for series in series {
        let number = number(series);
        let place = number.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
        let Some(album) = place
            .and_then(|place| albums.get(place))
            .filter(|album| !album.slices.is_empty())
        else {
            continue;
        };
        let count = album.slices.len();
        let images = lang.count(&lang.texts().words.images, count);
        let short = format!("{number}. {}", series.plain_name);
        let mut name = format!("{short} · {} · {images}", series.role);
        let mut marks = String::new();
        // Said here too: of a closed list, only this is seen.
        if let Some(patient) = series.patient.and_then(|n| report.patients.get(n - 1)) {
            name = format!("{} · {name}", patient.label);
            marks = format!(
                " data-patient=\"{}\" data-colour=\"{}\"",
                patient.number,
                colour(patient.number)
            );
        }
        if let Some(description) = &series.description {
            name.push_str(&format!(" · {description}"));
        }
        let whose = match title {
            Some(title) => format!("{title} · {short}"),
            None => short,
        };
        if title.is_none() {
            marks.push_str(" data-alone");
        }
        // Writing to a String cannot fail.
        let _ = write!(
            out,
            "<option value=\"{number}\" data-count=\"{count}\"{}{}{marks} data-whose=\"{}\">{}</option>",
            if album.alike { " data-alike" } else { "" },
            if album.ct { " data-ct" } else { "" },
            esc(&whose),
            esc(&name)
        );
    }
    out
}

/// The series by study and patient.
fn choices(report: &DoctorReport, albums: &[Album], lang: Language) -> String {
    let mut out = String::new();
    for (index, study) in report.studies.iter().enumerate() {
        for series in study.series.chunk_by(|a, b| a.patient == b.patient) {
            if report.studies.len() < 2 && report.patients.is_empty() {
                out.push_str(&options(report, series, albums, lang, None));
                continue;
            }
            let title = title(report, lang, index, series);
            let inside = options(report, series, albums, lang, Some(&title));
            if !inside.is_empty() {
                let title = esc(&title);
                let _ = write!(out, "<optgroup label=\"{title}\">{inside}</optgroup>");
            }
        }
    }
    out
}

/// How good the copy is, and why, before the images.
fn verdict(report: &DoctorReport, lang: Language) -> String {
    let (class, sign) = tone(report.verdict_code);
    let mut out = format!(
        "<section id=\"verdict\" class=\"{class}\"><p class=\"level\">{}{}</p>",
        icon(sign),
        esc(&report.verdict_level)
    );
    let severity = match report.verdict_code {
        Status::Problem | Status::Unusable => Severity::Defect,
        _ => Severity::Notice,
    };
    let lines = reasons(report, lang);
    let (shown, rest) = lines.split_at(REASONS_SHOWN.min(lines.len()));
    let list = |lines: &[_]| {
        let line = |line: &crate::doctor::Line| (severity, line.status, line.text.clone());
        let lines: Vec<_> = lines.iter().map(line).collect();
        findings(lines.iter().map(|(a, b, text)| (*a, *b, text.as_str())))
    };
    if !shown.is_empty() {
        out.push_str(&list(shown));
    }
    if !rest.is_empty() {
        let more = (lang.texts().page.and_more)(&lang.integer(rest.len()));
        let _ = write!(
            out,
            "<details><summary>{}</summary>{}</details>",
            esc(&more),
            list(rest)
        );
    }
    out.push_str("</section>");
    out
}

/// What is known of each series, for when it is chosen.
fn notes(report: &DoctorReport) -> String {
    let mut out = String::new();
    for series in report.studies.iter().flat_map(|study| &study.series) {
        let issues = series.issues.iter();
        let mut issues = issues
            .filter(|issue| issue.severity > Severity::Info)
            .map(|issue| (issue.severity, series.status_code, issue.message.as_str()))
            .peekable();
        if issues.peek().is_some() {
            let _ = write!(
                out,
                "<div data-series=\"{}\" hidden>{}</div>",
                number(series),
                findings(issues)
            );
        }
    }
    out
}

/// The page starts with the series of its `#number`, or with the first.
pub(super) fn html(report: &DoctorReport, albums: &[Album], lang: Language) -> String {
    let texts = lang.texts();
    let viewer = &texts.viewer;
    let button = |id: &str, text: &str| {
        format!("<button type=\"button\" id=\"{id}\">{}</button>", esc(text))
    };
    let arrow = |id: &str, sign: &str, text: &str| {
        let text = esc(text);
        format!(
            "<button type=\"button\" id=\"{id}\" aria-label=\"{text}\" title=\"{text}\">{sign}</button>"
        )
    };
    let slider = |id: &str, text: &str| {
        format!(
            "<label for=\"{id}\">{}</label><input type=\"range\" id=\"{id}\" min=\"-100\" max=\"100\" value=\"0\">",
            esc(text)
        )
    };
    let window = |low: i32, high: i32, text: &str| {
        format!(
            "<button type=\"button\" aria-pressed=\"false\" data-low=\"{low}\" data-high=\"{high}\">{}</button>",
            esc(text)
        )
    };
    format!(
        "<!doctype html>
<html lang=\"{lang}\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<title>{title} · Trasluz</title>
<link rel=\"icon\" href=\"data:,\">
<link rel=\"stylesheet\" href=\"viewer.css\">
<script src=\"alive.js\" defer></script>
<script src=\"viewer.js\" defer></script>
</head>
<body>
<header>
<p id=\"caveat\"><strong>{not_a_device}.</strong> {not_for_diagnosis}</p>
<p id=\"links\"><a href=\"report\">{to_report}</a> {close}</p>
</header>
<p id=\"closed\" role=\"status\">{closed}</p>
<main id=\"frame\">
{verdict}
<p id=\"choice\"><label for=\"series\">{series_label}</label> <select id=\"series\">{series}</select></p>
<div id=\"notes\">{notes}</div>
<div id=\"screen\">
<p id=\"whose\" class=\"whose\"></p>
<div id=\"stage\">
<canvas id=\"picture\" role=\"img\" aria-label=\"{image}\"></canvas>
<svg id=\"ruler\" aria-hidden=\"true\"><line class=\"under\"/><line/></svg>
<p id=\"unreadable\" role=\"status\" hidden>{cannot_show}</p>
<p id=\"loading\" role=\"status\">{loading}</p>
<p class=\"hint\" id=\"how-to-measure\" role=\"status\" hidden>{how_to_measure}</p>
<p class=\"hint\" id=\"cannot-measure\" role=\"status\" hidden>{cannot_measure}</p>
<p id=\"distance\" role=\"status\"></p>
</div>
<div id=\"slices\">{previous}<input type=\"range\" id=\"slice\" min=\"1\" value=\"1\" aria-label=\"{image}\">{next}<output id=\"where\" for=\"slice\"></output></div>
</div>
<div id=\"tools\">
<div id=\"view\" class=\"buttons\">{zoom_out}<output id=\"zoom\"></output>{zoom_in}{measure}{whole}<button type=\"button\" id=\"full\"><span class=\"enter\">{full_screen}</span><span class=\"leave\">{leave_full_screen}</span></button></div>
<div class=\"buttons\"><span id=\"windows\">{soft_tissue}{lungs}{bones}</span>{reset}</div>
<div class=\"pair\">{brightness}</div>
<div class=\"pair\">{contrast}</div>
</div>
<p id=\"reminder\">{not_a_device}</p>
<div id=\"more\">
<p class=\"help\" id=\"how-to-move\">{how_to_move}</p>
<p class=\"help\">{how_to_zoom}</p>
</div>
</main>
</body>
</html>
",
        lang = lang.code(),
        title = esc(viewer.title),
        not_a_device = esc(texts.limits.not_a_device),
        not_for_diagnosis = esc(viewer.not_for_diagnosis),
        verdict = verdict(report, lang),
        series = choices(report, albums, lang),
        notes = notes(report),
        to_report = esc(viewer.report),
        close = button("close", viewer.close),
        closed = esc(viewer.closed),
        series_label = esc(viewer.series),
        image = esc(viewer.image),
        cannot_show = esc(viewer.cannot_show),
        loading = esc(viewer.loading),
        zoom_out = arrow("zoom-out", "−", viewer.zoom_out),
        zoom_in = arrow("zoom-in", "+", viewer.zoom_in),
        whole = button("whole", viewer.whole),
        full_screen = esc(viewer.full_screen),
        leave_full_screen = esc(viewer.leave_full_screen),
        how_to_zoom = esc(viewer.how_to_zoom),
        previous = arrow("previous", "‹", viewer.previous),
        next = arrow("next", "›", viewer.next),
        brightness = slider("brightness", viewer.brightness),
        contrast = slider("contrast", viewer.contrast),
        soft_tissue = window(-160, 240, viewer.soft_tissue),
        lungs = window(-1350, 150, viewer.lungs),
        bones = window(-500, 1300, viewer.bones),
        reset = button("reset", viewer.reset),
        measure = button("measure", viewer.measure).replace("id=", "aria-pressed=\"false\" id="),
        how_to_move = esc(viewer.how_to_move),
        how_to_measure = esc(viewer.how_to_measure),
        cannot_measure = esc(viewer.cannot_measure),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doctor::{DoctorOptions, check_path};

    /// What the script looks for in the page by its name is in the page.
    #[test]
    fn the_script_finds_what_it_looks_for() {
        let script = include_str!("viewer.js");
        let folder = std::env::temp_dir().join(format!("trasluz-page-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let options = DoctorOptions::new(Language::En, false);
        let checked = check_path(&folder, &options).unwrap();
        std::fs::remove_dir(&folder).unwrap();
        let page = html(&checked.report, &checked.albums, Language::En);
        let mut names: Vec<&str> = script
            .split("$(\"")
            .skip(1)
            .map(|rest| rest.split_once("\")").unwrap().0)
            .collect();
        names.extend(["stage", "ruler", "picture"]);
        assert!(names.len() > 20, "{names:?}");
        for name in names {
            assert_eq!(
                page.matches(&format!(" id=\"{name}\"")).count(),
                1,
                "{name}"
            );
        }
    }
}
