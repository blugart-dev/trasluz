//! One report per series: what it is, whether it opens and what for.

use std::collections::BTreeSet;

use crate::dicom::{DicomImage, Irregularity};
use crate::doctor::media::MediaInput;
use crate::doctor::thumbnail::slices_to_try;
use crate::doctor::{Album, Issue, Language, SeriesReport, Severity, Status, VolumeCode};
use crate::i18n::Plural;
use crate::identity::Person;
use crate::privacy::Privacy;

use super::failures::{FailKind, FailedRecord, failure_issues, file_issue};
use super::gaps::find_gaps;
use super::grid::grid;
use super::lost::{Zeros, lost_frames};
use super::names::{body_part_label, modality_name, open_images_phrase, plain_series_name};
use super::numbers::{Numbering, SeriesNumbers, check_numbers, numbering_issue};
use super::places::places;
use super::scan::Frames;
use super::stacks::{LOCALIZER_TYPES, Stack, missing_slices, stacks};
use super::units::{calendar, unit_of};
use super::views::{OF_SLICES, clips, overall};

/// Slices further apart than this give a stepped 3D model.
const COARSE_SPACING_MM: f64 = 2.5;
/// Fewer slices than this are not a useful volume when others are available.
pub(super) const FEW_SLICES: usize = 20;
/// Slices up to this many times further apart than thick leave the usual gap
/// between them, or none.
const CONTIGUOUS: f64 = 1.5;
/// In the order in which they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Role {
    Volume,
    /// Images with position that do not form one ordered stack.
    Unordered,
    /// Images without position in the patient.
    Loose,
    Color,
    Single,
    Derived,
    Localizer,
    /// All its images open, or some of them, and none has anything in it.
    Blank,
    Unusable,
}

impl Role {
    fn code(self) -> &'static str {
        match self {
            Self::Volume => "primary_volume",
            Self::Localizer => "localizer",
            Self::Derived => "derived",
            Self::Single => "single_image",
            Self::Color => "color",
            Self::Loose => "separate_images",
            Self::Unordered => "unordered",
            Self::Blank => "blank",
            Self::Unusable => "unusable",
        }
    }

    fn label(self, lang: Language) -> &'static str {
        let texts = &lang.texts().roles;
        match self {
            Self::Volume => texts.volume,
            Self::Localizer => texts.localizer,
            Self::Derived => texts.derived,
            Self::Single => texts.single,
            Self::Color => texts.color,
            Self::Loose => texts.loose,
            Self::Unordered => texts.unordered,
            Self::Blank => texts.blank,
            Self::Unusable => texts.unusable,
        }
    }

    fn why_not_3d(self, lang: Language) -> &'static str {
        let texts = &lang.texts().not_for_3d;
        match self {
            Self::Volume => "",
            Self::Localizer => texts.localizer,
            Self::Derived => texts.derived,
            Self::Single => texts.single,
            Self::Color => texts.color,
            Self::Loose => texts.loose,
            Self::Unordered => texts.unordered,
            Self::Blank => texts.blank,
            Self::Unusable => texts.unusable,
        }
    }
}

#[derive(Debug)]
pub(super) struct ParsedImage {
    pub(super) file_index: usize,
    pub(super) image: DicomImage,
    pub(super) digest: u128,
    pub(super) frames: Frames,
    pub(super) zeros: Option<Zeros>,
    pub(super) irregularities: Vec<Irregularity>,
}

#[derive(Debug, Default)]
pub(super) struct SeriesDraft {
    pub(super) modality: String,
    pub(super) body_part: Option<String>,
    pub(super) description: Option<String>,
    pub(super) image_types: BTreeSet<String>,
    pub(super) parsed: Vec<ParsedImage>,
    pub(super) failed: Vec<FailedRecord>,
    /// Whose its images are.
    pub(super) people: BTreeSet<Person>,
}

impl SeriesDraft {
    /// Where it begins in the copy.
    pub(super) fn first_file(&self) -> usize {
        let parsed = self.parsed.iter().map(|parsed| parsed.file_index);
        let failed = self.failed.iter().map(|record| record.file_index);
        parsed.chain(failed).min().unwrap_or(usize::MAX)
    }

