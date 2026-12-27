//! The page of the viewer. What it does is in `viewer.js`; the texts are here
//! because they come from the catalogues.

use std::fmt::Write;

use crate::doctor::{
    About, Album, DoctorReport, Language, Line, Reasons, Severity, esc, findings, icon,
    marked_findings, number, reasons, tone,
};

use super::choices::choices;
use super::parts::Parts;
use super::places::Places;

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

/// The page starts with the series of its `#number`, or with the most useful.
pub(super) fn html(
    report: &DoctorReport,
    albums: &[Album],
    places: &Places,
    lang: Language,
) -> String {
    let texts = lang.texts();
    let viewer = &texts.viewer;
    let list = choices(report, albums, places, lang);
    let first = Parts::new(lang, &list, &notes(report, lang));
    let [second, third] = Parts::others(lang);
    let sayings = [
        ("apart", viewer.other_person),
        ("mixed", viewer.several_people),
        ("linked", viewer.linked),
        ("alone", viewer.not_linked),
        ("link", viewer.link),
        ("pairable", viewer.pairable),
        ("pair", viewer.pair),
        ("paired", viewer.paired),
        ("unpair", viewer.unpair),
        ("never", viewer.cannot_link),
        ("far", viewer.no_slice_there),
        ("samesize", viewer.sizes_same),
        ("larger", viewer.first_is_larger),
        ("smaller", viewer.second_is_larger),
        ("nosize", viewer.sizes_unknown),
        ("greys", viewer.greys_differ),
        ("nounit", viewer.no_unit),
    ]
    .map(|(name, text)| format!(" data-{name}=\"{}\"", esc(text)))
    .concat();
    let scripts = [
        "alive", "cine", "grey", "roi", "measures", "ruler", "loader", "panel", "planes", "link",
        "match", "cross", "fusion", "saver", "viewer",
    ]
    .map(|name| format!("<script src=\"{name}.js\" defer></script>\n"))
    .concat();
    format!(
        "<!doctype html>
<html lang=\"{lang}\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<title>{title} · Trasluz</title>
<link rel=\"icon\" href=\"data:,\">
<link rel=\"stylesheet\" href=\"viewer.css\">
{scripts}</head>
<body>
<header>
<p id=\"caveat\"><strong>{not_a_device}.</strong> {not_for_diagnosis}</p>
<p id=\"links\"><a href=\"report\">{to_report}</a> <button type=\"button\" id=\"close\">{close}</button></p>
</header>
<p id=\"closed\" role=\"status\">{closed}</p>
<main id=\"frame\">
{verdict}
<div id=\"choices\">{choice}{other_choice}{third_choice}</div>
<div id=\"notices\">{notes}{other_notes}{third_notes}</div>
<div id=\"screens\">
<div id=\"together\" hidden{sayings}>
<p id=\"doubt\" role=\"status\" hidden>{doubt}</p>
<p id=\"far\" role=\"status\" hidden></p>
<p id=\"pairing\" role=\"status\"></p>
<button type=\"button\" id=\"link\" aria-pressed=\"false\" hidden></button>
<p id=\"sizes\" hidden></p>
<button type=\"button\" id=\"same-size\" aria-pressed=\"true\" hidden>{same_size}</button>
<p id=\"greys\" hidden></p>
<button type=\"button\" id=\"same-grey\" aria-pressed=\"false\" hidden>{same_grey}</button>
</div>
{screen}
{other_screen}
{third_screen}
</div>
{tools}
{other_tools}
{third_tools}
<p id=\"reminder\">{not_a_device}</p>
{more}
{other_more}
{third_more}
</main>
</body>
</html>
",
        lang = lang.code(),
        title = esc(viewer.title),
        not_a_device = esc(texts.limits.not_a_device),
        not_for_diagnosis = esc(viewer.not_for_diagnosis),
        to_report = esc(viewer.report),
        close = esc(viewer.close),
        closed = esc(viewer.closed),
        verdict = verdict(report, lang),
        doubt = esc(viewer.maybe_other_person),
        same_size = esc(viewer.same_size),
        same_grey = esc(viewer.same_grey),
        choice = first.choice,
        other_choice = second.choice,
        notes = first.notes,
        other_notes = second.notes,
        screen = first.screen,
        other_screen = second.screen,
        tools = first.tools,
        other_tools = second.tools,
        more = first.more,
        other_more = second.more,
        third_choice = third.choice,
        third_notes = third.notes,
        third_screen = third.screen,
        third_tools = third.tools,
        third_more = third.more,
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
            include_str!("roi.js"),
            include_str!("link.js"),
            include_str!("match.js"),
            include_str!("cross.js"),
            include_str!("fusion.js"),
            include_str!("saver.js")
        );
        let folder = std::env::temp_dir().join(format!("trasluz-page-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let options = DoctorOptions::new(Language::En, false);
        let checked = check_path(&folder, &options).unwrap();
        std::fs::remove_dir(&folder).unwrap();
        let places = Places::new(&checked.report, &checked.albums);
        let page = html(&checked.report, &checked.albums, &places, Language::En);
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
