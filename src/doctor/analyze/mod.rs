//! Turns the files of a copy into a report.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::media::{InputKind, MediaInput};
use super::report::{Findings, disclaimers, how_to_view, request_text, verdict, what_to_do};
use super::text::sentence;
use super::{
    DoctorOptions, DoctorReport, InputReport, Issue, Language, MediaReport, NonDicomEntry, Privacy,
    Progress, SeriesReport, Severity, Status, StudyReport, SummaryReport,
};

mod compression;
mod failures;
mod files;
mod identity;
mod lost;
mod media_checks;
mod names;
mod numbers;
mod scan;
mod series;

use failures::{FailKind, FailedRecord, failure_issues};
use files::{Category, categorize, extension, has_number, in_program_folder, is_dicomdir};
use identity::{Identities, Match, Person, field_label};
use media_checks::{audit_index, listing_issues};
use names::body_part_label;
use numbers::SeriesNumbers;
use scan::{Content, previews, scan_files};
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
/// to no known study.
fn group(
    images: Vec<ParsedImage>,
    failed: Vec<FailedRecord>,
    objects: &[FailedRecord],
) -> (Studies, Vec<FailedRecord>) {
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
        draft.identities.add(
            Person::new(
                image.patient_name.as_deref(),
                image.patient_id.as_deref(),
                image.patient_birth_date.as_deref(),
            ),
            image.accession_number.as_deref(),
        );
        draft.numbers.add(&image.series_uid, image.instance_number);
        let series = draft.series.entry(image.series_uid.clone()).or_default();
        series.describe(
            Some(&image.modality),
            image.body_part.as_deref(),
            image.series_description.as_deref(),
            &image.image_type,
        );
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
        draft.identities.add(
            Person::new(
                summary.patient_name.as_deref(),
                summary.patient_id.as_deref(),
                summary.patient_birth_date.as_deref(),
            ),
            summary.accession_number.as_deref(),
        );
        if let Some(series_uid) = summary.series_uid.clone() {
            draft.numbers.add(&series_uid, summary.instance_number);
            let series = draft.series.entry(series_uid).or_default();
            series.describe(summary.modality.as_deref(), None, None, &summary.image_type);
            series.failed.push(record);
        } else {
            draft.orphans.push(record);
        }
    }
    // Reports and annotations may be numbered along with the images.
    for summary in objects.iter().map(|record| &record.summary) {
        if let Some(draft) = studies.get_mut(&summary.study_uid)
            && let Some(series_uid) = &summary.series_uid
        {
            draft.numbers.add(series_uid, summary.instance_number);
        }
    }
    (studies, unknown)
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
            label: match lang {
                Language::Es => format!("archivo {}", index + 1),
                Language::En => format!("file {}", index + 1),
            },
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
    match identities.worst() {
        Match::Same => None,
        Match::Unclear => Some(Issue::new(
            "identity_unclear",
            Severity::Notice,
            match lang {
                Language::Es => format!(
                    "Los datos del paciente no coinciden en todas las imágenes ({fields}). Puede ser la misma persona, escrita de dos maneras; compruébelo."
                ),
                Language::En => format!(
                    "The patient data differ between images ({fields}). It may be one person written in two ways; check it."
                ),
            },
        )),
        Match::Different => Some(Issue::new(
            "multiple_patients",
            Severity::Defect,
            match lang {
                Language::Es => {
                    format!("Hay imágenes de más de un paciente (cambia: {fields}).")
                }
                Language::En => {
                    format!("There are images of more than one patient (differing: {fields}).")
                }
            },
        )),
    }
}