    pub(super) fn describe(
        &mut self,
        modality: Option<&str>,
        body_part: Option<&str>,
        description: Option<&str>,
        image_types: &[String],
    ) {
        if self.modality.is_empty() {
            self.modality = modality.unwrap_or_default().to_string();
        }
        self.body_part = self.body_part.take().or(body_part.map(str::to_string));
        self.description = self.description.take().or(description.map(str::to_string));
        self.image_types
            .extend(image_types.iter().map(|token| token.to_ascii_uppercase()));
    }

    pub(super) fn typed(&self, words: &[&str]) -> bool {
        self.image_types
            .iter()
            .any(|token| words.iter().any(|word| token.contains(word)))
    }

    /// `DERIVED` alone also marks original images that were merely compressed
    /// or filtered.
    pub(super) fn is_secondary(&self) -> bool {
        self.typed(&["DERIVED"]) && self.typed(&["SECONDARY"])
    }

    /// Whether this may be the scan the other series were computed from.
    pub(super) fn is_original_stack(&self) -> bool {
        let images: usize = self
            .parsed
            .iter()
            .map(|parsed| parsed.image.number_of_frames.max(1))
            .sum();
        images >= FEW_SLICES && !self.is_secondary() && !self.typed(LOCALIZER_TYPES)
    }
}

pub(super) struct SeriesContext<'a> {
    pub(super) lang: Language,
    pub(super) privacy: &'a Privacy,
    pub(super) media: &'a MediaInput,
}

/// A report plus the slices worth trying for its preview, best first, as file
/// and frame.
pub(super) struct BuiltSeries {
    pub(super) role: Role,
    pub(super) report: SeriesReport,
    pub(super) preview: Vec<(usize, usize)>,
    pub(super) album: Album,
}

/// Pairs of image numbers whose slices follow each other in a stack: the
/// distances between slices already say whether one is missing there.
fn neighbours(draft: &SeriesDraft, stacks: &[Stack]) -> BTreeSet<(i32, i32)> {
    stacks
        .iter()
        // With fewer slices, a missing one does not show in the distances.
        .filter(|stack| stack.has_positions() && stack.slices.len() > 3)
        .flat_map(|stack| stack.slices.windows(2))
        .filter_map(|pair| {
            let a = draft.parsed[pair[0].0].image.instance_number?;
            let b = draft.parsed[pair[1].0].image.instance_number?;
            Some((a.min(b), a.max(b)))
        })
        .collect()
}

/// Whether the slices are so close that there is no room for one between them.
fn are_contiguous(draft: &SeriesDraft, stacks: &[Stack]) -> bool {
    stacks.iter().all(|stack| {
        let thickness = stack
            .slices
            .first()
            .and_then(|slice| draft.parsed[slice.0].image.slice_thickness_mm)
            .filter(|thickness| *thickness > 0.0);
        let spacing = stack.volume.as_ref().map(|volume| volume.spacing_mm[0]);
        match (thickness, spacing) {
            (Some(thickness), Some(spacing)) => {
                stack.has_positions() && spacing < CONTIGUOUS * thickness
            }
            _ => false,
        }
    })
}

fn missing_numbers(
    lang: Language,
    raw_uid: &str,
    draft: &SeriesDraft,
    stacks: &[Stack],
    numbers: &SeriesNumbers,
) -> Option<Issue> {
    let found = check_numbers(
        numbers.of(raw_uid)?,
        || numbers.sharing_count_with(raw_uid),
        &neighbours(draft, stacks),
    )?;
    let without_number = draft
        .failed
        .iter()
        .filter(|record| record.summary.instance_number.is_none())
        .count();
    let explained = match found {
        Numbering::Missing(count, _) => count <= without_number,
        Numbering::Every(_) => stacks
            .iter()
            .flat_map(|stack| &stack.issues)
            .any(|issue| issue.code == "missing_slices"),
    };
    if explained {
        return None;
    }
    let minor = stacks
        .iter()
        .all(|stack| matches!(stack.role, Role::Localizer | Role::Derived));
    let contiguous = are_contiguous(draft, stacks);
    Some(numbering_issue(lang, &found, minor, contiguous))
}

/// One finding about `n` images, if there are any.
pub(super) fn counted(
    lang: Language,
    code: &'static str,
    severity: Severity,
    n: usize,
    text: &Plural,
) -> Option<Issue> {
    (n > 0).then(|| Issue::counted(code, severity, n, lang.count(text, n)))
}

