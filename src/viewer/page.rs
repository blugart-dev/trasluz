//! The page of the viewer. What it does is in `viewer.js`; the texts are here
//! because they come from the catalogues.

use std::fmt::Write;

use crate::doctor::{Album, DoctorReport, Language, SeriesReport, Status, StudyReport, esc, tone};

/// The series of a study that have something to show, numbered as in the
/// report.
fn options(out: &mut String, study: &StudyReport, albums: &[Album], lang: Language) {
    let number = |series: &SeriesReport| -> Option<usize> {
        series.series_id.strip_prefix("series-")?.parse().ok()
    };
    for series in &study.series {
        let Some(number) = number(series) else {
            continue;
        };
        let Some(album) = albums.get(number - 1).filter(|a| !a.slices.is_empty()) else {
            continue;
        };
        let count = album.slices.len();
        let images = lang.count(&lang.texts().words.images, count);
        let mut name = format!(
            "{number}. {} · {} · {images}",
            series.plain_name, series.role
        );
        if let Some(description) = &series.description {
            name.push_str(&format!(" · {description}"));
        }
        // Writing to a String cannot fail.
        let _ = write!(
            out,
            "<option value=\"{number}\" data-count=\"{count}\"{}{}>{}</option>",
            if album.alike { " data-alike" } else { "" },
            if album.ct { " data-ct" } else { "" },
            esc(&name)
        );
    }
}

/// The page starts with the series of its `#number`, or with the first.
pub(super) fn html(report: &DoctorReport, albums: &[Album], lang: Language) -> String {
    let texts = lang.texts();
    let viewer = &texts.viewer;
    let mut series = String::new();
    for (index, study) in report.studies.iter().enumerate() {
        if report.studies.len() > 1 {
            let title = (texts.words.study)(&(index + 1).to_string());
            let _ = write!(series, "<optgroup label=\"{}\">", esc(&title));
            options(&mut series, study, albums, lang);
            series.push_str("</optgroup>");
        } else {
            options(&mut series, study, albums, lang);
        }
    }
    // What is wrong with the copy must be seen here too.
    let (class, icon) = tone(report.verdict_code);
    let verdict = match report.verdict_code {
        Status::Ok => String::new(),
        _ => format!("{icon} {}", report.verdict_level),
    };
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
            "<button type=\"button\" data-low=\"{low}\" data-high=\"{high}\">{}</button>",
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
<p id=\"links\"><span class=\"{class}\">{verdict}</span> <a href=\"report\">{to_report}</a> {close}</p>
</header>
<p id=\"closed\" role=\"status\">{closed}</p>
<main>
<p id=\"choice\"><label for=\"series\">{series_label}</label> <select id=\"series\">{series}</select></p>
<div id=\"stage\">
<canvas id=\"picture\" role=\"img\" aria-label=\"{image}\"></canvas>
<svg id=\"ruler\" aria-hidden=\"true\"><line class=\"under\"/><line/></svg>
<p id=\"unreadable\" role=\"status\" hidden>{cannot_show}</p>
</div>
<div id=\"slices\">{previous}<input type=\"range\" id=\"slice\" min=\"1\" value=\"1\" aria-label=\"{image}\">{next}<output id=\"where\" for=\"slice\"></output></div>
<div id=\"tools\">
<div class=\"pair\">{brightness}</div>
<div class=\"pair\">{contrast}</div>
<div class=\"buttons\"><span id=\"windows\">{soft_tissue}{lungs}{bones}</span>{reset}{measure}</div>
</div>
<p id=\"distance\" role=\"status\"></p>
<p class=\"help\">{how_to_move}</p>
<p class=\"help\" id=\"how-to-measure\" hidden>{how_to_measure}</p>
<p class=\"help\" id=\"cannot-measure\" hidden>{cannot_measure}</p>
</main>
</body>
</html>
",
        lang = lang.code(),
        title = esc(viewer.title),
        not_a_device = esc(texts.limits.not_a_device),
        not_for_diagnosis = esc(viewer.not_for_diagnosis),
        verdict = esc(&verdict),
        to_report = esc(viewer.report),
        close = button("close", viewer.close),
        closed = esc(viewer.closed),
        series_label = esc(viewer.series),
        image = esc(viewer.image),
        cannot_show = esc(viewer.cannot_show),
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
