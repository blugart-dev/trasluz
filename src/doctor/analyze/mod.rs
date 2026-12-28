//! Turns the files of a copy into a report.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::identity::{Identities, Match, Person, field_label};
use crate::privacy::Privacy;
use crate::volume::possible_copies;

use super::media::{InputKind, MediaInput};
use super::report::{Findings, disclaimers, how_to_view, request_text, verdict, what_to_do};
use super::{
    Album, DoctorOptions, DoctorReport, FileIssue, InputReport, Issue, Language, MediaReport,
    NonDicomEntry, PatientReport, Progress, SeriesReport, Severity, Status, StudyReport,
    SummaryReport,
};

mod compression;
mod failures;
mod files;
mod gaps;
mod grid;
mod lost;
mod media_checks;
mod names;
mod numbers;
mod objects;
mod patients;
mod places;
mod scan;
mod series;
mod stacks;
mod units;
mod views;
use failures::{FailKind, FailedRecord, issues_without_series};
use files::{Category, categorize, extension, has_number, in_program_folder, is_dicomdir};
use media_checks::{audit_index, listing_issues};
use names::body_part_label;
use numbers::SeriesNumbers;
use objects::{Strange, StrangeObjects, fields_of, object_files, object_issues};
use patients::{Claim, tell_apart};
use scan::{Content, compare_pixels, previews, scan_files};
use series::{ParsedImage, SeriesContext, SeriesDraft, build_series, study_summary, three_d_rank};

/// File and frame of the slices that a preview may be taken from.
type Slices = Vec<(usize, usize)>;

/// ZIP files inside the copy that are opened to see what they hold.
const MAX_NESTED_ZIPS: usize = 20;
/// With more series than this, previews are smaller to keep the report light.
const MANY_SERIES: usize = 40;

#[derive(Debug, Default)]
struct StudyDraft {
    first_file: usize,
    description: Option<String>,
    identities: Identities,
    series: BTreeMap<String, SeriesDraft>,
    /// Damaged files that say their study but not their series.
    orphans: Vec<FailedRecord>,
    numbers: SeriesNumbers,
}

type Studies = BTreeMap<Option<String>, StudyDraft>;