fn build_study(
    context: &SeriesContext<'_>,
    uid: Option<&str>,
    draft: &StudyDraft,
    shared: &BTreeSet<&str>,
) -> (StudyReport, Vec<Slices>) {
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
        if shared {
            for part in &mut parts {
                let report = &mut part.report;
                report.issues.push(Issue::new(
                    "series_across_studies",
                    Severity::Notice,
                    lang.pick(
                        "Esta serie está repartida entre dos estudios; algunos programas la mostrarán a trozos.",
                        "This series is spread over two studies; some programs will show it in pieces.",
                    )
                    .to_string(),
                ));
                report.status_code = Status::new(&report.issues, report.usable);
                report.status = report.status_code.label(lang).to_string();
            }
        }
        built.extend(parts);
    }
    built.sort_by_key(|part| (part.role, three_d_rank(&part.report)));
    let (series, candidates): (Vec<SeriesReport>, Vec<_>) = built
        .into_iter()
        .map(|part| (part.report, part.preview))
        .unzip();

    let mut issues: Vec<Issue> = identity_issue(&draft.identities, lang)
        .into_iter()
        .collect();
    issues.extend(failure_issues(&draft.orphans, lang, privacy));
    let inconsistent = draft.identities.worst() != Match::Same;
    let usable = series.iter().any(|series| series.usable);
    let status = Status::new(
        issues
            .iter()
            .chain(series.iter().flat_map(|series| &series.issues)),
        usable,
    );
    let image_count = series.iter().map(|series| series.image_count).sum();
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
            Status::Ok => lang.pick(
                "No he encontrado problemas en este estudio.",
                "I found no problems in this study.",
            ),
            Status::Unusable | Status::Unchecked | Status::NoStudies => lang.pick(
                "No se abre ninguna imagen de este estudio.",
                "No image of this study can be opened.",
            ),
            Status::Notice | Status::Problem => lang.pick(
                "Se puede usar; mire los avisos de cada serie.",
                "It can be used; see the notes of each series.",
            ),
        }
        .to_string(),
        identity_inconsistent: inconsistent,
        identity_inconsistent_fields: if inconsistent {
            draft
                .identities
                .differing_fields()
                .into_iter()
                .map(str::to_string)
                .collect()
        } else {
            Vec::new()
        },
        recommended_series_ids: Vec::new(),
        issues,
        file_issues: draft
            .orphans
            .iter()
            .map(|record| {
                let key = &context.media.files[record.file_index].key;
                record.file_issue(lang, privacy, key)
            })
            .collect(),
        series,
    };
    (report, candidates)
}

