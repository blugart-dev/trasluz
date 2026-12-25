use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Condvar, Mutex, OnceLock};

use crate::dicom::{
    DEFAULT_DECODE_MEMORY_BUDGET_BYTES, DicomImage, DicomSummary, configured_decode_memory_budget,
    parse_dicom_metadata, parse_dicom_with_memory_limit, scan_dicom_summary,
};
use crate::error::Error;

use super::media::{InputKind, MediaInput};
use super::report::{build_request_text, disclaimers};
use super::zip::MAX_DICOM_FILE_BYTES;
use super::{
    DoctorOptions, DoctorReport, InputReport, Issue, Language, MediaReport, NonDicomEntry, Privacy,
    StudyReport, SummaryReport,
};

mod dicomdir;
mod failures;
mod names;
mod series;
mod series_meta;

use dicomdir::{audit_dicomdir, media_issues};
use failures::{
    FailedRecord, classify_failure, failure_from_read_error, is_suspicious_category,
    non_dicom_category, non_dicom_label, non_dicom_message,
};
use names::{
    body_part_label, non_dicom_category_label, open_images_clause, status_cannot, status_complete,
    status_problems,
};
use series::{build_series_reports, study_body_part, study_modality_label};
use series_meta::identity_field_label;

pub(super) const MAX_IMAGE_BYTES: usize = MAX_DICOM_FILE_BYTES;

fn is_dicom_extension(key: &str) -> bool {
    key.rsplit('.')
        .next()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dcm") || ext.eq_ignore_ascii_case("dicom"))
}

#[derive(Debug, Default)]
struct IdentitySet {
    patient_name: BTreeSet<String>,
    patient_id: BTreeSet<String>,
    patient_birth_date: BTreeSet<String>,
    accession_number: BTreeSet<String>,
}

impl IdentitySet {
    fn add_image(&mut self, image: &DicomImage) {
        for (slot, value) in [
            (&mut self.patient_name, &image.patient_name),
            (&mut self.patient_id, &image.patient_id),
            (&mut self.patient_birth_date, &image.patient_birth_date),
            (&mut self.accession_number, &image.accession_number),
        ] {
            if let Some(value) = value.as_ref().filter(|value| !value.is_empty()) {
                slot.insert(value.clone());
            }
        }
    }

    fn add_summary(&mut self, summary: &DicomSummary) {
        for (slot, value) in [
            (&mut self.patient_name, &summary.patient_name),
            (&mut self.patient_id, &summary.patient_id),
            (&mut self.patient_birth_date, &summary.patient_birth_date),
            (&mut self.accession_number, &summary.accession_number),
        ] {
            if let Some(value) = value.as_ref().filter(|value| !value.is_empty()) {
                slot.insert(value.clone());
            }
        }
    }

    fn inconsistent_fields(&self) -> Vec<&'static str> {
        let mut fields = Vec::new();
        if self.patient_name.len() > 1 {
            fields.push("patient_name");
        }
        if self.patient_id.len() > 1 {
            fields.push("patient_id");
        }
        if self.patient_birth_date.len() > 1 {
            fields.push("patient_birth_date");
        }
        if self.accession_number.len() > 1 {
            fields.push("accession_number");
        }
        fields
    }

    fn inconsistent_patient_fields(&self) -> Vec<&'static str> {
        let mut fields = Vec::new();
        if self.patient_name.len() > 1 {
            fields.push("patient_name");
        }
        if self.patient_id.len() > 1 {
            fields.push("patient_id");
        }
        if self.patient_birth_date.len() > 1 {
            fields.push("patient_birth_date");
        }
        fields
    }
}

fn summary_from_image(image: &DicomImage) -> DicomSummary {
    DicomSummary {
        series_uid: Some(image.series_uid.clone()),
        study_uid: image.study_uid.clone(),
        modality: Some(image.modality.clone()),
        image_type: image.image_type.clone(),
        transfer_syntax_uid: Some(image.transfer_syntax.uid().to_string()),
        patient_name: image.patient_name.clone(),
        patient_id: image.patient_id.clone(),
        patient_birth_date: image.patient_birth_date.clone(),
        accession_number: image.accession_number.clone(),
    }
}

