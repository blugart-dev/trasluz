//! The words of the report: verdict, advice and the text to ask for another
//! copy, which exists only when something is actually wrong.

use super::{
    Disclaimers, DoctorReport, Issue, Language, PatientReport, SeriesReport, Severity, Status,
    StudyReport,
};

/// Findings of one kind in more series than this are told as one line.
const MAX_LINES_PER_KIND: usize = 3;
/// Reasons of the verdict in sight, in the viewer and in the console.
const REASONS_SHOWN: usize = 3;
/// Findings about whose the images are, and the reports that go with them.
const ABOUT_WHO: [&str; 4] = [
    "multiple_patients",
    "identity_unclear",
    "objects_of_another_patient",
    "objects_identity_unclear",
];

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
            .chain(self.studies.iter().flat_map(|study| {
                let series = study.series.iter().flat_map(|series| &series.issues);
                study.issues.iter().chain(series)
            }))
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
        Status::Unchecked if findings.has("no_images") => texts.no_images.to_string(),
        Status::Unchecked => texts.unchecked.to_string(),
    }
}

/// How the series are called.
#[derive(Clone, Copy)]
pub(crate) enum Names<'a> {
    /// By their number in this report, and whose they are.
    Ours(&'a [PatientReport]),
    /// For who made the copy, who has other numbers.
    Theirs,
}

/// Number of a series in the report.
pub(crate) fn number(series: &SeriesReport) -> &str {
    series.series_id.trim_start_matches("series-")
}

/// `only` when there is nothing to tell it apart from.
fn series_name(lang: Language, series: &SeriesReport, names: Names<'_>, only: bool) -> String {
    let words = &lang.texts().words;
    let total = series.image_count;
    let images = match names {
        Names::Ours(_) => lang.images(series.readable_image_count, total),
        // All those that they have to give again.
        Names::Theirs => lang.count(&words.images, total),
    };
    let patients = match names {
        Names::Ours(patients) if !only => patients,
        _ => return format!("{} ({images})", series.plain_name),
    };
    let mut facts = vec![series.plain_name.clone(), images];
    let whose = series.patient.and_then(|number| patients.get(number - 1));
    if let Some(patient) = whose.filter(|patient| patient.kind_code == "patient") {
        facts.push((words.patient_inside)(&patient.number.to_string()));
    }
    let name = (words.series_number)(number(series));
    format!("{name} ({})", facts.join(", "))
}

/// "2-5, 8", from numbers in order.
pub(crate) fn ranges(numbers: &[usize]) -> String {
    let runs = numbers.chunk_by(|a, b| a + 1 == *b).map(|run| match run {
        [first, _, .., last] => format!("{first}-{last}"),
        few => few
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", "),
    });
    runs.collect::<Vec<_>>().join(", ")
}

/// The name of a study, or of what one patient has in it.
pub(crate) fn title(
    report: &DoctorReport,
    lang: Language,
    study: usize,
    series: &[SeriesReport],
) -> String {
    let study = (lang.texts().words.study)(&(study + 1).to_string());
    let first = series.first().and_then(|series| series.patient);
    match first.filter(|_| series.iter().all(|series| series.patient == first)) {
        Some(patient) => format!("{} · {study}", report.patients[patient - 1].label),
        None => study,
    }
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
        "no_image_inside" => texts.no_image_inside,
        "corrupt_frames" => texts.corrupt_frames,
        "unreadable_files" => texts.unreadable,
        "lost_data" => texts.lost_data,
        "blank_images" => texts.blank,
        "no_geometry" => texts.no_geometry,
        "lossy_compression" => texts.lossy,
        "unsupported_compression" | "unsupported_image" => texts.unsupported,
        "unordered_series" => texts.unordered,
        "no_rescale" => texts.no_rescale,
        "uneven_rescale" => texts.uneven_rescale,
        "objects_of_another_patient" => texts.objects_of_another,
        "objects_identity_unclear" => texts.objects_unclear,
        // The numbers of one series would be wrong for the others.
        _ if issue.count.is_some() => texts.other,
        _ => return issue.message.clone(),
    }
    .to_string()
}

/// What something found is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum About {
    Copy,
    /// By its place in the report.
    Study(usize),
    /// By its number in the report.
    Series(usize),
    /// More than one, told together and without their numbers.
    Several,
}

/// Something found, as it is told.
#[derive(Debug)]
pub(crate) struct Line {
    pub(crate) code: &'static str,
    pub(crate) about: About,
    pub(crate) severity: Severity,
    pub(crate) text: String,
    /// Status of what it is about, or of the worst of it.
    pub(crate) status: Status,
}