/// Positions in `stack.slices` of the images that lost a part of their data.
fn slices_with_lost_data(draft: &SeriesDraft, stack: &Stack) -> Vec<usize> {
    let place = |(at, frame): (usize, usize)| -> Option<(&Zeros, usize)> {
        let parsed = &draft.parsed[at];
        let zeros = parsed.zeros.as_ref()?;
        (zeros.stored_frames() == parsed.image.number_of_frames.max(1)).then_some((zeros, frame))
    };
    let sequence: Vec<_> = stack.slices.iter().map(|&slice| place(slice)).collect();
    let mut lost: Vec<usize> = lost_frames(&sequence, stack.has_positions())
        .into_iter()
        .enumerate()
        .filter_map(|(position, lost)| lost.then_some(position))
        .collect();
    // A mosaic holds many slices in one frame, and what follows it is the
    // same part of the body a moment later.
    let mut mosaics: Vec<usize> = (0..draft.parsed.len())
        .filter(|&at| {
            let parsed = &draft.parsed[at];
            parsed
                .zeros
                .as_ref()
                .is_some_and(|zeros| zeros.stored_frames() != parsed.image.number_of_frames.max(1))
        })
        .collect();
    if mosaics.is_empty() {
        return lost;
    }
    mosaics.sort_by_key(|&at| draft.parsed[at].image.instance_number);
    let sequence: Vec<_> = mosaics
        .iter()
        .map(|&at| Some((draft.parsed[at].zeros.as_ref()?, 0)))
        .collect();
    for (at, _) in mosaics
        .iter()
        .zip(lost_frames(&sequence, true))
        .filter(|(_, lost)| *lost)
    {
        lost.extend(stack.slices.iter().position(|slice| slice.0 == *at));
    }
    lost
}

/// Files that open here although they do not follow the standard.
fn nonstandard_issue(lang: Language, draft: &SeriesDraft, files: &[usize]) -> Option<Issue> {
    let odd = |at: &&usize| !draft.parsed[**at].irregularities.is_empty();
    let count = files.iter().filter(odd).count();
    let kinds: BTreeSet<Irregularity> = files
        .iter()
        .flat_map(|&at| draft.parsed[at].irregularities.iter().copied())
        .collect();
    let texts = &lang.texts().findings;
    let kinds: Vec<String> = kinds
        .into_iter()
        .map(|kind| {
            match kind {
                Irregularity::NoFileHeader => texts.no_file_header,
                Irregularity::ImplicitUnsaid => texts.implicit_unsaid,
                Irregularity::NoModality => texts.no_modality,
                Irregularity::NoSeries => texts.no_series,
                Irregularity::WrongHighBit => texts.wrong_high_bit,
                Irregularity::ZeroSpacing => texts.zero_spacing,
                Irregularity::ExtraPixelBytes => texts.extra_bytes,
            }
            .to_string()
        })
        .collect();
    (count > 0).then(|| {
        Issue::counted(
            "nonstandard_files",
            Severity::Notice,
            count,
            lang.count_with(&texts.nonstandard, count, &lang.join(&kinds)),
        )
    })
}

fn blank_issue(lang: Language, role: Role, has_positions: bool, slices: &[bool]) -> Option<Issue> {
    let blank = slices.iter().filter(|blank| **blank).count();
    if blank == 0 {
        return None;
    }
    let total = slices.len();
    // Slices past the end of the body are often left empty.
    let inside = {
        let first = slices.iter().position(|blank| !blank).unwrap_or(0);
        let last = slices.iter().rposition(|blank| !blank).unwrap_or(0);
        slices[first..=last].contains(&true)
    };
    let texts = &lang.texts().findings;
    let (severity, text) = if blank >= total {
        (Severity::Defect, &texts.blank_all)
    } else if !inside && has_positions {
        (Severity::Info, &texts.blank_ends)
    } else if role == Role::Volume {
        (Severity::Defect, &texts.blank_between)
    } else {
        (Severity::Notice, &texts.blank_some)
    };
    counted(lang, "blank_images", severity, blank, text)
}