fn folder_of(key: &str) -> &str {
    key.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Groups images by study and series. Also returns the failures that belong
/// to no known study, and the objects that may not be of the same patient.
fn group(
    images: Vec<ParsedImage>,
    failed: Vec<FailedRecord>,
    objects: &[FailedRecord],
) -> (Studies, Vec<FailedRecord>, StrangeObjects) {
    let mut studies = Studies::new();
    fn study(studies: &mut Studies, uid: Option<String>, file: usize) -> &mut StudyDraft {
        let draft = studies.entry(uid).or_insert_with(|| StudyDraft {
            first_file: file,
            ..StudyDraft::default()
        });
        draft.first_file = draft.first_file.min(file);
        draft
    }
    for parsed in images {
        let image = &parsed.image;
        let draft = study(&mut studies, image.study_uid.clone(), parsed.file_index);
        if draft.description.is_none() {
            draft.description.clone_from(&image.study_description);
        }
        let person = Person::from(image);
        draft
            .identities
            .add(person.clone(), image.accession_number.as_deref());
        draft.numbers.add(&image.series_uid, image.instance_number);
        let series = draft.series.entry(image.series_uid.clone()).or_default();
        series.describe(
            Some(&image.modality),
            image.body_part.as_deref(),
            image.series_description.as_deref(),
            &image.image_type,
        );
        series.people.insert(person);
        series.parsed.push(parsed);
    }
    // A damaged file may only say its series: that names its study.
    let owners: BTreeMap<String, Option<String>> = studies
        .iter()
        .flat_map(|(uid, draft)| draft.series.keys().map(|key| (key.clone(), uid.clone())))
        .collect();
    let mut unknown = Vec::new();
    for record in failed {
        let summary = &record.summary;
        let study_uid = match (&summary.study_uid, &summary.series_uid) {
            (None, None) => {
                unknown.push(record);
                continue;
            }
            (None, Some(series)) => owners.get(series).cloned().flatten(),
            (some, _) => some.clone(),
        };
        let draft = study(&mut studies, study_uid, record.file_index);
        let person = Person::from(summary);
        draft
            .identities
            .add(person.clone(), summary.accession_number.as_deref());
        if let Some(series_uid) = summary.series_uid.clone() {
            draft.numbers.add(&series_uid, summary.instance_number);
            let series = draft.series.entry(series_uid).or_default();
            series.describe(summary.modality.as_deref(), None, None, &summary.image_type);
            series.people.insert(person);
            series.failed.push(record);
        } else {
            draft.orphans.push(record);
        }
    }
    // Reports and annotations may be numbered along with the images, but not
    // those of somebody else.
    let strange = StrangeObjects::find(&studies, objects);
    let own = objects
        .iter()
        .filter(|record| !strange.is_of_another(record));
    for summary in own.map(|record| &record.summary) {
        if let Some(draft) = studies.get_mut(&summary.study_uid)
            && let Some(series_uid) = &summary.series_uid
        {
            draft.numbers.add(series_uid, summary.instance_number);
        }
    }
    (studies, unknown, strange)
}

/// Everything in the copy that is not a DICOM file.
struct OtherFiles {
    entries: Vec<NonDicomEntry>,
    damaged: usize,
    zeroed: usize,
    zips_with_images: usize,
    has_viewer: bool,
}

fn describe_other_files(
    media: &MediaInput,
    others: &[(usize, Vec<u8>)],
    image_keys: &BTreeSet<String>,
    listed: &BTreeSet<String>,
    lang: Language,
    privacy: &Privacy,
) -> OtherFiles {
    let extensions: BTreeSet<String> = image_keys
        .iter()
        .map(|key| extension(key))
        .filter(|ext| !ext.is_empty())
        .collect();
    let image_folders: BTreeSet<&str> = image_keys
        .iter()
        .chain(listed)
        .map(|key| folder_of(key))
        .collect();
    let numbered = !image_keys.is_empty() && image_keys.iter().all(|key| has_number(key));
    let mut out = OtherFiles {
        entries: Vec::with_capacity(others.len()),
        damaged: 0,
        zeroed: 0,
        zips_with_images: 0,
        has_viewer: false,
    };
    let mut nested = 0usize;
    for (index, prefix) in others {
        let file = &media.files[*index];
        let expected = listed.contains(&file.key);
        let mut category = categorize(&file.key, prefix, expected, &extensions);
        if category.is_damage() && !expected {
            let among_images = image_folders.contains(folder_of(&file.key));
            // The index says which files are images. One it does not name,
            // away from the images, is part of the viewer.
            let of_viewer = !listed.is_empty() || in_program_folder(&file.key);
            let unlike_images = !has_number(&file.key) && (!among_images || numbered);
            if of_viewer && !among_images || unlike_images {
                category = Category::Other;
            }
        }
        if category == Category::Archive && nested < MAX_NESTED_ZIPS {
            nested += 1;
            if media.nested_zip_has_images(file) == Some(true) {
                out.zips_with_images += 1;
            }
        }
        out.damaged += usize::from(category.is_damage());
        out.zeroed += usize::from(category == Category::Zeroed);
        out.has_viewer |= matches!(category, Category::Viewer | Category::Autorun);
        out.entries.push(NonDicomEntry {
            category: category.label(lang).to_string(),
            label: (lang.texts().words.file)(&(index + 1).to_string()),
            message: category.message(lang).to_string(),
            file: privacy.file(&file.key),
            suspicious: category.is_damage(),
        });
    }
    out
}

fn identity_issue(identities: &Identities, lang: Language) -> Option<Issue> {
    let fields: Vec<String> = identities
        .differing_fields()
        .into_iter()
        .map(|field| field_label(lang, field).to_string())
        .collect();
    let fields = fields.join(", ");
    let texts = &lang.texts().findings;
    match identities.worst() {
        Match::Same => None,
        Match::Unclear => Some(Issue::new(
            "identity_unclear",
            Severity::Notice,
            (texts.identity_unclear)(&fields),
        )),
        Match::Different => Some(Issue::new(
            "multiple_patients",
            Severity::Defect,
            (texts.several_patients)(&fields),
        )),
    }
}

/// Number of the patient of each series of a study, by its UID.
type Whose<'a> = BTreeMap<&'a str, Option<usize>>;

/// Who the patients are.
struct Patients<'a> {
    reports: Vec<PatientReport>,
    /// The studies in the order in which they are shown: those of the same
    /// patient together.
    ordered: Vec<(&'a Option<String>, Whose<'a>)>,
    /// Whether it is not known if some of them are the same person.
    doubt: bool,
}