struct Found<'a> {
    name: String,
    /// Images that open, and images there should be.
    images: [usize; 2],
    about: About,
    status: Status,
    issue: &'a Issue,
}

fn found_in<'a>(
    lang: Language,
    index: usize,
    study: &'a StudyReport,
    studies: usize,
    all_series: usize,
    names: Names<'_>,
) -> Vec<Found<'a>> {
    let study_name = (lang.texts().words.study)(&(index + 1).to_string());
    let several = studies > 1;
    let mut found: Vec<Found<'a>> = study
        .issues
        .iter()
        .map(|issue| Found {
            name: if several {
                study_name.clone()
            } else {
                String::new()
            },
            images: [study.image_count; 2],
            about: About::Study(index),
            status: study.status_code,
            issue,
        })
        .collect();
    for series in &study.series {
        let mut name = series_name(lang, series, names, all_series < 2);
        if several && (all_series < 2 || matches!(names, Names::Theirs)) {
            name = format!("{study_name}, {name}");
        }
        let about = number(series).parse().map_or(About::Several, About::Series);
        found.extend(series.issues.iter().map(|issue| Found {
            name: name.clone(),
            images: [series.readable_image_count, series.image_count],
            about,
            status: series.status_code,
            issue,
        }));
    }
    found
}

/// Everything found with this severity, one line each, whatever its number.
/// Whose the images are goes first: nothing else matters if they are of another.
pub(crate) fn finding_lines(
    lang: Language,
    issues: &[Issue],
    studies: &[StudyReport],
    severity: Severity,
    names: Names<'_>,
) -> Vec<Line> {
    let words = &lang.texts().words;
    let mut lines: Vec<Line> = issues
        .iter()
        .filter(|issue| issue.severity == severity)
        .map(|issue| Line {
            code: issue.code,
            about: About::Copy,
            severity,
            text: issue.message.clone(),
            status: Status::new([issue], true),
        })
        .collect();
    let all_series = studies.iter().map(|study| study.series.len()).sum();
    let found: Vec<Found<'_>> = studies
        .iter()
        .enumerate()
        .flat_map(|(index, study)| found_in(lang, index, study, studies.len(), all_series, names))
        .filter(|found| found.issue.severity == severity)
        .collect();
    let mut codes: Vec<&'static str> = Vec::new();
    for one in &found {
        if !codes.contains(&one.issue.code) {
            codes.push(one.issue.code);
        }
    }
    for code in codes {
        let same: Vec<_> = found.iter().filter(|one| one.issue.code == code).collect();
        if same.len() <= MAX_LINES_PER_KIND {
            lines.extend(same.iter().map(|one| Line {
                code,
                about: one.about,
                severity,
                text: match one.name.as_str() {
                    "" => one.issue.message.clone(),
                    name => lang.labelled(name, &one.issue.message),
                },
                status: one.status,
            }));
            continue;
        }
        let [opened, total] =
            [0, 1].map(|which| same.iter().map(|one| one.images[which]).sum::<usize>());
        let ours = matches!(names, Names::Ours(_));
        let mut facts = lang.images(if ours { opened } else { total }, total);
        let numbers: Vec<usize> = same
            .iter()
            .filter_map(|one| match one.about {
                About::Series(number) => Some(number),
                _ => None,
            })
            .collect();
        let group = match numbers.is_empty() {
            true => &words.studies,
            false => &words.series,
        };
        if ours && !numbers.is_empty() {
            facts.push_str("; ");
            facts.push_str(&(words.numbers)(&ranges(&numbers)));
        }
        let group = format!("{} ({facts})", lang.count(group, same.len()));
        // Of no use only if all of them are.
        let useless = same.iter().all(|one| one.status == Status::Unusable);
        lines.push(Line {
            code,
            about: About::Several,
            severity,
            text: lang.labelled(&group, &general_message(lang, same[0].issue)),
            status: match useless {
                true => Status::Unusable,
                false => Status::new([same[0].issue], true),
            },
        });
    }
    lines.sort_by_key(|line| !ABOUT_WHO.contains(&line.code));
    lines
}

/// Why the copy has the verdict that it has.
#[derive(Debug, Default)]
pub(crate) struct Reasons {
    /// Those that are always in sight.
    pub(crate) shown: Vec<Line>,
    /// The others, and what is not a reason but is good to know.
    pub(crate) rest: Vec<Line>,
}

