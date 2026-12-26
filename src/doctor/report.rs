//! The words of the report: verdict, advice and the text to ask for another
//! copy, which exists only when something is actually wrong.

use super::{Disclaimers, Issue, Language, SeriesReport, Severity, Status, StudyReport};

/// Findings of one kind in more series than this are told as one line.
const MAX_LINES_PER_KIND: usize = 3;

pub(crate) struct Findings<'a> {
    pub(crate) lang: Language,
    pub(crate) status: Status,
    /// Images that open, and images there should be.
    pub(crate) opened: usize,
    pub(crate) total: usize,
    pub(crate) issues: &'a [Issue],
    pub(crate) studies: &'a [StudyReport],
}

impl Findings<'_> {
    fn has(&self, code: &str) -> bool {
        self.issues
            .iter()
            .chain(self.studies.iter().flat_map(|study| &study.issues))
            .any(|issue| issue.code == code)
    }
}

pub(crate) fn disclaimers(lang: Language, show_free_text: bool) -> Disclaimers {
    let texts = &lang.texts().limits;
    Disclaimers {
        medical: texts.medical.to_string(),
        no_interpretation: texts.no_interpretation.to_string(),
        completeness: texts.completeness.to_string(),
        integrity: texts.integrity.to_string(),
        privacy: if show_free_text {
            texts.privacy_free_text
        } else {
            texts.privacy
        }
        .to_string(),
        thumbnails: texts.thumbnails.to_string(),
    }
}

pub(crate) fn verdict(findings: &Findings<'_>) -> String {
    let lang = findings.lang;
    let texts = &lang.texts().verdict;
    let of_studies = match findings.studies.len() {
        0 | 1 => texts.of_the_study.to_string(),
        several => (texts.of_the_studies)(&lang.integer(several)),
    };
    let (opened, total) = (findings.opened, findings.total);
    let opens = if opened != total {
        let some = lang.form(&texts.some, opened);
        some(&lang.integer(opened), &lang.integer(total), &of_studies)
    } else if total == 1 {
        (texts.the_only_one)(&of_studies)
    } else {
        (texts.all)(&lang.integer(total), &of_studies)
    };
    match findings.status {
        Status::NoStudies => format!("{}.", findings.status.label(lang)),
        Status::Ok => (texts.no_problems)(&opens),
        Status::Notice => format!("{opens}."),
        Status::Problem => {
            let lost: usize = findings
                .studies
                .iter()
                .flat_map(|study| &study.series)
                .flat_map(|series| &series.issues)
                .filter(|issue| issue.code == "lost_data")
                .filter_map(|issue| issue.count)
                .sum();
            let lost = match lost {
                0 => String::new(),
                _ => lang.count(&texts.but_lost, lost),
            };
            let volumes: Vec<&SeriesReport> = findings
                .studies
                .iter()
                .flat_map(|study| &study.series)
                .filter(|series| series.use_for_3d)
                .collect();
            let affected = volumes.iter().any(|series| series.three_d_affected);
            let good = volumes.iter().any(|series| !series.three_d_affected);
            let three_d = match (affected, good) {
                (true, true) => texts.but_some_3d,
                (true, false) => texts.but_3d,
                (false, _) => "",
            };
            format!("{opens}{lost}{three_d}.")
        }
        Status::Unusable if opened > 0 => {
            format!("{opens}{}.", lang.count(&texts.but_blank, opened))
        }
        Status::Unusable => texts.nothing_opens.to_string(),
        Status::Unchecked => texts.unchecked.to_string(),
    }
}

fn series_name(lang: Language, series: &SeriesReport) -> String {
    format!(
        "{} ({})",
        series.plain_name,
        lang.count(&lang.texts().words.images, series.image_count)
    )
}

/// A finding shared by many series, without numbers.
fn general_message(lang: Language, issue: &Issue) -> String {
    let texts = &lang.texts().general;
    match issue.code {
        "missing_slices" => texts.missing_slices,
        "nonstandard_files" => texts.nonstandard,
        "numbering_gaps" => texts.missing_numbers,
        "irregular_spacing" => texts.irregular_spacing,
        "truncated_files" => texts.truncated,
        "corrupt_files" => texts.corrupt,
        "corrupt_frames" => texts.corrupt_frames,
        "unreadable_files" => texts.unreadable,
        "lost_data" => texts.lost_data,
        "blank_images" => texts.blank,
        "no_geometry" => texts.no_geometry,
        "lossy_compression" => texts.lossy,
        "unsupported_compression" | "unsupported_image" => texts.unsupported,
        "unordered_series" => texts.unordered,
        // The numbers of one series would be wrong for the others.
        _ if issue.count.is_some() => texts.other,
        _ => return issue.message.clone(),
    }
    .to_string()
}