fn by_patient(studies: &Studies, lang: Language) -> Patients<'_> {
    let mut claims = Vec::new();
    for (uid, draft) in studies {
        claims.extend(draft.series.values().map(|series| Claim {
            study: uid.as_deref(),
            first_file: series.first_file(),
            people: &series.people,
        }));
    }
    let told = tell_apart(&claims, lang);
    let mut numbers = told.of_claims.into_iter();
    let mut ordered: Vec<_> = studies
        .iter()
        .map(|(uid, draft)| {
            let series = draft.series.keys().map(String::as_str);
            (uid, series.zip(numbers.by_ref()).collect::<Whose<'_>>())
        })
        .collect();
    ordered.sort_by_key(|(uid, whose)| {
        let patient = whose.values().flatten().min().copied();
        (patient.unwrap_or(usize::MAX), studies[*uid].first_file)
    });
    Patients {
        reports: told.patients,
        ordered,
        doubt: told.doubt,
    }
}

/// Which files they are, and what is wrong with each one.
fn file_issues<'a>(
    context: &SeriesContext<'_>,
    records: impl IntoIterator<Item = &'a FailedRecord>,
) -> Vec<FileIssue> {
    let one = |record: &FailedRecord| {
        let key = &context.media.files[record.file_index].key;
        record.file_issue(context.lang, context.privacy, key)
    };
    records.into_iter().map(one).collect()
}

fn build_study(
    context: &SeriesContext<'_>,
    uid: Option<&str>,
    draft: &StudyDraft,
    shared: &BTreeSet<&str>,
    whose: &Whose<'_>,
    strange: &[Strange],
) -> (StudyReport, Vec<(Slices, Album)>) {
    let (lang, privacy) = (context.lang, context.privacy);
    let mut built = Vec::new();
    let only_secondary = !draft.series.values().any(SeriesDraft::is_original_stack);
    for (series_uid, series_draft) in &draft.series {
        let shared = shared.contains(series_uid.as_str());
        let mut parts = build_series(
            context,
            series_uid,
            series_draft,
            only_secondary,
            // The other study has the rest of the numbers.
            (!shared).then_some(&draft.numbers),
        );
        for part in &mut parts {
            part.report.patient = whose[series_uid.as_str()];
        }
        if shared {
            for part in &mut parts {
                let report = &mut part.report;
                report.issues.push(Issue::new(
                    "series_across_studies",
                    Severity::Notice,
                    lang.texts().findings.across_studies.to_string(),
                ));
                report.status_code = Status::new(&report.issues, report.usable);
                report.status = report.status_code.label(lang).to_string();
            }
        }
        built.extend(parts);
    }
    built.sort_by_key(|part| (part.report.patient, part.role, three_d_rank(&part.report)));
    let (series, images): (Vec<SeriesReport>, Vec<_>) = built
        .into_iter()
        .map(|part| (part.report, (part.preview, part.album)))
        .unzip();

    let mut issues: Vec<Issue> = identity_issue(&draft.identities, lang)
        .into_iter()
        .collect();
    let mut fields = match draft.identities.worst() {
        Match::Same => Vec::new(),
        _ => draft.identities.differing_fields(),
    };
    for field in fields_of(strange) {
        if !fields.contains(&field) {
            fields.push(field);
        }
    }
    issues.extend(object_issues(strange, lang));
    let inconsistent = !issues.is_empty();
    issues.extend(issues_without_series(&draft.orphans, lang, privacy));
    let mut files = file_issues(context, &draft.orphans);
    files.extend(object_files(strange, context.media, lang, privacy));
    let usable = series.iter().any(|series| series.usable);
    let status = Status::new(
        issues
            .iter()
            .chain(series.iter().flat_map(|series| &series.issues)),
        usable,
    );
    let image_count = series.iter().map(|series| series.image_count).sum();
    let opened: usize = series
        .iter()
        .map(|series| series.readable_image_count)
        .sum();
    let texts = &lang.texts().study;
    let mut modalities: Vec<String> = Vec::new();
    for entry in &series {
        if !modalities.contains(&entry.modality) {
            modalities.push(entry.modality.clone());
        }
    }
    let raw_body_part = draft
        .series
        .values()
        .find_map(|series| privacy.body_part(series.body_part.as_deref()));
    let report = StudyReport {
        study_id: String::new(),
        uid: uid.map(|uid| privacy.uid(uid)),
        description: privacy.free_text(draft.description.as_deref()),
        what_it_is: study_summary(lang, &series, image_count),
        status: status.label(lang).to_string(),
        status_code: status,
        modality: (!modalities.is_empty()).then(|| modalities.join(", ")),
        body_part: body_part_label(lang, raw_body_part.as_deref()),
        image_count,
        series_count: series.len(),
        usable,
        usable_reason: match status {
            Status::Ok => texts.fine.to_string(),
            Status::Unusable if opened > 0 => lang.count(&texts.blank, opened),
            Status::Unusable | Status::Unchecked | Status::NoStudies => {
                texts.nothing_opens.to_string()
            }
            Status::Notice | Status::Problem => texts.see_notes.to_string(),
        },
        identity_inconsistent: inconsistent,
        identity_inconsistent_fields: fields.into_iter().map(str::to_string).collect(),
        recommended_series_ids: Vec::new(),
        issues,
        file_issues: files,
        series,
    };
    (report, images)
}