fn estimated_decode_bytes(image: &DicomImage) -> usize {
    let pixels = image.rows.saturating_mul(image.cols);
    let channels = if image.is_color() { 3usize } else { 1usize };
    let frames = image.number_of_frames.max(1);
    pixels
        .saturating_mul(channels)
        .saturating_mul(frames)
        .saturating_mul(4)
        .saturating_add(frames.saturating_mul(1024))
}

struct DecodeState {
    next: usize,
    active: usize,
    in_flight: usize,
    done: usize,
}

fn decode_candidates(
    media: &MediaInput,
    candidates: Vec<(usize, String, DicomImage)>,
    options: &DoctorOptions,
    lang: Language,
    privacy: &Privacy,
) -> (Vec<(usize, String, DicomImage)>, Vec<FailedRecord>) {
    if candidates.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let total = candidates.len();
    let mut jobs: Vec<(usize, String)> = Vec::with_capacity(total);
    let mut images: Vec<DicomImage> = Vec::with_capacity(total);
    let mut estimates: Vec<usize> = Vec::with_capacity(total);
    for (file_index, key, image) in candidates {
        estimates.push(estimated_decode_bytes(&image));
        jobs.push((file_index, key));
        images.push(image);
    }
    let budget =
        configured_decode_memory_budget().unwrap_or(DEFAULT_DECODE_MEMORY_BUDGET_BYTES);
    let workers = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .min(total)
        .max(1);
    let state = Mutex::new(DecodeState {
        next: 0,
        active: 0,
        in_flight: 0,
        done: 0,
    });
    let ready = Condvar::new();
    let progress_lock = Mutex::new(());
    let results: Vec<OnceLock<Result<(), FailedRecord>>> =
        (0..total).map(|_| OnceLock::new()).collect();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let selected = {
                        let mut state = state.lock().expect("decode state lock");
                        loop {
                            if state.next >= total {
                                break None;
                            }
                            let estimate = estimates[state.next].max(1);
                            let fits = state.active == 0
                                || (state.active < workers
                                    && state.in_flight.saturating_add(estimate) <= budget);
                            if fits {
                                let index = state.next;
                                state.next += 1;
                                state.active += 1;
                                state.in_flight = state.in_flight.saturating_add(estimate);
                                break Some(index);
                            }
                            state = ready.wait(state).expect("decode state wait");
                        }
                    };
                    let Some(index) = selected else {
                        break;
                    };
                    let (file_index, key) = &jobs[index];
                    let outcome =
                        match media.read_full(&media.files[*file_index], MAX_IMAGE_BYTES) {
                            Ok(bytes) => match parse_dicom_with_memory_limit(&bytes, budget) {
                                Ok(decoded) => {
                                    drop(decoded);
                                    Ok(())
                                }
                                Err(err) => {
                                    let summary = summary_from_image(&images[index]);
                                    Err(classify_failure(
                                        *file_index,
                                        key,
                                        &err,
                                        &summary,
                                        lang,
                                        privacy,
                                    ))
                                }
                            },
                            Err(err) => Err(failure_from_read_error(
                                *file_index,
                                key,
                                &err,
                                true,
                                lang,
                                privacy,
                            )),
                        };
                    let _ = results[index].set(outcome);
                    let done = {
                        let mut state = state.lock().expect("decode state lock");
                        state.active -= 1;
                        state.in_flight = state
                            .in_flight
                            .saturating_sub(estimates[index].max(1));
                        state.done += 1;
                        ready.notify_all();
                        state.done
                    };
                    if options.progress {
                        let step = (total / 20).max(1);
                        if done == 1 || done == total || done % step == 0 {
                            let _guard = progress_lock.lock().expect("progress lock");
                            eprintln!("doctor: decoded {done}/{total}");
                        }
                    }
                }
            });
        }
    });
    let mut parsed = Vec::with_capacity(total);
    let mut failed = Vec::new();
    for (((file_index, key), image), slot) in jobs
        .into_iter()
        .zip(images)
        .zip(results)
    {
        let outcome = slot
            .into_inner()
            .unwrap_or_else(|| Err(failure_from_read_error(
                file_index,
                &key,
                &super::media::ReadError::Io,
                true,
                lang,
                privacy,
            )));
        match outcome {
            Ok(()) => parsed.push((file_index, key, image)),
            Err(record) => failed.push(record),
        }
    }
    (parsed, failed)
}

