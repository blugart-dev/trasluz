//! The page of the viewer. What it does is in `viewer.js`; the texts are here
//! because they come from the catalogues.

use std::fmt::Write;

use serde_json::{Value, json};

use crate::doctor::{
    About, Album, Clip, DoctorReport, Gap, Language, Line, Reasons, SeriesReport, Severity, colour,
    esc, findings, icon, marked_findings, number, reasons, title, tone,
};

/// Images per second of a clip that does not say them: a usual number.
const USUAL_RATE: f64 = 20.0;

/// A list for the script, as an attribute, if there is something in it.
fn attribute(name: &str, list: Vec<Value>) -> String {
    match list.is_empty() {
        true => String::new(),
        false => format!(" data-{name}=\"{}\"", esc(&Value::from(list).to_string())),
    }
}

/// Where each clip begins, how many images it has, how fast they go and what
/// is said of that.
fn clips(clips: &[Clip], lang: Language) -> Vec<Value> {
    let texts = &lang.texts().viewer;
    let clip = |clip: &Clip| {
        let rate = clip.rate.unwrap_or(USUAL_RATE);
        // Many are 1000 divided by 33.
        let decimals = usize::from((rate - rate.round()).abs() >= 0.05);
        let number = lang.decimal(rate, decimals);
        let text = match clip.rate {
            Some(_) => (texts.pace)(&number),
            None => (texts.pace_unknown)(&number),
        };
        json!([clip.start, clip.length, rate, text])
    };
    clips.iter().map(clip).collect()
}

/// Before which image something is missing, and what is said of it.
fn gaps(gaps: &[Gap], count: usize, lang: Language) -> Vec<Value> {
    let (texts, impact) = (&lang.texts().viewer, &lang.texts().impact);
    let gap = |gap: &Gap| {
        let place = match gap.at {
            0 => texts.gap_before.to_string(),
            at if at == count => texts.gap_after.to_string(),
            at => (texts.gap_between)(&lang.integer(at), &lang.integer(at + 1)),
        };
        let mut wrong = Vec::new();
        if gap.missing > 0 {
            wrong.push(lang.count(&impact.missing_slices, gap.missing));
        }
        if gap.unreadable > 0 {
            wrong.push(lang.count(&impact.not_open, gap.unreadable));
        }
        if wrong.is_empty() {
            wrong.push(texts.gap_wide.to_string());
        }
        let text = format!("{}.", lang.labelled(&place, &lang.join(&wrong)));
        json!([gap.at, text])
    };
    gaps.iter().map(gap).collect()
}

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
        let images = lang.images(count, series.image_count);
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
            None => short.clone(),
        };
        if title.is_none() {
            marks.push_str(" data-alone");
        }
        let whose = esc(&whose);
        // Writing to a String cannot fail.
        let _ = write!(
            out,
            "<option value=\"{number}\" data-count=\"{count}\"{}{}{}{}{marks} data-whose=\"{whose}\">{}</option>",
            if album.alike { " data-alike" } else { "" },
            if album.ct { " data-ct" } else { "" },
            attribute("clips", clips(&album.clips, lang)),
            attribute("gaps", gaps(&album.gaps, count, lang)),
            esc(&name)
        );
        if album.overall.is_some() {
            let texts = &lang.texts().viewer;
            let views = attribute(
                "views",
                vec![texts.from_front.into(), texts.from_side.into()],
            );
            let _ = write!(
                out,
                "<option value=\"{number}-all\" data-count=\"2\"{views}{marks} data-whose=\"{whose}\">{}</option>",
                esc(&format!("{short} · {}", texts.overall))
            );
        }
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
    let Reasons { shown, rest } = reasons(report, lang);
    let list = |lines: &[Line]| {
        let lines = lines.iter();
        findings(lines.map(|line| (line.severity, line.status, line.text.as_str())))
    };
    if !shown.is_empty() {
        out.push_str(&list(&shown));
    }
    if !rest.is_empty() {
        let more = (lang.texts().page.and_more)(&lang.integer(rest.len()));
        let _ = write!(
            out,
            "<details><summary>{}</summary>{}</details>",
            esc(&more),
            list(&rest)
        );
    }
    out.push_str("</section>");
    out
}