/// Numbers everything and marks the series to use in 3D. Returns their ids,
/// best first.
fn number_and_recommend(studies: &mut [StudyReport]) -> Vec<String> {
    let mut next = 1usize;
    for (index, study) in studies.iter_mut().enumerate() {
        study.study_id = format!("study-{}", index + 1);
        // Series are sorted: the first volume is the best of its study, for
        // each patient.
        let mut preferred = true;
        let mut patient = None;
        for series in &mut study.series {
            if series.patient != patient {
                patient = series.patient;
                preferred = true;
            }
            series.series_id = format!("series-{next}");
            series.study_id.clone_from(&study.study_id);
            next += 1;
            if series.use_for_3d {
                series.preferred_for_3d = std::mem::take(&mut preferred);
                study.recommended_series_ids.push(series.series_id.clone());
            }
        }
    }
    let mut candidates: Vec<&SeriesReport> = studies
        .iter()
        .flat_map(|study| &study.series)
        .filter(|series| series.use_for_3d)
        .collect();
    candidates.sort_by_key(|series| three_d_rank(series));
    candidates
        .into_iter()
        .map(|series| series.series_id.clone())
        .collect()
}

fn add_previews(
    media: &MediaInput,
    studies: &mut [StudyReport],
    albums: &[Album],
    candidates: &[Slices],
) {
    let digests = albums.iter().flat_map(|album| &album.digests);
    let digests = digests.map(|(&file, &digest)| (file, digest)).collect();
    let max_side = if candidates.len() > MANY_SERIES {
        96
    } else {
        240
    };
    let images = previews(media, &digests, candidates, max_side);
    let series = studies.iter_mut().flat_map(|study| &mut study.series);
    for (series, image) in series.zip(images) {
        series.thumbnail_data_uri = image;
    }
}

fn other_file_issues(files: &OtherFiles, lang: Language) -> Vec<Issue> {
    let texts = &lang.texts().copy;
    let mut issues = Vec::new();
    if files.damaged > 0 {
        issues.push(Issue::counted(
            "damaged_files",
            Severity::Defect,
            files.damaged,
            lang.count(&texts.damaged_files, files.damaged),
        ));
    }
    if files.zips_with_images > 0 {
        issues.push(Issue::counted(
            "nested_zip",
            Severity::Notice,
            files.zips_with_images,
            lang.count(&texts.nested_zip, files.zips_with_images),
        ));
    }
    issues
}

fn copy_issues(
    studies: &Studies,
    unknown: &[FailedRecord],
    [objects, damaged_objects]: [usize; 2],
    strange: &[Strange],
    doubt: bool,
    lang: Language,
    privacy: &Privacy,
) -> Vec<Issue> {
    let mut issues = issues_without_series(unknown, lang, privacy);
    if damaged_objects > 0 {
        issues.push(Issue::counted(
            "damaged_objects",
            Severity::Defect,
            damaged_objects,
            lang.count(&lang.texts().copy.damaged_objects, damaged_objects),
        ));
    }
    // Within one study it is said there; here, only between studies.
    let mut everyone = Identities::default();
    for study in studies.values() {
        everyone.add_people(&study.identities);
    }
    let already = studies
        .values()
        .map(|study| study.identities.worst())
        .max()
        .unwrap_or(Match::Same);
    if everyone.worst() > already {
        issues.extend(identity_issue(&everyone, lang));
    } else if doubt {
        // Nothing differs, or not more than in some study, but it is not
        // enough to say that they are one person.
        issues.push(Issue::new(
            "identity_unclear",
            Severity::Notice,
            lang.texts().findings.identity_unknown.to_string(),
        ));
    }
    issues.extend(object_issues(strange, lang));
    if objects > 0 {
        issues.push(Issue::counted(
            "non_image_objects",
            Severity::Info,
            objects,
            lang.count(&lang.texts().copy.other_objects, objects),
        ));
    }
    issues
}