#[derive(Debug)]
struct SeriesDraft {
    pub(super) raw_series_uid: String,
    pub(super) raw_modality: String,
    pub(super) raw_body_part: Option<String>,
    pub(super) raw_description: Option<String>,
    pub(super) image_types: BTreeSet<String>,
    pub(super) parsed: Vec<(String, DicomImage)>,
    pub(super) failed: Vec<FailedRecord>,
}

impl SeriesDraft {
    fn from_image(raw_series_uid: String, image: &DicomImage) -> Self {
        let mut image_types = BTreeSet::new();
        for token in &image.image_type {
            image_types.insert(token.to_ascii_uppercase());
        }
        Self {
            raw_series_uid,
            raw_modality: image.modality.clone(),
            raw_body_part: image.body_part.clone(),
            raw_description: image.series_description.clone(),
            image_types,
            parsed: Vec::new(),
            failed: Vec::new(),
        }
    }

    fn from_summary(raw_series_uid: String, summary: &DicomSummary) -> Self {
        let mut image_types = BTreeSet::new();
        for token in &summary.image_type {
            image_types.insert(token.to_ascii_uppercase());
        }
        Self {
            raw_series_uid,
            raw_modality: summary.modality.clone().unwrap_or_else(|| "OT".to_string()),
            raw_body_part: None,
            raw_description: None,
            image_types,
            parsed: Vec::new(),
            failed: Vec::new(),
        }
    }
}

#[derive(Debug)]
struct StudyDraft {
    pub(super) raw_uid: Option<String>,
    pub(super) description: Option<String>,
    pub(super) body_part: Option<String>,
    pub(super) identities: IdentitySet,
    pub(super) series: BTreeMap<String, SeriesDraft>,
    pub(super) orphan_failures: Vec<FailedRecord>,
}

fn push_non_dicom_entry(
    non_dicom: &mut Vec<NonDicomEntry>,
    suspicious_count: &mut usize,
    index: usize,
    key: &str,
    prefix: &[u8],
    lang: Language,
    privacy: &Privacy,
) {
    let category = non_dicom_category(key, prefix);
    let suspicious = is_suspicious_category(category);
    if suspicious {
        *suspicious_count += 1;
    }
    non_dicom.push(NonDicomEntry {
        category: non_dicom_category_label(category, lang),
        label: non_dicom_label(lang, index),
        message: non_dicom_message(category, lang),
        file: privacy.file(key),
        suspicious,
    });
}

impl StudyDraft {
    fn new(raw_uid: Option<String>) -> Self {
        Self {
            raw_uid,
            description: None,
            body_part: None,
            identities: IdentitySet::default(),
            series: BTreeMap::new(),
            orphan_failures: Vec::new(),
        }
    }
}