/// What is known of each series, for when it is chosen. A doubt about whose the
/// images of its study are is said too: in full screen, nothing else would.
/// What the reasons of the verdict already say has a mark: it is not said twice
/// where they are in sight.
fn notes(report: &DoctorReport, lang: Language) -> String {
    let Reasons { shown, rest } = reasons(report, lang);
    let is_in = |lines: &[Line], code: &str, about: About| {
        lines
            .iter()
            .any(|line| line.code == code && line.about == about)
    };
    let mut out = String::new();
    for (index, study) in report.studies.iter().enumerate() {
        let doubts = study.issues.iter();
        let doubts = doubts.filter(|issue| issue.code == "identity_unclear");
        let doubts: Vec<_> = doubts.map(|issue| (issue, About::Study(index))).collect();
        for series in &study.series {
            let number = number(series);
            let about = number.parse().map_or(About::Several, About::Series);
            let issues = series.issues.iter().map(|issue| (issue, about));
            let issues: Vec<_> = doubts
                .iter()
                .copied()
                .chain(issues)
                .filter(|(issue, _)| issue.severity > Severity::Info)
                .map(|(issue, about)| {
                    let mark = match issue.code {
                        code if is_in(&shown, code, about) => "told",
                        code if is_in(&rest, code, about) => "folded",
                        _ => "",
                    };
                    let message = issue.message.as_str();
                    (issue.severity, series.status_code, message, mark)
                })
                .collect();
            if issues.is_empty() {
                continue;
            }
            let all_told = issues.iter().all(|(.., mark)| *mark == "told");
            let _ = write!(
                out,
                "<div data-series=\"{number}\"{} hidden>{}</div>",
                if all_told { " data-told" } else { "" },
                marked_findings(issues.into_iter())
            );
        }
    }
    out
}

/// To play the clips of a series, with the drawings of its button.
fn cine(lang: Language) -> String {
    let texts = &lang.texts().viewer;
    let speeds: String = [0.25, 0.5, 1.0, 2.0]
        .iter()
        .map(|times| {
            let selected = if *times == 1.0 { " selected" } else { "" };
            let shown = lang.millimetres(*times);
            format!("<option value=\"{times}\"{selected}>×{shown}</option>")
        })
        .collect();
    let (play, pause, speed) = (esc(texts.play), esc(texts.pause), esc(texts.speed));
    format!(
        "<div id=\"cine\" hidden><button type=\"button\" id=\"play\" aria-label=\"{play}\" title=\"{play}\" data-play=\"{play}\" data-pause=\"{pause}\"><svg viewBox=\"0 0 10 10\" aria-hidden=\"true\"><path class=\"start\" d=\"M2 1l7 4-7 4z\"/><path class=\"stop\" d=\"M2 1h2v8h-2zM6 1h2v8h-2z\"/></svg></button><label for=\"speed\">{speed}</label><select id=\"speed\">{speeds}</select><span id=\"pace\"></span></div>"
    )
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
<script src=\"cine.js\" defer></script>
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
<p id=\"gap\" role=\"status\" hidden></p>
</div>
<div id=\"slices\">{previous}<span id=\"track\"><span id=\"marks\" aria-hidden=\"true\"></span><input type=\"range\" id=\"slice\" min=\"1\" value=\"1\" aria-label=\"{image}\"></span>{next}<output id=\"where\" for=\"slice\"></output></div>
{cine}
</div>
<div id=\"tools\">
<button type=\"button\" id=\"overall\" data-overall=\"{overall}\" data-slices=\"{slices}\" hidden>{overall}</button>
<p id=\"about-overall\" hidden>{about_overall}</p>
<div id=\"view\" class=\"buttons\">{zoom_out}<output id=\"zoom\"></output>{zoom_in}{measure}{whole}<button type=\"button\" id=\"full\"><span class=\"enter\">{full_screen}</span><span class=\"leave\">{leave_full_screen}</span></button></div>
<div class=\"buttons\"><span id=\"windows\">{soft_tissue}{lungs}{bones}</span>{reset}</div>
<div class=\"pair\">{brightness}</div>
<div class=\"pair\">{contrast}</div>
</div>
<p id=\"reminder\">{not_a_device}</p>
<div id=\"more\">
<p class=\"help\" id=\"how-to-move\">{how_to_move}</p>
<p class=\"help\" id=\"how-to-gaps\" hidden>{how_to_gaps}</p>
<p class=\"help\" id=\"how-to-play\" hidden>{how_to_play}</p>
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
        notes = notes(report, lang),
        cine = cine(lang),
        overall = esc(viewer.overall),
        slices = esc(viewer.slices),
        about_overall = esc(viewer.about_overall),
        how_to_gaps = esc(viewer.how_to_gaps),
        how_to_play = esc(viewer.how_to_play),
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

    /// What the scripts look for in the page by its name is in the page.
    #[test]
    fn the_script_finds_what_it_looks_for() {
        let script = concat!(include_str!("viewer.js"), include_str!("cine.js"));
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