pub(crate) fn analyze_media(
    media: &MediaInput,
    options: &DoctorOptions,
    path: &Path,
    progress: &Progress,
) -> (DoctorReport, Vec<Album>) {
    let lang = options.lang;
    let privacy = Privacy::new(options.show_free_text, options.show_uids, options.salt);

    let wanted: Vec<usize> = (0..media.files.len())
        .filter(|&index| !is_dicomdir(&media.files[index].key))
        .collect();
    let mut images: Vec<ParsedImage> = Vec::new();
    let mut failed: Vec<FailedRecord> = Vec::new();
    let mut others: Vec<(usize, Vec<u8>)> = Vec::new();
    for (file_index, content) in scan_files(media, &wanted, lang, progress) {
        match content {
            Content::Image {
                image,
                digest,
                frames,
                zeros,
                irregularities,
            } => images.push(ParsedImage {
                file_index,
                image: *image,
                digest,
                frames,
                zeros,
                irregularities,
            }),
            Content::Failed(record) => failed.push(*record),
            Content::Other(prefix) => others.push((file_index, prefix)),
        }
    }
    let (object_records, failed): (Vec<_>, Vec<_>) = failed
        .into_iter()
        .partition(|record| matches!(record.kind, FailKind::NonImage | FailKind::DamagedObject));
    let is_damaged = |record: &&FailedRecord| record.kind == FailKind::DamagedObject;
    let damaged_objects: Vec<_> = object_records.iter().filter(is_damaged).collect();
    let objects = object_records.len();
    let corrupt_frames: usize = images.iter().map(|image| image.frames.corrupt.len()).sum();
    let failed_count = failed.len() + corrupt_frames;

    let image_keys: BTreeSet<String> = images
        .iter()
        .map(|image| image.file_index)
        .chain(failed.iter().map(|record| record.file_index))
        .map(|index| media.files[index].key.clone())
        .collect();
    let index = audit_index(media, &image_keys, lang, &privacy);
    let (mut media_issues, zip_report) = listing_issues(media, lang, &privacy);
    let mut other_files =
        describe_other_files(media, &others, &image_keys, &index.listed, lang, &privacy);
    // Images that lost their first bytes begin at the file header.
    let beheaded = others.iter().any(|(_, prefix)| {
        prefix.starts_with(&[2, 0]) && matches!(prefix.get(4..6), Some(b"UL" | b"OB" | b"UI"))
    });
    // Without any trace of a study, odd files are just files.
    let no_studies = image_keys.is_empty()
        && objects == 0
        && index.report.is_none()
        && other_files.zeroed == 0
        && !beheaded
        && media_issues.is_empty();
    if no_studies {
        other_files.damaged = 0;
        other_files.entries.clear();
    }
    media_issues.extend(index.issues);
    media_issues.extend(other_file_issues(&other_files, lang));

    progress.note(lang.texts().console.preparing);
    let copies = possible_copies(images.iter().map(|parsed| &parsed.image));
    let of_copies: Vec<(usize, u128)> = copies
        .iter()
        .map(|&at| (images[at].file_index, images[at].digest))
        .collect();
    for (at, digests) in copies.into_iter().zip(compare_pixels(media, &of_copies)) {
        if let Some(digests) = digests {
            images[at].image.pixel_digests = digests;
        }
    }
    let (studies, unknown, strange) = group(images, failed, &object_records);
    let is_normal = |record: &&FailedRecord| !is_damaged(record) && !strange.has(record);
    let normal_objects = object_records.iter().filter(is_normal).count();
    let patients = by_patient(&studies, lang);
    let mut issues = media_issues.clone();
    issues.extend(copy_issues(
        &studies,
        &unknown,
        [normal_objects, damaged_objects.len()],
        &strange.of_copy,
        patients.doubt,
        lang,
        &privacy,
    ));
    let mut seen = BTreeSet::new();
    let shared: BTreeSet<&str> = studies
        .values()
        .flat_map(|study| study.series.keys())
        .map(String::as_str)
        .filter(|uid| !seen.insert(*uid))
        .collect();
    let context = SeriesContext {
        lang,
        privacy: &privacy,
        media,
    };
    let mut reports = Vec::new();
    let mut images = Vec::new();
    for (uid, whose) in &patients.ordered {
        let draft = &studies[*uid];
        let objects = strange.of_study(uid);
        let (report, of_study) =
            build_study(&context, uid.as_deref(), draft, &shared, whose, objects);
        reports.push(report);
        images.extend(of_study);
    }
    let (candidates, albums): (Vec<Slices>, Vec<Album>) = images.into_iter().unzip();
    let recommended = number_and_recommend(&mut reports);
    if options.show_thumbnails {
        add_previews(media, &mut reports, &albums, &candidates);
    }

    let all_series = || reports.iter().flat_map(|study| &study.series);
    let opened: usize = all_series().map(|series| series.readable_image_count).sum();
    let total = opened + failed_count + other_files.damaged;
    if opened == 0 && total == 0 && !no_studies && media_issues.is_empty() {
        // Nothing is wrong with what is there, as far as can be told.
        issues.push(Issue::new(
            "no_images",
            Severity::Notice,
            lang.texts().copy.no_images.to_string(),
        ));
    }
    let usable_series = all_series().filter(|series| series.usable).count();
    let every_issue = issues
        .iter()
        .chain(reports.iter().flat_map(|study| &study.issues))
        .chain(all_series().flat_map(|series| &series.issues));
    let status = if no_studies {
        Status::NoStudies
    } else {
        Status::new(every_issue, usable_series > 0)
    };
    let mut loose_files = file_issues(&context, unknown.iter().chain(damaged_objects));
    loose_files.extend(object_files(&strange.of_copy, media, lang, &privacy));
    let findings = Findings {
        lang,
        status,
        opened,
        total,
        issues: &issues,
        studies: &reports,
    };
    let verdict = verdict(&findings);
    let level = status.label(lang).to_string();
    let request_text = request_text(&findings);
    let what_to_do = what_to_do(&findings);
    let how_to_view = how_to_view(&findings, other_files.has_viewer);
    let words = &lang.texts().words;
    let (kind, kind_code) = match media.kind {
        InputKind::Folder => (words.folder, "folder"),
        InputKind::Zip => (words.zip, "zip"),
    };
    let disclaimers = disclaimers(lang, privacy.show_free_text);
    let index_count = |of: fn(&super::DicomDirReport) -> usize| index.report.as_ref().map_or(0, of);
    let report = DoctorReport {
        tool: "trasluz-doctor".to_string(),
        schema_version: 2,
        uids_replaced: !privacy.show_uids,
        language: lang.code().to_string(),
        verdict_level: level.clone(),
        verdict_code: status,
        input: InputReport {
            kind: kind.to_string(),
            kind_code,
            file_count: media.files.len(),
            source: path
                .file_name()
                .filter(|_| privacy.show_free_text)
                .map(|name| name.to_string_lossy().into_owned()),
        },
        completeness: words.undetermined.to_string(),
        summary: SummaryReport {
            headline: if no_studies {
                verdict.clone()
            } else {
                format!("{level}. {verdict}")
            },
            status: level,
            study_count: reports.len(),
            series_count: all_series().count(),
            image_file_count: total,
            usable_series_count: usable_series,
            unusable_series_count: all_series().count() - usable_series,
            series_without_volume_count: all_series()
                .filter(|series| series.volume_code.is_missed())
                .count(),
            recommended_series: recommended.clone(),
            non_dicom_count: other_files.entries.len(),
            dicomdir_missing_count: index_count(|dir| dir.missing_count),
            dicomdir_unreferenced_count: index_count(|dir| dir.unreferenced_count),
            open_image_count: opened,
            three_d_affected: all_series().any(|series| series.three_d_affected),
        },
        verdict,
        media: MediaReport {
            kind: kind.to_string(),
            file_count: media.files.len(),
            dicomdir: index.report,
            zip: zip_report,
            problems: media_issues,
        },
        non_dicom: other_files.entries,
        file_issues: loose_files,
        issues,
        patients: patients.reports,
        recommended_for_3d_series: recommended.clone(),
        recommended_series: recommended,
        what_to_do,
        request_text,
        how_to_view,
        thumbnails_warning: disclaimers.thumbnails.clone(),
        disclaimers,
        studies: reports,
    };
    (report, albums)
}