pub(crate) fn analyze_media(
    media: &MediaInput,
    options: &DoctorOptions,
    path: &Path,
) -> Result<DoctorReport, Error> {
    let lang = options.lang;
    let privacy = Privacy::new(options);
    let (dicomdir_report, dicomdir_issues, dicomdir_keys) = audit_dicomdir(media, lang, &privacy);
    let (mut all_media_issues, zip_report) = media_issues(media, lang, &privacy);
    all_media_issues.extend(dicomdir_issues);

    let mut parsed: Vec<(usize, String, DicomImage)> = Vec::new();
    let mut failed: Vec<FailedRecord> = Vec::new();
    let mut non_dicom: Vec<NonDicomEntry> = Vec::new();
    let mut suspicious_count = 0usize;
    for (index, file) in media.files.iter().enumerate() {
        if dicomdir_keys.contains(&file.key) {
            continue;
        }
        let prefix = match media.read_prefix(file, 132) {
            Ok(prefix) => prefix,
            Err(error) => {
                failed.push(failure_from_read_error(
                    index, &file.key, &error, false, lang, &privacy,
                ));
                continue;
            }
        };
        if prefix.len() < 132 {
            if is_dicom_extension(&file.key) {
                let error = Error::Parse("truncated DICOM prefix".to_string());
                failed.push(classify_failure(
                    index,
                    &file.key,
                    &error,
                    &DicomSummary::default(),
                    lang,
                    &privacy,
                ));
                continue;
            }
            push_non_dicom_entry(
                &mut non_dicom,
                &mut suspicious_count,
                index,
                &file.key,
                &prefix,
                lang,
                &privacy,
            );
            continue;
        }
        if prefix.get(128..132) != Some(b"DICM") {
            if is_dicom_extension(&file.key) {
                let error = Error::Parse("corrupt DICOM magic".to_string());
                failed.push(classify_failure(
                    index,
                    &file.key,
                    &error,
                    &DicomSummary::default(),
                    lang,
                    &privacy,
                ));
                continue;
            }
            push_non_dicom_entry(
                &mut non_dicom,
                &mut suspicious_count,
                index,
                &file.key,
                &prefix,
                lang,
                &privacy,
            );
            continue;
        }
        let bytes = match media.read_full(file, MAX_IMAGE_BYTES) {
            Ok(bytes) => bytes,
            Err(error) => {
                failed.push(failure_from_read_error(
                    index, &file.key, &error, true, lang, &privacy,
                ));
                continue;
            }
        };
        match parse_dicom_metadata(&bytes) {
            Ok(image) => parsed.push((index, file.key.clone(), image)),
            Err(err) => {
                let summary = scan_dicom_summary(&bytes).unwrap_or_default();
                failed.push(classify_failure(
                    index, &file.key, &err, &summary, lang, &privacy,
                ));
            }
        }
    }
    if suspicious_count > 0 {
        all_media_issues.push(Issue {
            code: "suspicious_unrecognized_files".to_string(),
            severity: "error".to_string(),
            message: match lang {
                Language::En => format!(
                    "{suspicious_count} file(s) are empty, blank, truncated or unrecognized and could not be identified as valid DICOM or normal media content."
                ),
                Language::Es => format!(
                    "{suspicious_count} archivo(s) están vacíos, en blanco, truncados o no reconocidos y no se pudieron identificar como DICOM válido ni como contenido normal del soporte."
                ),
            },
            count: Some(suspicious_count),
        });
    }
    let (parsed, decode_failures) =
        decode_candidates(media, parsed, options, lang, &privacy);
    failed.extend(decode_failures);

    let mut studies: BTreeMap<Option<String>, StudyDraft> = BTreeMap::new();
    for (_index, key, image) in parsed {
        let study_key = image.study_uid.clone();
        let study = studies
            .entry(study_key.clone())
            .or_insert_with(|| StudyDraft::new(study_key.clone()));
        if study.description.is_none() {
            study.description = image.study_description.clone();
        }
        if study.body_part.is_none() {
            study.body_part = image.body_part.clone();
        }
        study.identities.add_image(&image);
        let series_uid = image.series_uid.clone();
        let series = study
            .series
            .entry(series_uid.clone())
            .or_insert_with(|| SeriesDraft::from_image(series_uid, &image));
        for token in &image.image_type {
            series.image_types.insert(token.to_ascii_uppercase());
        }
        series.parsed.push((key, image));
    }
    let mut global_orphans: Vec<FailedRecord> = Vec::new();
    for failed_record in failed {
        let summary = failed_record.summary.clone();
        if let Some(series_uid) = summary.series_uid.clone() {
            let mut study_key = summary.study_uid.clone();
            if study_key
                .as_ref()
                .is_none_or(|key| !studies.contains_key(&Some(key.clone())))
                && let Some(found) = studies
                    .iter()
                    .find(|(_, study)| study.series.contains_key(&series_uid))
                    .map(|(key, _)| key.clone())
            {
                study_key = found;
            }
            let study = studies
                .entry(study_key.clone())
                .or_insert_with(|| StudyDraft::new(study_key.clone()));
            study.identities.add_summary(&summary);
            let series = study
                .series
                .entry(series_uid.clone())
                .or_insert_with(|| SeriesDraft::from_summary(series_uid.clone(), &summary));
            for token in &summary.image_type {
                series.image_types.insert(token.to_ascii_uppercase());
            }
            series.failed.push(failed_record);
        } else if let Some(study_uid) = summary.study_uid.clone() {
            let study = studies
                .entry(Some(study_uid.clone()))
                .or_insert_with(|| StudyDraft::new(Some(study_uid)));
            study.identities.add_summary(&summary);
            study.orphan_failures.push(failed_record);
        } else {
            global_orphans.push(failed_record);
        }
    }
    let mut medium_identities = IdentitySet::default();
    for study in studies.values() {
        medium_identities
            .patient_name
            .extend(study.identities.patient_name.iter().cloned());
        medium_identities
            .patient_id
            .extend(study.identities.patient_id.iter().cloned());
        medium_identities
            .patient_birth_date
            .extend(study.identities.patient_birth_date.iter().cloned());
    }
    let multiple_patient_fields = medium_identities.inconsistent_patient_fields();
    if !multiple_patient_fields.is_empty() {
        all_media_issues.push(Issue {
            code: "multiple_patients".to_string(),
            severity: "error".to_string(),
            message: lang
                .pick(
                    "Hay archivos de más de un paciente en este soporte (no se muestran los valores de identidad).",
                    "Files from more than one patient are present on this media (patient identity values are not shown).",
                )
                .to_string(),
            count: Some(multiple_patient_fields.len()),
        });
    }

    let cross_study_uids: BTreeSet<String> = {
        let mut owners: BTreeMap<String, BTreeSet<Option<String>>> = BTreeMap::new();
        for (study_key, study) in &studies {
            for series_uid in study.series.keys() {
                owners
                    .entry(series_uid.clone())
                    .or_default()
                    .insert(study_key.clone());
            }
        }
        owners
            .into_iter()
            .filter(|(_, keys)| keys.len() > 1)
            .map(|(uid, _)| uid)
            .collect()
    };

    let mut study_reports = Vec::new();
    let mut series_counter = 1usize;
    let mut global_issues = all_media_issues.clone();
    for failed in &global_orphans {
        global_issues.push(Issue {
            code: failed.issue.kind.clone(),
            severity: "error".to_string(),
            message: failed.issue.message.clone(),
            count: None,
        });
    }
    for (study_index, (_study_key, study_draft)) in studies.into_iter().enumerate() {
        let StudyDraft {
            raw_uid,
            description: study_description,
            body_part: stored_study_body_part,
            identities,
            series,
            orphan_failures,
        } = study_draft;
        let study_id = format!("study-{}", study_index + 1);
        let identity_fields = identities.inconsistent_fields();
        let mut study_issues = Vec::new();
        let mut study_file_issues = Vec::new();
        if !identity_fields.is_empty() {
            let labels: Vec<&str> = identity_fields
                .iter()
                .map(|field| identity_field_label(lang, field))
                .collect();
            study_issues.push(Issue {
                code: "identity_inconsistent".to_string(),
                severity: "error".to_string(),
                message: match lang {
                    Language::En => format!(
                        "Patient identification data is inconsistent within this study (conflicting fields: {}). Identity values are not shown.",
                        labels.join(", ")
                    ),
                    Language::Es => format!(
                        "Los datos de identificación del paciente no son coherentes dentro de este estudio (campos con valores distintos: {}). No se muestran los valores de identidad.",
                        labels.join(", ")
                    ),
                },
                count: Some(identity_fields.len()),
            });
        }
        for orphan in &orphan_failures {
            study_file_issues.push(orphan.issue.clone());
            study_issues.push(Issue {
                code: orphan.issue.kind.clone(),
                severity: "error".to_string(),
                message: orphan.issue.message.clone(),
                count: None,
            });
        }
        let mut series_reports = Vec::new();
        for (series_uid, series_draft) in series {
            let mut reports = build_series_reports(
                &mut series_counter,
                &study_id,
                series_draft,
                lang,
                &privacy,
                media,
            );
            if cross_study_uids.contains(&series_uid) {
                for report in &mut reports {
                    report.issues.push(Issue {
                        code: "series_across_studies".to_string(),
                        severity: "error".to_string(),
                        message: lang
                            .pick(
                                "El mismo identificador de serie aparece en más de un estudio; los datos de identificación no son coherentes.",
                                "The same series identifier appears in more than one study; identification data is inconsistent.",
                            )
                            .to_string(),
                        count: None,
                    });
                    report.status = status_problems(lang).to_string();
                    if report.usable {
                        report.usable_reason = format!(
                            "{} {}",
                            report.usable_reason,
                            lang.pick(
                                "La identificación de la serie es incoherente entre estudios.",
                                "Series identification is inconsistent across studies.",
                            )
                        );
                    }
                }
            }
            series_reports.extend(reports);
        }
        let image_count: usize = series_reports.iter().map(|series| series.image_count).sum();
        let series_count = series_reports.len();
        let usable_series = series_reports.iter().filter(|series| series.usable).count();
        let usable = usable_series > 0;
        let modality = study_modality_label(&series_reports);
        let body_part = study_body_part(&series_reports);
        let recommended: Vec<String> = series_reports
            .iter()
            .filter(|series| series.use_for_3d)
            .map(|series| series.series_id.clone())
            .collect();
        let study_has_problem_issues = study_issues
            .iter()
            .any(|issue| issue.severity == "error" || issue.severity == "warning");
        let series_have_problems = series_reports.iter().any(|series| {
            !series.usable
                || series
                    .issues
                    .iter()
                    .any(|issue| issue.severity == "error" || issue.severity == "warning")
        });
        let study_status = if !usable {
            status_cannot(lang)
        } else if usable_series < series_count || study_has_problem_issues || series_have_problems {
            status_problems(lang)
        } else {
            status_complete(lang)
        };
        let usable_reason = if !usable {
            lang.pick(
                "No se encontraron series utilizables en este estudio.",
                "No usable series were found in this study.",
            )
            .to_string()
        } else if study_status == status_complete(lang) {
            lang.pick(
                "No se encontraron problemas en lo que se puede comprobar de este estudio.",
                "No problems were found in what can be checked in this study.",
            )
            .to_string()
        } else {
            lang.pick(
                "El estudio se puede usar, pero tiene problemas; consulte la lista.",
                "The study can be used, but has problems; see the list.",
            )
            .to_string()
        };
        let what_it_is = match lang {
            Language::En => format!(
                "{} study with {} series and {} image(s)",
                modality.as_deref().unwrap_or("DICOM"),
                series_count,
                image_count
            ),
            Language::Es => format!(
                "Estudio {} con {} serie(s) y {} imagen(es)",
                modality.as_deref().unwrap_or("DICOM"),
                series_count,
                image_count
            ),
        };
        let study_body_part = privacy
            .body_part(stored_study_body_part.as_deref().or(body_part.as_deref()))
            .and_then(|part| body_part_label(lang, Some(&part)).map(Some).unwrap_or(None));
        study_reports.push(StudyReport {
            study_id,
            uid: raw_uid.as_deref().map(|uid| privacy.uid(uid)),
            description: privacy.free_text(study_description.as_deref()),
            what_it_is,
            status: study_status.to_string(),
            modality,
            body_part: study_body_part,
            image_count,
            series_count,
            usable,
            usable_reason,
            identity_inconsistent: !identity_fields.is_empty(),
            identity_inconsistent_fields: identity_fields
                .into_iter()
                .map(ToOwned::to_owned)
                .collect(),
            recommended_series_ids: recommended,
            issues: study_issues,
            file_issues: study_file_issues,
            series: series_reports,
        });
    }

    // Rank usable 3D series deterministically: fewer missing/irregular issues
    // first, then larger series, then stable ID.
    let mut candidates: Vec<(usize, usize, usize, bool, usize, String)> = Vec::new();
    for (study_index, study) in study_reports.iter().enumerate() {
        for series in &study.series {
            if series.use_for_3d {
                let lossy = series
                    .issues
                    .iter()
                    .any(|issue| issue.code == "lossy_compression");
                candidates.push((
                    series.missing_slices,
                    usize::from(series.irregular_spacing),
                    series.duplicate_slices,
                    lossy,
                    study_index,
                    series.series_id.clone(),
                ));
            }
        }
    }
    candidates.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.cmp(&b.1))
            .then(a.2.cmp(&b.2))
            .then(a.3.cmp(&b.3))
            .then(a.4.cmp(&b.4))
            .then(a.5.cmp(&b.5))
    });
    let recommended_series: Vec<String> = candidates.iter().map(|item| item.5.clone()).collect();
    let preferred_id = recommended_series.first().cloned();
    for study in &mut study_reports {
        for series in &mut study.series {
            series.preferred_for_3d = preferred_id.as_deref() == Some(series.series_id.as_str());
        }
        study.recommended_series_ids = recommended_series
            .iter()
            .filter(|id| study.series.iter().any(|series| &series.series_id == *id))
            .cloned()
            .collect();
    }

    let series_total: usize = study_reports.iter().map(|study| study.series.len()).sum();
    let usable_series_total: usize = study_reports
        .iter()
        .flat_map(|study| &study.series)
        .filter(|series| series.usable)
        .count();
    let unusable_series_total = series_total.saturating_sub(usable_series_total);
    let image_file_count = study_reports.iter().map(|study| study.image_count).sum();
    let open_image_count: usize = study_reports
        .iter()
        .flat_map(|study| &study.series)
        .map(|series| series.readable_image_count)
        .sum();
    let dicomdir_missing_count = dicomdir_report.as_ref().map_or(0, |dir| dir.missing_count);
    let dicomdir_unreferenced_count = dicomdir_report
        .as_ref()
        .map_or(0, |dir| dir.unreferenced_count);
    if study_reports.is_empty() {
        global_issues.push(Issue {
            code: "no_dicom_images".to_string(),
            severity: "warning".to_string(),
            message: lang
                .pick(
                    "No se encontraron imágenes DICOM utilizables en la entrada.",
                    "No usable DICOM images were found in the input.",
                )
                .to_string(),
            count: None,
        });
    }
    let any_usable = usable_series_total > 0;
    let any_problem = study_reports.iter().any(|study| {
        study.status != status_complete(lang)
            || study
                .issues
                .iter()
                .any(|issue| issue.severity == "error" || issue.severity == "warning")
            || study.series.iter().any(|series| {
                !series.usable
                    || series.status != status_complete(lang)
                    || series
                        .issues
                        .iter()
                        .any(|issue| issue.severity == "error" || issue.severity == "warning")
            })
    }) || all_media_issues
        .iter()
        .any(|issue| issue.severity == "error" || issue.severity == "warning")
        || global_issues
            .iter()
            .any(|issue| issue.severity == "error" || issue.severity == "warning")
        || dicomdir_missing_count > 0
        || dicomdir_unreferenced_count > 0;
    let three_d_affected = study_reports.iter().any(|study| {
        study
            .series
            .iter()
            .any(|series| series.use_for_3d && series.three_d_affected)
    });
    let verdict_level = if !any_usable {
        status_cannot(lang)
    } else if any_problem {
        status_problems(lang)
    } else {
        status_complete(lang)
    }
    .to_string();
    let verdict = if !any_usable {
        if image_file_count == 0 {
            lang.pick(
                "No se puede usar: no se encontraron imágenes DICOM que se puedan abrir en este estudio.",
                "Cannot be used: no DICOM images that can be opened were found in this study.",
            )
            .to_string()
        } else {
            lang.pick(
                "No se puede usar: no se encontró ninguna serie que se pueda abrir en este estudio.",
                "Cannot be used: no series that can be opened was found in this study.",
            )
            .to_string()
        }
    } else if !any_problem {
        lang.pick(
            "Completo hasta donde se puede comprobar: no se encontraron problemas en lo que se puede revisar de este estudio (la integridad total no se puede confirmar).",
            "Complete as far as can be known: no problems were found in what can be checked in this study (full completeness cannot be confirmed).",
        )
        .to_string()
    } else {
        let open_clause = open_images_clause(lang, open_image_count, image_file_count);
        let mut sentence = match lang {
            Language::Es => format!("Se puede usar, con problemas en este estudio: {open_clause}"),
            Language::En => format!("Usable with problems in this study: {open_clause}"),
        };
        if unusable_series_total > 0 {
            sentence.push_str(&match lang {
                Language::Es => format!("; {unusable_series_total} serie(s) no se puede(n) usar"),
                Language::En => format!("; {unusable_series_total} series cannot be used"),
            });
        }
        if recommended_series.is_empty() {
            sentence.push_str(match lang {
                Language::Es => "; no hay ninguna serie adecuada para 3D",
                Language::En => "; no series is suitable for 3D",
            });
        } else if three_d_affected {
            sentence.push_str(match lang {
                Language::Es => "; el trabajo en 3D se ve afectado",
                Language::En => "; 3D work is affected",
            });
        } else {
            sentence.push_str(match lang {
                Language::Es => "; las series para 3D no parecen afectadas",
                Language::En => "; 3D series do not appear to be affected",
            });
        }
        sentence.push('.');
        sentence
    };
    let source = if privacy.show_free_text {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(ToOwned::to_owned)
    } else {
        None
    };
    let input_kind = match (media.kind, lang) {
        (InputKind::Folder, Language::Es) => "carpeta",
        (InputKind::Folder, Language::En) => "folder",
        (InputKind::Zip, Language::Es) => "ZIP",
        (InputKind::Zip, Language::En) => "zip",
    };
    let media_report = MediaReport {
        kind: input_kind.to_string(),
        file_count: media.files.len(),
        dicomdir: dicomdir_report,
        zip: zip_report,
        problems: all_media_issues,
    };
    let disclaimer = disclaimers(lang, privacy.show_free_text);
    let thumbnails_warning = disclaimer.thumbnails.clone();
    let mut report = DoctorReport {
        tool: "voxel-doctor".to_string(),
        schema_version: 1,
        language: lang.code().to_string(),
        verdict: verdict.clone(),
        verdict_level: verdict_level.clone(),
        input: InputReport {
            kind: input_kind.to_string(),
            file_count: media.files.len(),
            source,
        },
        completeness: lang.pick("no se puede determinar", "unknown").to_string(),
        summary: SummaryReport {
            status: verdict_level,
            headline: verdict,
            study_count: study_reports.len(),
            series_count: series_total,
            image_file_count,
            usable_series_count: usable_series_total,
            unusable_series_count: unusable_series_total,
            recommended_series: recommended_series.clone(),
            non_dicom_count: non_dicom.len(),
            dicomdir_missing_count,
            dicomdir_unreferenced_count,
            open_image_count,
            three_d_affected,
        },
        media: media_report,
        non_dicom,
        studies: study_reports,
        issues: global_issues,
        recommended_for_3d_series: recommended_series.clone(),
        recommended_series,
        request_text: String::new(),
        thumbnails_warning,
        disclaimers: disclaimer,
    };
    let extras: Vec<Issue> = report
        .issues
        .iter()
        .filter(|issue| {
            !report.media.problems.iter().any(|media_issue| {
                media_issue.code == issue.code && media_issue.message == issue.message
            })
        })
        .cloned()
        .collect();
    report.request_text = build_request_text(
        lang,
        &report.studies,
        &report.media,
        &extras,
        &report.non_dicom,
        report.media.dicomdir.as_ref(),
    );
    Ok(report)
}