/// Everything found with this severity, one line each, whatever its number.
pub(crate) fn finding_lines(
    lang: Language,
    issues: &[Issue],
    studies: &[StudyReport],
    severity: Severity,
) -> Vec<String> {
    let words = &lang.texts().words;
    let mut lines: Vec<String> = issues
        .iter()
        .filter(|issue| issue.severity == severity)
        .map(|issue| issue.message.clone())
        .collect();
    let mut codes: Vec<&'static str> = Vec::new();
    // Name, number of images, whether it is a whole study, finding.
    let mut found: Vec<(String, usize, bool, &Issue)> = Vec::new();
    for (index, study) in studies.iter().enumerate() {
        let study_name = (words.study)(&(index + 1).to_string());
        let several = studies.len() > 1;
        let of_study = study.issues.iter().map(|issue| {
            let name = if several {
                study_name.clone()
            } else {
                String::new()
            };
            (name, study.image_count, true, issue)
        });
        let of_series = study.series.iter().flat_map(|series| {
            let name = series_name(lang, series);
            let name = if several {
                format!("{study_name}, {name}")
            } else {
                name
            };
            series
                .issues
                .iter()
                .map(move |issue| (name.clone(), series.image_count, false, issue))
        });
        for entry in of_study.chain(of_series) {
            if entry.3.severity == severity {
                if !codes.contains(&entry.3.code) {
                    codes.push(entry.3.code);
                }
                found.push(entry);
            }
        }
    }
    for code in codes {
        let same: Vec<_> = found
            .iter()
            .filter(|(.., issue)| issue.code == code)
            .collect();
        if same.len() <= MAX_LINES_PER_KIND {
            lines.extend(same.iter().map(|(name, .., issue)| match name.as_str() {
                "" => issue.message.clone(),
                name => lang.labelled(name, &issue.message),
            }));
        } else {
            let total = same.iter().map(|(_, images, ..)| images).sum();
            let (_, _, whole_study, issue) = same[0];
            let group = if *whole_study {
                &words.studies
            } else {
                &words.series
            };
            let group = format!(
                "{} ({})",
                lang.count(group, same.len()),
                lang.count(&words.images, total)
            );
            lines.push(lang.labelled(&group, &general_message(lang, issue)));
        }
    }
    lines
}

pub(crate) fn what_to_do(findings: &Findings<'_>) -> Vec<String> {
    let texts = &findings.lang.texts().advice;
    let mut advice = Vec::new();
    match findings.status {
        Status::Unchecked => advice.push(texts.try_another_program),
        Status::Problem | Status::Unusable => {
            if findings.has("multiple_patients") {
                advice.push(texts.someone_else);
            }
            if findings.has("unreadable_files") || findings.has("media_read_problem") {
                advice.push(texts.clean_the_disc);
            }
            advice.push(texts.ask_for_another);
        }
        Status::Ok | Status::Notice | Status::NoStudies => {}
    }
    advice.into_iter().map(str::to_string).collect()
}

pub(crate) fn request_text(findings: &Findings<'_>) -> String {
    let lang = findings.lang;
    let problems = finding_lines(lang, findings.issues, findings.studies, Severity::Defect);
    if problems.is_empty() || findings.status == Status::NoStudies {
        return String::new();
    }
    let problems = format!("- {}", problems.join("\n- "));
    (lang.texts().advice.request)(&problems)
}

pub(crate) fn how_to_view(findings: &Findings<'_>, has_viewer: bool) -> Vec<String> {
    // Blank images open, but there is nothing to see in them.
    if findings.status == Status::Unusable
        || findings.opened == 0 && findings.status != Status::Unchecked
    {
        return Vec::new();
    }
    let texts = &findings.lang.texts().viewing;
    let mut advice = vec![texts.only_a_sample];
    if has_viewer {
        advice.push(texts.own_viewer);
    }
    advice.push(texts.free_viewers);
    let volumes = findings
        .studies
        .iter()
        .flat_map(|study| &study.series)
        .filter(|series| series.use_for_3d)
        .count();
    match volumes {
        0 => {}
        1 => advice.push(texts.three_d_one),
        _ => advice.push(texts.three_d_several),
    }
    advice.into_iter().map(str::to_string).collect()
}