/// What the series is good for in 3D, for a dentist or a technician.
fn three_d_impact(
    lang: Language,
    issues: &[Issue],
    failed: usize,
    spacing_mm: f64,
) -> (bool, String) {
    let texts = &lang.texts().impact;
    let has = |code: &str| issues.iter().find(|issue| issue.code == code);
    let some = |n: Option<usize>, text: &Plural| n.filter(|n| *n > 0).map(|n| lang.count(text, n));
    let blank = has("blank_images").filter(|issue| issue.severity == Severity::Defect);
    let count_of = |issue: Option<&Issue>| issue.and_then(|issue| issue.count);
    let reasons: Vec<String> = [
        some(count_of(has("missing_slices")), &texts.missing_slices),
        has("irregular_spacing").map(|_| texts.irregular_spacing.to_string()),
        some(count_of(has("lost_data")), &texts.lost_data),
        some(count_of(blank), &texts.blank),
        some(Some(failed), &texts.not_open),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !reasons.is_empty() {
        return (true, (texts.affected)(&lang.join(&reasons)));
    }
    let text = if spacing_mm > COARSE_SPACING_MM {
        (texts.coarse)(&lang.millimetres(spacing_mm))
    } else {
        texts.good.to_string()
    };
    (false, text)
}

fn volume_code(draft: &SeriesDraft, role: Role, is_affected: bool, files: &[usize]) -> VolumeCode {
    let is_repaired = |&at: &usize| !draft.parsed[at].irregularities.is_empty();
    // Most of what nuclear medicine makes is seen from outside, without slices.
    let has_slices = OF_SLICES.contains(&draft.modality.as_str())
        && (draft.modality != "NM" || draft.typed(&["RECON"]));
    match role {
        Role::Volume if is_affected => VolumeCode::Incomplete,
        Role::Volume if files.iter().any(is_repaired) => VolumeCode::Nonstandard,
        Role::Volume => VolumeCode::Complete,
        Role::Unordered | Role::Loose | Role::Unusable if has_slices => VolumeCode::Failed,
        _ => VolumeCode::NotExpected,
    }
}

pub(super) fn build_series(
    context: &SeriesContext<'_>,
    raw_uid: &str,
    draft: &SeriesDraft,
    only_secondary: bool,
    numbers: Option<&SeriesNumbers>,
) -> Vec<BuiltSeries> {
    let lang = context.lang;
    let mut stacks = stacks(draft, lang, only_secondary);
    if stacks.is_empty() {
        stacks.push(Stack {
            role: Role::Unusable,
            slices: Vec::new(),
            volume: None,
            issues: Vec::new(),
        });
    }
    // Said once, with the first part of a split series.
    let missing =
        numbers.and_then(|numbers| missing_numbers(lang, raw_uid, draft, &stacks, numbers));
    stacks[0].issues.extend(missing);
    let alone = stacks.len() == 1;
    stacks
        .into_iter()
        .enumerate()
        .map(|(position, stack)| {
            // Files that do not open cannot be assigned to a part of a split
            // series; they are counted once, with the first one.
            let failed: &[FailedRecord] = if position == 0 { &draft.failed } else { &[] };
            build_report(context, raw_uid, draft, stack, failed, alone)
        })
        .collect()
}

/// Files that are there and do not open are not said to be missing too.
fn without_explained(stack: &mut Stack, explained: usize, lang: Language) {
    let issues = &mut stack.issues;
    let said = issues
        .iter()
        .position(|issue| issue.code == "missing_slices");
    if explained == 0 {
        return;
    }
    if let (Some(at), Some(volume)) = (said, &stack.volume) {
        let missing = issues[at].count.unwrap_or(0).saturating_sub(explained);
        issues.splice(at..=at, missing_slices(volume, missing, lang));
    }
}

fn build_report(
    context: &SeriesContext<'_>,
    raw_uid: &str,
    draft: &SeriesDraft,
    mut stack: Stack,
    failed: &[FailedRecord],
    alone: bool,
) -> BuiltSeries {
    let lang = context.lang;
    let privacy = context.privacy;

    let mut files: Vec<usize> = stack.slices.iter().map(|&(at, _)| at).collect();
    files.sort_unstable();
    files.dedup();
    let corrupt: BTreeSet<usize> = (0..stack.slices.len())
        .filter(|&slice| {
            let (at, frame) = stack.slices[slice];
            draft.parsed[at]
                .frames
                .corrupt
                .binary_search(&frame)
                .is_ok()
        })
        .collect();
    let of_this = if alone { failed } else { &[] };
    let (gaps, explained) = find_gaps(draft, &stack, &corrupt, of_this);
    without_explained(&mut stack, explained, lang);
    let readable = stack.slices.len() - corrupt.len();
    let not_open = failed.len() + corrupt.len();
    let total = readable + not_open;
    let mut lost = slices_with_lost_data(draft, &stack);
    lost.retain(|slice| !corrupt.contains(slice));
    let open: Vec<usize> = (0..stack.slices.len())
        .filter(|slice| !corrupt.contains(slice))
        .collect();
    let clips = clips(draft, &stack, &open);
    let blank_slices: Vec<bool> = open
        .iter()
        .map(|slice| {
            let (at, frame) = stack.slices[*slice];
            draft.parsed[at].frames.blank.binary_search(&frame).is_ok() && !lost.contains(slice)
        })
        .collect();
    let blank = blank_slices.iter().filter(|blank| **blank).count();
    let mut issues = failure_issues(failed, lang, privacy);
    let texts = lang.texts();
    issues.extend(counted(
        lang,
        "corrupt_frames",
        Severity::Defect,
        corrupt.len(),
        &texts.findings.corrupt_frames,
    ));
    issues.extend(counted(
        lang,
        "lost_data",
        Severity::Defect,
        lost.len(),
        &texts.findings.lost_data,
    ));
    let has_positions = stack.has_positions();
    issues.extend(blank_issue(lang, stack.role, has_positions, &blank_slices));
    issues.extend(nonstandard_issue(lang, draft, &files));
    issues.append(&mut stack.issues);
    let role = match readable {
        0 => Role::Unusable,
        readable if blank >= readable => Role::Blank,
        _ => stack.role,
    };
    let spacing_mm = stack
        .volume
        .as_ref()
        .filter(|volume| volume.has_geometry)
        .map(|volume| volume.spacing_mm);
    let use_for_3d = role == Role::Volume;
    let without_position = files.iter().any(|&at| !draft.parsed[at].image.has_geometry);
    let (three_d_affected, impact) = if use_for_3d {
        three_d_impact(lang, &issues, not_open, spacing_mm.map_or(0.0, |mm| mm[0]))
    } else if matches!(role, Role::Color | Role::Loose) && !clips.is_empty() {
        (false, lang.count(&texts.not_for_3d.clips, clips.len()))
    } else {
        (false, role.why_not_3d(lang).to_string())
    };
    let usable = !matches!(role, Role::Blank | Role::Unusable);
    let status = Status::new(&issues, usable);
    let modality = modality_name(lang, &draft.modality);
    let body_part = privacy.body_part(draft.body_part.as_deref());
    let plain_name = plain_series_name(lang, &draft.modality, body_part.as_deref());
    let opens = open_images_phrase(lang, readable, total);
    let issue_count = |code: &str| {
        issues
            .iter()
            .find(|issue| issue.code == code)
            .and_then(|issue| issue.count)
            .unwrap_or(0)
    };
    let mut damaged: Vec<usize> = lost.iter().map(|&slice| stack.slices[slice].0).collect();
    damaged.dedup();
    let files_with_lost_data = damaged.into_iter().map(|at| {
        let index = draft.parsed[at].file_index;
        let key = &context.media.files[index].key;
        file_issue(lang, privacy, index, key, texts.files.lost_a_part)
    });
    let mut corrupt: Vec<usize> = corrupt.iter().map(|&slice| stack.slices[slice].0).collect();
    corrupt.sort_unstable();
    corrupt.dedup();
    let files_with_corrupt_frames = corrupt.iter().map(|&at| {
        let index = draft.parsed[at].file_index;
        let key = &context.media.files[index].key;
        file_issue(lang, privacy, index, key, texts.files.some_images_corrupt)
    });
    let first = files.first().map(|&at| &draft.parsed[at].image);
    let failed_as = |kinds: &[FailKind]| {
        failed
            .iter()
            .filter(|record| kinds.contains(&record.kind))
            .count()
    };
    let mut compressions: Vec<String> = failed
        .iter()
        .filter(|record| record.kind == FailKind::UnsupportedCompression)
        .filter_map(|record| record.compression(lang, privacy))
        .collect();
    compressions.sort_unstable();
    compressions.dedup();
    let report = SeriesReport {
        // Numbered once all series are known and sorted.
        series_id: String::new(),
        study_id: String::new(),
        patient: None,
        uid: privacy.uid(
            stack
                .volume
                .as_ref()
                .map_or(raw_uid, |volume| volume.series_uid.as_str()),
        ),
        modality: modality.clone(),
        body_part: body_part_label(lang, body_part.as_deref()),
        description: privacy.free_text(draft.description.as_deref()),
        what_it_is: format!("{plain_name}, {}", lang.count(&texts.words.images, total)),
        plain_name,
        modality_label: modality,
        status: status.label(lang).to_string(),
        status_code: status,
        image_count: total,
        readable_image_count: readable,
        file_count: files.len() + failed.len(),
        usable,
        usable_reason: format!("{opens} {impact}"),
        role: role.label(lang).to_string(),
        role_code: role.code(),
        volume_code: volume_code(draft, role, three_d_affected, &files),
        use_for_3d,
        preferred_for_3d: false,
        three_d_affected,
        not_for_3d_reason: (!use_for_3d).then(|| impact.clone()),
        three_d_impact: impact,
        rows: first.map(|image| image.rows),
        cols: first.map(|image| image.cols),
        spacing_mm,
        geometry_available: spacing_mm.is_some(),
        missing_slices: issue_count("missing_slices"),
        duplicate_slices: issue_count("duplicate_slices"),
        irregular_spacing: issues.iter().any(|issue| issue.code == "irregular_spacing"),
        truncated_or_corrupt_files: failed_as(&[FailKind::Truncated, FailKind::Corrupt])
            + corrupt.len(),
        unsupported_compression: compressions,
        images_without_geometry: if without_position { readable } else { 0 },
        issues,
        file_issues: failed
            .iter()
            .map(|record| {
                let key = &context.media.files[record.file_index].key;
                record.file_issue(lang, privacy, key)
            })
            .chain(files_with_corrupt_frames)
            .chain(files_with_lost_data)
            .collect(),
        thumbnail_data_uri: None,
    };
    let slices: Vec<(usize, usize)> = open
        .iter()
        .map(|&slice| {
            let (at, frame) = stack.slices[slice];
            (draft.parsed[at].file_index, frame)
        })
        .collect();
    let (places, references) = places(open.iter().map(|&slice| {
        let (at, frame) = stack.slices[slice];
        (&draft.parsed[at].image, frame)
    }));
    let scanner = OF_SLICES.contains(&draft.modality.as_str());
    let images: Vec<&DicomImage> = files.iter().map(|&at| &draft.parsed[at].image).collect();
    let (unit, no_uptake) = unit_of(&draft.modality, &images);
    BuiltSeries {
        role,
        report,
        preview: slices_to_try(readable)
            .into_iter()
            .map(|slice| slices[slice])
            .collect(),
        album: Album {
            slices,
            digests: files
                .iter()
                .map(|&at| (draft.parsed[at].file_index, draft.parsed[at].digest))
                .collect(),
            alike: has_positions || files.len() == 1,
            measurable: has_positions
                && scanner
                && matches!(stack.role, Role::Volume | Role::Single),
            unit,
            is_pet: draft.modality == "PT",
            no_uptake,
            description: draft.description.clone(),
            date: images
                .iter()
                .find_map(|image| calendar(image.details.study_date.as_deref()?)),
            clips,
            gaps,
            overall: overall(draft, &stack, &open).filter(|_| usable),
            places,
            references,
            grid: grid(draft, &stack, &open).filter(|_| usable).map(Box::new),
        },
    }
}

/// Order in which series are useful in 3D, best first.
pub(super) fn three_d_rank(series: &SeriesReport) -> (bool, bool, bool, usize) {
    let lossy = series
        .issues
        .iter()
        .any(|issue| issue.code == "lossy_compression");
    (
        series.readable_image_count < FEW_SLICES,
        series.three_d_affected,
        lossy,
        usize::MAX - series.readable_image_count,
    )
}

pub(super) fn study_summary(
    lang: Language,
    series: &[SeriesReport],
    images_total: usize,
) -> String {
    let words = &lang.texts().words;
    let mut names: Vec<String> = Vec::new();
    for entry in series {
        if !names.contains(&entry.plain_name) {
            names.push(entry.plain_name.clone());
        }
    }
    let more = names.len().saturating_sub(3);
    names.truncate(3);
    if more > 0 {
        names.push(words.other_series.to_string());
    }
    let contents = format!(
        "{}, {}",
        lang.count(&words.series, series.len()),
        lang.count(&words.images, images_total)
    );
    lang.labelled(&lang.join(&names), &contents)
}