/// Numbers everything and marks the series to use in 3D. Returns their ids,
/// best first.
fn number_and_recommend(studies: &mut [StudyReport]) -> Vec<String> {
    let mut next = 1usize;
    for (index, study) in studies.iter_mut().enumerate() {
        study.study_id = format!("study-{}", index + 1);
        // Series are sorted: the first volume is the best of its study.
        let mut preferred = true;
        for series in &mut study.series {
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

fn add_previews(media: &MediaInput, studies: &mut [StudyReport], candidates: &[Slices]) {
    let max_side = if candidates.len() > MANY_SERIES {
        96
    } else {
        240
    };
    let images = previews(media, candidates, max_side);
    let series = studies.iter_mut().flat_map(|study| &mut study.series);
    for (series, image) in series.zip(images) {
        series.thumbnail_data_uri = image;
    }
}

fn other_file_issues(files: &OtherFiles, lang: Language) -> Vec<Issue> {
    let mut issues = Vec::new();
    if files.damaged > 0 {
        issues.push(Issue::counted(
            "damaged_files",
            Severity::Defect,
            files.damaged,
            sentence(
                lang,
                files.damaged,
                (
                    "1 archivo que debería ser una imagen está vacío, cortado o dañado.",
                    "{} archivos que deberían ser imágenes están vacíos, cortados o dañados.",
                ),
                (
                    "1 file that should be an image is empty, truncated or damaged.",
                    "{} files that should be images are empty, truncated or damaged.",
                ),
            ),
        ));
    }
    if files.zips_with_images > 0 {
        issues.push(Issue::counted(
            "nested_zip",
            Severity::Notice,
            files.zips_with_images,
            sentence(
                lang,
                files.zips_with_images,
                (
                    "Dentro hay un ZIP con más imágenes, que no se han comprobado. Arrastre ese ZIP para comprobarlas.",
                    "Dentro hay {} ZIP con más imágenes, que no se han comprobado. Arrástrelos de uno en uno para comprobarlas.",
                ),
                (
                    "There is a ZIP inside with more images, which were not checked. Drop that ZIP to check them.",
                    "There are {} ZIP files inside with more images, which were not checked. Drop them one by one to check them.",
                ),
            ),
        ));
    }
    issues
}

fn copy_issues(
    studies: &Studies,
    unknown: &[FailedRecord],
    objects: usize,
    lang: Language,
    privacy: &Privacy,
) -> Vec<Issue> {
    let mut issues = failure_issues(unknown, lang, privacy);
    // Within one study it is said there; here, only between studies.
    let mut everyone = Identities::default();
    for study in studies.values() {
        everyone
            .people
            .extend(study.identities.people.iter().cloned());
    }
    let already = studies
        .values()
        .map(|study| study.identities.worst())
        .max()
        .unwrap_or(Match::Same);
    if everyone.worst() > already {
        issues.extend(identity_issue(&everyone, lang));
    }
    if objects > 0 {
        issues.push(Issue::counted(
            "non_image_objects",
            Severity::Info,
            objects,
            sentence(
                lang,
                objects,
                (
                    "Hay 1 archivo DICOM que no es una imagen (un informe o unas marcas); es normal.",
                    "Hay {} archivos DICOM que no son imágenes (informes o marcas); es normal.",
                ),
                (
                    "There is 1 DICOM file that is not an image (a report or annotations); this is normal.",
                    "There are {} DICOM files that are not images (reports or annotations); this is normal.",
                ),
            ),
        ));
    }
    issues
}

pub(crate) fn analyze_media(
    media: &MediaInput,
    options: &DoctorOptions,
    path: &Path,
    progress: &Progress,
) -> DoctorReport {
    let lang = options.lang;
    let privacy = Privacy::new(options);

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
                frames,
                zeros,
                irregularities,
            } => images.push(ParsedImage {
                file_index,
                image: *image,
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
        .partition(|record| record.kind == FailKind::NonImage);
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

    let (studies, unknown) = group(images, failed, &object_records);
    let mut issues = media_issues.clone();
    issues.extend(copy_issues(&studies, &unknown, objects, lang, &privacy));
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
    let mut ordered: Vec<_> = studies.iter().collect();
    ordered.sort_by_key(|(_, draft)| draft.first_file);
    let mut reports = Vec::new();
    let mut candidates = Vec::new();
    for (uid, draft) in ordered {
        let (report, preview) = build_study(&context, uid.as_deref(), draft, &shared);
        reports.push(report);
        candidates.extend(preview);
    }
    let recommended = number_and_recommend(&mut reports);
    add_previews(media, &mut reports, &candidates);

    let all_series = || reports.iter().flat_map(|study| &study.series);
    let opened: usize = all_series().map(|series| series.readable_image_count).sum();
    let total = opened + failed_count + other_files.damaged;
    if opened == 0 && total == 0 && !no_studies && media_issues.is_empty() {
        issues.push(Issue::new(
            "no_images",
            Severity::Defect,
            lang.pick(
                "Hay archivos de un estudio, pero ninguna imagen.",
                "There are files of a study, but no images.",
            )
            .to_string(),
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
    let kind = match media.kind {
        InputKind::Folder => lang.pick("carpeta", "folder"),
        InputKind::Zip => lang.pick("ZIP", "zip"),
    };
    let disclaimers = disclaimers(lang, privacy.show_free_text);
    let index_count = |of: fn(&super::DicomDirReport) -> usize| index.report.as_ref().map_or(0, of);
    DoctorReport {
        tool: "trasluz-doctor".to_string(),
        schema_version: 2,
        uids_replaced: !privacy.show_uids,
        language: lang.code().to_string(),
        verdict_level: level.clone(),
        verdict_code: status,
        input: InputReport {
            kind: kind.to_string(),
            file_count: media.files.len(),
            source: path
                .file_name()
                .filter(|_| privacy.show_free_text)
                .map(|name| name.to_string_lossy().into_owned()),
        },
        completeness: lang.pick("no se puede determinar", "unknown").to_string(),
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
        issues,
        recommended_for_3d_series: recommended.clone(),
        recommended_series: recommended,
        what_to_do,
        request_text,
        how_to_view,
        thumbnails_warning: disclaimers.thumbnails.clone(),
        disclaimers,
        studies: reports,
    }
}
