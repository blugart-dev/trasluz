//! The page of the viewer. What it does is in `viewer.js`; the texts are here
//! because they come from the catalogues.

use std::fmt::Write;

use crate::doctor::{
    About, Album, DoctorReport, Language, Line, Reasons, Severity, esc, findings, icon,
    marked_findings, number, reasons, tone,
};

use super::choices::choices;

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

/// The page starts with the series of its `#number`, or with the most useful.
pub(super) fn html(report: &DoctorReport, albums: &[Album], lang: Language) -> String {
    let texts = lang.texts();
    let viewer = &texts.viewer;
    let button = |id: &str, text: &str| {
        format!("<button type=\"button\" id=\"{id}\">{}</button>", esc(text))
    };
    let switch =
        |id: &str, text: &str| button(id, text).replace("id=", "aria-pressed=\"false\" id=");
    let number_box = |id: &str, text: &str| {
        format!(
            "<label for=\"{id}\">{}</label><input type=\"number\" id=\"{id}\" step=\"any\">",
            esc(text)
        )
    };
    let sides = ["left", "right", "top", "bottom"]
        .map(|side| format!("<span class=\"side\" id=\"side-{side}\"></span>"))
        .concat();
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
    // What is said of measuring, over the image: one at a time.
    let hints = [
        ("how-to-measure", viewer.how_to_measure),
        ("how-to-angle", viewer.how_to_angle),
        ("second-line", viewer.second_line),
        ("how-to-area", viewer.how_to_area),
        ("cannot-measure", viewer.cannot_measure),
        ("no-areas", viewer.no_areas),
        ("outside-scale", viewer.outside_scale),
    ]
    .map(|(id, text)| {
        let text = esc(text);
        format!("<p class=\"hint\" id=\"{id}\" role=\"status\" hidden>{text}</p>")
    })
    .join("\n");
    // The script fills them in with its numbers.
    let list_texts = [
        ("values", viewer.area_values),
        ("area", viewer.area_size),
        ("pixels", viewer.area_pixels),
        ("slice", viewer.in_this_slice),
        ("image", viewer.in_this_image),
        ("erase", viewer.erase),
    ]
    .map(|(name, text)| format!(" data-{name}=\"{}\"", esc(text)))
    .concat();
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
<script src=\"grey.js\" defer></script>
<script src=\"roi.js\" defer></script>
<script src=\"measures.js\" defer></script>
<script src=\"ruler.js\" defer></script>
<script src=\"loader.js\" defer></script>
<script src=\"panel.js\" defer></script>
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
<p id=\"about\" hidden></p>
<div id=\"stage\">
<canvas id=\"picture\" role=\"img\" aria-label=\"{image}\"></canvas>
<svg id=\"ruler\" aria-hidden=\"true\"><path class=\"under\"/><path/></svg>
<div id=\"readings\" aria-hidden=\"true\"></div>
{sides}
<p id=\"value\"></p>
<p id=\"position\" data-thickness=\"{thickness}\"></p>
<p id=\"unreadable\" role=\"status\" hidden>{cannot_show}</p>
<p id=\"loading\" role=\"status\">{loading}</p>
{hints}
<p id=\"gap\" role=\"status\" hidden></p>
</div>
<div id=\"slices\">{previous}<span id=\"track\"><span id=\"marks\" aria-hidden=\"true\"></span><input type=\"range\" id=\"slice\" min=\"1\" value=\"1\" aria-label=\"{image}\"></span>{next}<output id=\"where\" for=\"slice\"></output></div>
{cine}
</div>
<div id=\"tools\">
<button type=\"button\" id=\"overall\" data-overall=\"{overall}\" data-slices=\"{slices}\" hidden>{overall}</button>
<p id=\"about-overall\" hidden>{about_overall}</p>
<div id=\"view\" class=\"buttons\">{zoom_out}<output id=\"zoom\"></output>{zoom_in}{whole}<button type=\"button\" id=\"full\"><span class=\"enter\">{full_screen}</span><span class=\"leave\">{leave_full_screen}</span></button></div>
<div class=\"buttons\">{measure}{angle}{ellipse}{rectangle}</div>
<div id=\"measures\" hidden><ol id=\"list\" aria-live=\"polite\"{list_texts}></ol>{erase}</div>
<div class=\"buttons\"><span id=\"windows\">{soft_tissue}{lungs}{mediastinum}{bones}{brain}{liver}</span>{invert}{reset}</div>
<div class=\"pair\" id=\"levels\">{width}{level}<span id=\"unit\"></span></div>
<div class=\"pair\">{brightness}</div>
<div class=\"pair\">{contrast}</div>
</div>
<p id=\"reminder\">{not_a_device}</p>
<div id=\"more\">
<p class=\"help\" id=\"how-to-move\">{how_to_move}</p>
<p class=\"help\" id=\"how-to-gaps\" hidden>{how_to_gaps}</p>
<p class=\"help\" id=\"how-to-play\" hidden>{how_to_play}</p>
<p class=\"help\" id=\"about-suv\" hidden>{about_suv}</p>
<p class=\"help\" id=\"no-suv\" hidden>{no_suv}</p>
<p class=\"help\">{about_sides}</p>
<p class=\"help\">{about_position}</p>
<p class=\"help\" id=\"about-levels\">{about_levels}</p>
<p class=\"help\">{how_to_zoom} <span id=\"how-to-turn\">{how_to_turn}</span></p>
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
        how_to_turn = esc(viewer.how_to_turn),
        previous = arrow("previous", "‹", viewer.previous),
        next = arrow("next", "›", viewer.next),
        brightness = slider("brightness", viewer.brightness),
        contrast = slider("contrast", viewer.contrast),
        soft_tissue = window(-160, 240, viewer.soft_tissue),
        lungs = window(-1350, 150, viewer.lungs),
        mediastinum = window(-125, 225, viewer.mediastinum),
        bones = window(-500, 1300, viewer.bones),
        // As they are read about.
        brain = window(0, 80, viewer.brain),
        liver = window(-45, 105, viewer.liver),
        invert = switch("invert", viewer.invert),
        reset = button("reset", viewer.reset),
        width = number_box("width", viewer.width),
        level = number_box("level", viewer.level),
        sides = sides,
        about_sides = esc(viewer.about_sides),
        about_levels = esc(viewer.about_levels),
        about_suv = esc(viewer.about_suv),
        no_suv = esc(viewer.no_suv),
        about_position = esc(viewer.about_position),
        thickness = esc(viewer.thickness),
        hints = hints,
        measure = switch("measure", viewer.measure),
        angle = switch("angle", viewer.angle),
        ellipse = switch("ellipse", viewer.ellipse),
        rectangle = switch("rectangle", viewer.rectangle),
        erase = button("erase", viewer.erase_all),
        list_texts = list_texts,
        how_to_move = esc(viewer.how_to_move),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doctor::{DoctorOptions, check_path};

    /// What the scripts look for in the page by its name is in the page.
    #[test]
    fn the_script_finds_what_it_looks_for() {
        let script = concat!(
            include_str!("viewer.js"),
            include_str!("panel.js"),
            include_str!("cine.js"),
            include_str!("grey.js"),
            include_str!("ruler.js"),
            include_str!("measures.js"),
            include_str!("roi.js")
        );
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