/// A doubt about whose the images are is always among them, whatever else is
/// wrong.
pub(crate) fn reasons(report: &DoctorReport, lang: Language) -> Reasons {
    let severity = match report.verdict_code {
        Status::Problem | Status::Unusable => Severity::Defect,
        Status::Notice | Status::Unchecked => Severity::Notice,
        Status::Ok | Status::NoStudies => return Reasons::default(),
    };
    let mut shown = lines_of(report, lang, severity);
    let mut notices = Vec::new();
    if severity == Severity::Defect {
        notices = lines_of(report, lang, Severity::Notice);
        let is_about_who = |line: &Line| ABOUT_WHO.contains(&line.code);
        let doubts = notices.iter().take_while(|line| is_about_who(line)).count();
        let place = shown.iter().take_while(|line| is_about_who(line)).count();
        shown.splice(place..place, notices.drain(..doubts));
    }
    let mut rest = shown.split_off(REASONS_SHOWN.min(shown.len()));
    rest.extend(notices);
    Reasons { shown, rest }
}

/// The findings of a report, as it calls its series.
pub(crate) fn lines_of(report: &DoctorReport, lang: Language, severity: Severity) -> Vec<Line> {
    let names = Names::Ours(&report.patients);
    let mut lines = finding_lines(lang, &report.issues, &report.studies, severity, names);
    if report.verdict_code == Status::Unusable && severity == Severity::Defect {
        for line in &mut lines {
            line.status = Status::Unusable;
        }
    }
    lines
}

pub(crate) fn what_to_do(findings: &Findings<'_>) -> Vec<String> {
    let texts = &findings.lang.texts().advice;
    let mut advice = Vec::new();
    match findings.status {
        Status::Unchecked if findings.has("no_images") => advice.push(texts.expected_images),
        Status::Unchecked => advice.push(texts.try_another_program),
        Status::Problem | Status::Unusable => {
            if findings.has("multiple_patients") {
                advice.push(texts.someone_else);
            } else if findings.has("objects_of_another_patient") {
                advice.push(texts.someone_elses_report);
            }
            if findings.has("unreadable_files") || findings.has("media_read_problem") {
                advice.push(texts.clean_the_disc);
            }
            advice.push(texts.ask_for_another);
        }
        // A ZIP inside says itself what to give.
        Status::NoStudies if !findings.has("nested_zip") => advice.push(texts.give_the_copy),
        Status::Ok | Status::Notice | Status::NoStudies => {}
    }
    advice.into_iter().map(str::to_string).collect()
}

pub(crate) fn request_text(findings: &Findings<'_>) -> String {
    let lang = findings.lang;
    let problems = finding_lines(
        lang,
        findings.issues,
        findings.studies,
        Severity::Defect,
        Names::Theirs,
    );
    if problems.is_empty() || findings.status == Status::NoStudies {
        return String::new();
    }
    let problems: Vec<String> = problems.into_iter().map(|line| line.text).collect();
    let problems = format!("- {}", problems.join("\n- "));
    (lang.texts().advice.request)(&problems)
}

/// First with this program. Others are for 3D, or for what it cannot show.
pub(crate) fn how_to_view(findings: &Findings<'_>, has_viewer: bool) -> Vec<String> {
    // Blank images open, but there is nothing to see in them.
    if findings.status == Status::Unusable
        || findings.has("no_images")
        || findings.opened == 0 && findings.status != Status::Unchecked
    {
        return Vec::new();
    }
    let texts = &findings.lang.texts().viewing;
    let mut advice = Vec::new();
    if findings.opened > 0 {
        advice.push(texts.here);
    }
    let not_all = findings.status == Status::Unchecked
        || ["unsupported_compression", "unsupported_image", "too_large"]
            .into_iter()
            .any(|code| findings.has(code));
    if not_all {
        advice.push(texts.not_all);
        if has_viewer {
            advice.push(texts.own_viewer);
        }
        advice.push(texts.free_viewers);
    }
    let volumes = |study: &StudyReport| study.series.iter().filter(|s| s.use_for_3d).count();
    // The best one is marked only among those of a study.
    let volumes = findings.studies.iter().map(volumes).max().unwrap_or(0);
    match volumes {
        0 => {}
        1 => advice.push(texts.three_d_one),
        _ => advice.push(texts.three_d_several),
    }
    if volumes > 0 && has_viewer && !not_all {
        advice.push(texts.own_viewer_3d);
    }
    advice.into_iter().map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_in_a_row_are_said_together() {
        for (numbers, expected) in [
            (&[][..], ""),
            (&[3], "3"),
            (&[3, 4], "3, 4"),
            (&[2, 3, 4, 5], "2-5"),
            (&[1, 3, 4, 5, 8, 9], "1, 3-5, 8, 9"),
        ] {
            assert_eq!(ranges(numbers), expected);
        }
    }
}
