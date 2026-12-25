//! One report per series: what it is, whether it opens and what for.

use std::collections::BTreeSet;

use crate::dicom::{DicomImage, Irregularity};
use crate::doctor::media::MediaInput;
use crate::doctor::text::{count, images, join, sentence};
use crate::doctor::thumbnail::slices_to_try;
use crate::doctor::{Issue, Language, Privacy, SeriesReport, Severity, Status};
use crate::error::Error;
use crate::volume::{Volume, assemble_volumes_from_images};

use super::failures::{FailKind, FailedRecord, failure_issues, file_issue};
use super::lost::{Zeros, lost_frames};
use super::names::{body_part_label, modality_name, open_images_phrase, plain_series_name};
use super::numbers::{Numbering, SeriesNumbers, check_numbers, numbering_issue};
use super::scan::{Frames, PreviewSource, frame_memory};

/// Slice positions are written with few decimals and some scanners jitter by
/// a few hundredths of a millimetre. Gaps this close to the nominal one, as a
/// part of it, are even for any practical use.
const EVEN_SPACING_TOLERANCE: f64 = 0.05;
/// Slices further apart than this give a stepped 3D model.
const COARSE_SPACING_MM: f64 = 2.5;
/// Fewer slices than this are not a useful volume when others are available.
const FEW_SLICES: usize = 20;
/// Slices up to this many times further apart than thick leave the usual gap
/// between them, or none.
const CONTIGUOUS: f64 = 1.5;
const LOCALIZER_TYPES: &[&str] = &["LOCALIZER", "SCOUT", "TOPOGRAM", "SURVIEW", "SCANOGRAM"];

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
            Self::Unusable => "unusable",
        }
    }

    fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Volume => lang.pick("Volumen 3D", "3D volume"),
            Self::Localizer => lang.pick("Localizador", "Localizer"),
            Self::Derived => lang.pick("Serie derivada", "Derived series"),
            Self::Single => lang.pick("Imagen única", "Single image"),
            Self::Color => lang.pick("Serie en color", "Colour series"),
            Self::Loose => lang.pick("Imágenes sueltas", "Separate images"),
            Self::Unordered => lang.pick("Imágenes sin orden 3D", "Images without 3D order"),
            Self::Unusable => lang.pick("No se abre", "Does not open"),
        }
    }

    fn why_not_3d(self, lang: Language) -> &'static str {
        match self {
            Self::Volume => "",
            Self::Localizer => lang.pick(
                "Es la imagen de referencia con la que el técnico planifica la prueba; no sirve para 3D.",
                "It is the reference image the technician plans the scan with; it is not for 3D.",
            ),
            Self::Derived => lang.pick(
                "Está calculada a partir de otra serie; para 3D es mejor la original, si está.",
                "It was computed from another series; for 3D the original is better, if present.",
            ),
            Self::Single => lang.pick(
                "Es una sola imagen; no sirve para 3D.",
                "It is a single image; it is not for 3D.",
            ),
            Self::Color => lang.pick(
                "Son imágenes en color; se ven una a una, no en 3D.",
                "These are colour images; they are viewed one by one, not in 3D.",
            ),
            Self::Loose => lang.pick(
                "Se ven una a una. No llevan su posición en el cuerpo, así que no sirven para 3D.",
                "They are viewed one by one. They carry no position in the body (geometry), so they are not for 3D.",
            ),
            Self::Unordered => lang.pick(
                "Los archivos se leen, pero no forman una serie ordenada; no sirve para 3D tal como está.",
                "The files can be read, but they do not form one ordered series; it is not for 3D as it is.",
            ),
            Self::Unusable => lang.pick("No se puede usar en 3D.", "It cannot be used in 3D."),
        }
    }
}

#[derive(Debug)]
pub(super) struct ParsedImage {
    pub(super) file_index: usize,
    pub(super) image: DicomImage,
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
}

impl SeriesDraft {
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

    fn typed(&self, words: &[&str]) -> bool {
        self.image_types
            .iter()
            .any(|token| words.iter().any(|word| token.contains(word)))
    }

    /// `DERIVED` alone also marks original images that were merely compressed
    /// or filtered.
    fn is_secondary(&self) -> bool {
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

/// A report plus the images its preview may be taken from.
pub(super) struct BuiltSeries {
    pub(super) role: Role,
    pub(super) report: SeriesReport,
    pub(super) preview: PreviewSource,
}

fn classify_role(draft: &SeriesDraft, color: bool, slices: usize, only_secondary: bool) -> Role {
    let description = draft
        .description
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    let described = |words: &[&str]| words.iter().any(|word| description.contains(word));
    if draft.typed(LOCALIZER_TYPES)
        || described(&["localizer", "scout", "topogram", "surview", "scanogram"])
    {
        return Role::Localizer;
    }
    // Some machines, dental ones among them, call their main scan secondary:
    // with nothing better in the study, it is the one to use.
    let main_scan = only_secondary && slices >= FEW_SLICES;
    if (draft.is_secondary() && !main_scan)
        || draft.typed(&["PROJECTION IMAGE", "REFORMATTED", "SUBTRACT"])
        || described(&["reformat", "subtraction", "fusion"])
        || description
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|word| matches!(word, "mip" | "minip" | "mpr"))
    {
        return Role::Derived;
    }
    match (color, slices) {
        (true, _) => Role::Color,
        (false, 0..=1) => Role::Single,
        _ => Role::Volume,
    }
}

/// Slices missing between the observed ones, and whether the rest is uneven.
fn spacing_anomalies(volume: &Volume) -> (usize, bool) {
    let nominal = volume.spacing_mm[0];
    if !volume.has_geometry || !nominal.is_finite() || nominal <= 0.0 {
        return (0, false);
    }
    let mut missing = 0usize;
    let mut uneven = false;
    for pair in volume.z_positions_mm.windows(2) {
        let ratio = (pair[1] - pair[0]) / nominal;
        let nearest = ratio.round();
        if nearest >= 1.0 && (ratio - nearest).abs() <= EVEN_SPACING_TOLERANCE {
            missing += nearest as usize - 1;
        } else {
            uneven = true;
        }
    }
    (missing, uneven)
}

fn millimetres(lang: Language, value: f64) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    match lang {
        Language::Es => text.replace('.', ","),
        Language::En => text.to_string(),
    }
}

fn unordered_reason(error: &Error, lang: Language) -> &'static str {
    let lower = error.to_string().to_ascii_lowercase();
    if lower.contains("duplicate slice") {
        lang.pick(
            "Hay varias imágenes distintas en la misma posición.",
            "Several different images are at the same position.",
        )
    } else if lower.contains("dimensions") {
        lang.pick(
            "Las imágenes tienen tamaños distintos.",
            "The images have different sizes.",
        )
    } else if lower.contains("orientation") {
        lang.pick(
            "Las imágenes están tomadas en direcciones distintas.",
            "The images were taken in different directions.",
        )
    } else if lower.contains("modality") {
        lang.pick(
            "Las imágenes son de tipos de prueba distintos.",
            "The images are of different kinds of scan.",
        )
    } else if lower.contains("pixelspacing") || lower.contains("spacing") {
        lang.pick(
            "Las imágenes tienen escalas distintas.",
            "The images have different scales.",
        )
    } else if lower.contains("memory budget") {
        lang.pick(
            "La serie es demasiado grande para montarla en 3D aquí.",
            "The series is too large to assemble in 3D here.",
        )
    } else {
        lang.pick(
            "Las posiciones de las imágenes no encajan entre sí.",
            "The positions of the images do not fit together.",
        )
    }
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
        &numbers.of(raw_uid),
        &numbers.sharing_count_with(raw_uid),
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

fn issue(code: &'static str, severity: Severity, lang: Language, es: &str, en: &str) -> Issue {
    Issue::new(code, severity, lang.pick(es, en).to_string())
}

/// Notes the assembler leaves as warnings, in plain words.
fn assembly_notes(volume: &Volume, lang: Language) -> Vec<Issue> {
    let warned = |needle: &str| {
        volume
            .warnings
            .iter()
            .any(|warning| warning.to_ascii_lowercase().contains(needle))
    };
    let mut notes = Vec::new();
    if warned("lossy") {
        notes.push(issue(
            "lossy_compression",
            Severity::Notice,
            lang,
            "Las imágenes se guardaron con compresión que pierde detalle; para medir o para 3D es mejor la versión original.",
            "The images were saved with lossy compression; for measuring or 3D the original version is better.",
        ));
    }
    if warned("gantry tilt") {
        notes.push(issue(
            "gantry_tilt",
            Severity::Info,
            lang,
            "El escáner estaba inclinado; algunos programas 3D deforman estas series si no lo corrigen.",
            "The scanner was tilted; some 3D programs distort these series unless they correct it.",
        ));
    }
    let repeated = volume
        .warnings
        .iter()
        .filter(|warning| warning.contains("dropped duplicate slice"))
        .count();
    if repeated > 0 {
        notes.push(Issue::counted(
            "duplicate_slices",
            Severity::Info,
            repeated,
            sentence(
                lang,
                repeated,
                (
                    "1 imagen está repetida, idéntica; no molesta.",
                    "{} imágenes están repetidas, idénticas; no molestan.",
                ),
                (
                    "1 image is an identical duplicate; it does no harm.",
                    "{} images are identical duplicates; they do no harm.",
                ),
            ),
        ));
    }
    notes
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

fn lost_data_issue(lang: Language, lost: usize) -> Option<Issue> {
    (lost > 0).then(|| {
        Issue::counted(
            "lost_data",
            Severity::Defect,
            lost,
            sentence(
                lang,
                lost,
                (
                    "1 imagen se abre, pero parece que ha perdido una parte: hay un hueco en sus datos.",
                    "{} imágenes se abren, pero parece que han perdido una parte: hay huecos en sus datos.",
                ),
                (
                    "1 image opens, but seems to have lost a part: there is a gap in its data.",
                    "{} images open, but seem to have lost a part: there are gaps in their data.",
                ),
            ),
        )
    })
}

fn corrupt_frames_issue(lang: Language, corrupt: usize) -> Option<Issue> {
    (corrupt > 0).then(|| {
        Issue::counted(
            "corrupt_frames",
            Severity::Defect,
            corrupt,
            sentence(
                lang,
                corrupt,
                (
                    "1 imagen está dañada y no se puede abrir; las demás de su archivo sí se abren.",
                    "{} imágenes están dañadas y no se pueden abrir; las demás de sus archivos sí se abren.",
                ),
                (
                    "1 image is corrupt and cannot be opened; the others in its file do open.",
                    "{} images are corrupt and cannot be opened; the others in their files do open.",
                ),
            ),
        )
    })
}

/// Files that open here although they do not follow the standard.
fn nonstandard_issue(lang: Language, draft: &SeriesDraft, files: &[usize]) -> Option<Issue> {
    let odd = |at: &&usize| !draft.parsed[**at].irregularities.is_empty();
    let count = files.iter().filter(odd).count();
    let kinds: BTreeSet<Irregularity> = files
        .iter()
        .flat_map(|&at| draft.parsed[at].irregularities.iter().copied())
        .collect();
    let kinds: Vec<String> = kinds
        .into_iter()
        .map(|kind| {
            match kind {
                Irregularity::NoFileHeader => {
                    lang.pick("sin la cabecera del archivo", "no file header")
                }
                Irregularity::NoModality => lang.pick("sin el tipo de prueba", "no kind of scan"),
                Irregularity::NoSeries => lang.pick("sin decir su serie", "no series"),
                Irregularity::WrongHighBit => {
                    lang.pick("con los bits mal descritos", "wrongly described bits")
                }
                Irregularity::ZeroSpacing => lang.pick("con escala cero", "a scale of zero"),
                Irregularity::ExtraPixelBytes => lang.pick("con datos de sobra", "surplus data"),
            }
            .to_string()
        })
        .collect();
    (count > 0).then(|| {
        Issue::counted(
            "nonstandard_files",
            Severity::Notice,
            count,
            sentence(
                lang,
                count,
                (
                    "1 imagen no sigue la norma DICOM ({what}); aquí se abre, pero otros programas pueden rechazarla.",
                    "{} imágenes no siguen la norma DICOM ({what}); aquí se abren, pero otros programas pueden rechazarlas.",
                ),
                (
                    "1 image does not follow the DICOM standard ({what}); it opens here, but other programs may reject it.",
                    "{} images do not follow the DICOM standard ({what}); they open here, but other programs may reject them.",
                ),
            )
            .replace("{what}", &join(lang, &kinds)),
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
    let (severity, es, en) = if blank >= total {
        (
            Severity::Defect,
            (
                "La imagen está vacía: toda de un solo tono.",
                "Todas las imágenes ({}) están vacías: de un solo tono.",
            ),
            (
                "The image is blank: a single flat tone.",
                "All images ({}) are blank: a single flat tone.",
            ),
        )
    } else if !inside && has_positions {
        (
            Severity::Info,
            (
                "1 imagen del extremo está vacía; suele ser normal.",
                "{} imágenes de los extremos están vacías; suele ser normal.",
            ),
            (
                "1 image at the end is blank; this is usually normal.",
                "{} images at the ends are blank; this is usually normal.",
            ),
        )
    } else if role == Role::Volume {
        (
            Severity::Defect,
            (
                "1 imagen está vacía (toda de un solo tono) entre otras que no lo están.",
                "{} imágenes están vacías (de un solo tono) entre otras que no lo están.",
            ),
            (
                "1 image is blank (a single flat tone) between others that are not.",
                "{} images are blank (a single flat tone) between others that are not.",
            ),
        )
    } else {
        (
            Severity::Notice,
            (
                "1 imagen está vacía: toda de un solo tono.",
                "{} imágenes están vacías: de un solo tono.",
            ),
            (
                "1 image is blank: a single flat tone.",
                "{} images are blank: a single flat tone.",
            ),
        )
    };
    Some(Issue::counted(
        "blank_images",
        severity,
        blank,
        sentence(lang, blank, es, en),
    ))
}

/// A set of readable images that the report shows as one card.
struct Stack {
    role: Role,
    /// Position in `SeriesDraft::parsed` and frame of every slice, in order.
    slices: Vec<(usize, usize)>,
    volume: Option<Volume>,
    issues: Vec<Issue>,
}

impl Stack {
    fn has_positions(&self) -> bool {
        self.volume
            .as_ref()
            .is_some_and(|volume| volume.has_geometry)
    }
}

fn stacks(draft: &SeriesDraft, lang: Language, only_secondary: bool) -> Vec<Stack> {
    let (ordered, loose): (Vec<usize>, Vec<usize>) =
        (0..draft.parsed.len()).partition(|&at| draft.parsed[at].image.has_geometry);
    let is_color = |at: &usize| draft.parsed[*at].image.is_color();
    // Colour pictures among slices do not keep these from being a volume.
    let (color, grey): (Vec<usize>, Vec<usize>) = ordered.into_iter().partition(is_color);
    let all_frames = |positions: &[usize]| -> Vec<(usize, usize)> {
        let mut positions = positions.to_vec();
        positions.sort_by_key(|&at| draft.parsed[at].image.instance_number);
        positions
            .into_iter()
            .flat_map(|at| {
                let frames = draft.parsed[at].image.number_of_frames.max(1);
                (0..frames).map(move |frame| (at, frame))
            })
            .collect()
    };
    let mut out = Vec::new();
    for ordered in [grey, color] {
        if ordered.is_empty() {
            continue;
        }
        let images: Vec<DicomImage> = ordered
            .iter()
            .map(|&at| draft.parsed[at].image.clone())
            .collect();
        match assemble_volumes_from_images(&images) {
            Ok(volumes) if !volumes.is_empty() => {
                for (volume, sources) in volumes {
                    let role = classify_role(draft, volume.color, volume.slices, only_secondary);
                    let mut issues = assembly_notes(&volume, lang);
                    if role == Role::Volume {
                        issues.extend(spacing_issues(&volume, lang));
                    }
                    out.push(Stack {
                        role,
                        slices: sources
                            .into_iter()
                            .map(|(image, frame)| (ordered[image], frame))
                            .collect(),
                        volume: Some(volume),
                        issues,
                    });
                }
            }
            result => {
                let error = result
                    .err()
                    .unwrap_or_else(|| Error::Geometry("empty series".to_string()));
                let role = match classify_role(draft, false, ordered.len(), only_secondary) {
                    // Reference images are taken in several directions.
                    Role::Localizer => Role::Localizer,
                    _ => Role::Unordered,
                };
                let severity = if role == Role::Localizer {
                    Severity::Info
                } else {
                    Severity::Notice
                };
                out.push(Stack {
                    role,
                    slices: all_frames(&ordered),
                    volume: None,
                    issues: vec![Issue::new(
                        "unordered_series",
                        severity,
                        unordered_reason(&error, lang).to_string(),
                    )],
                });
            }
        }
    }
    if !loose.is_empty() {
        let slices = all_frames(&loose);
        // Scans made of slices should say where each slice lies; radiographs,
        // ultrasound and scanned documents are complete without it.
        let expected = matches!(draft.modality.as_str(), "CT" | "MR" | "PT" | "NM");
        let grey = slices.iter().filter(|(at, _)| !is_color(at)).count();
        let without_position = (expected && grey > 0).then(|| {
            Issue::counted(
                "no_geometry",
                Severity::Notice,
                grey,
                sentence(
                    lang,
                    grey,
                    (
                        "1 imagen no lleva su posición en el cuerpo; se ve, pero no sirve para 3D.",
                        "{} imágenes no llevan su posición en el cuerpo; se ven, pero no sirven para 3D.",
                    ),
                    (
                        "1 image carries no position in the body (geometry); it can be viewed, but not used in 3D.",
                        "{} images carry no position in the body (geometry); they can be viewed, but not used in 3D.",
                    ),
                ),
            )
        });
        let lossy = loose.iter().any(|&at| {
            let image = &draft.parsed[at].image;
            image.is_color() && (image.transfer_syntax.is_lossy() || image.lossy_image_compression)
        });
        let lossy = lossy.then(|| {
            issue(
                "lossy_compression",
                Severity::Info,
                lang,
                "Las imágenes se guardaron con compresión que pierde algo de detalle; es lo habitual en las imágenes en color.",
                "The images were saved with compression that loses some detail; this is usual for colour images.",
            )
        });
        out.push(Stack {
            role: match classify_role(draft, grey == 0, slices.len(), only_secondary) {
                Role::Volume => Role::Loose,
                role => role,
            },
            slices,
            volume: None,
            issues: without_position.into_iter().chain(lossy).collect(),
        });
    }
    out
}

fn spacing_issues(volume: &Volume, lang: Language) -> Vec<Issue> {
    let (missing, uneven) = spacing_anomalies(volume);
    let mut issues = Vec::new();
    if missing > 0 {
        let every = millimetres(lang, volume.spacing_mm[0]);
        issues.push(Issue::counted(
            "missing_slices",
            Severity::Defect,
            missing,
            sentence(
                lang,
                missing,
                (
                    "Falta 1 corte en medio de la serie (hay uno cada {mm} mm).",
                    "Faltan {} cortes en medio de la serie (hay uno cada {mm} mm).",
                ),
                (
                    "1 slice is missing in the middle of the series (one every {mm} mm).",
                    "{} slices are missing in the middle of the series (one every {mm} mm).",
                ),
            )
            .replace("{mm}", &every),
        ));
    }
    if uneven {
        issues.push(issue(
            "irregular_spacing",
            Severity::Defect,
            lang,
            "Los cortes no están a distancias iguales; pueden faltar imágenes.",
            "The spacing between slices is irregular; images may be missing.",
        ));
    }
    issues
}

/// What the series is good for in 3D, for a dentist or a technician.
fn three_d_impact(
    lang: Language,
    issues: &[Issue],
    failed: usize,
    spacing_mm: f64,
) -> (bool, String) {
    let has = |code: &str| issues.iter().find(|issue| issue.code == code);
    let mut reasons = Vec::new();
    if let Some(missing) = has("missing_slices").and_then(|issue| issue.count) {
        reasons.push(sentence(
            lang,
            missing,
            ("falta 1 corte", "faltan {} cortes"),
            ("1 slice is missing", "{} slices are missing"),
        ));
    }
    if has("irregular_spacing").is_some() {
        reasons.push(
            lang.pick(
                "los cortes no están a distancias iguales",
                "slice spacing is irregular",
            )
            .to_string(),
        );
    }
    if let Some(lost) = has("lost_data").and_then(|issue| issue.count) {
        reasons.push(sentence(
            lang,
            lost,
            (
                "1 imagen ha perdido una parte",
                "{} imágenes han perdido una parte",
            ),
            ("1 image lost a part", "{} images lost a part"),
        ));
    }
    if let Some(blank) = has("blank_images")
        .filter(|issue| issue.severity == Severity::Defect)
        .and_then(|issue| issue.count)
    {
        reasons.push(sentence(
            lang,
            blank,
            ("1 imagen está vacía", "{} imágenes están vacías"),
            ("1 image is blank", "{} images are blank"),
        ));
    }
    if failed > 0 {
        reasons.push(sentence(
            lang,
            failed,
            ("1 imagen no se abre", "{} imágenes no se abren"),
            ("1 image does not open", "{} images do not open"),
        ));
    }
    if !reasons.is_empty() {
        let reasons = join(lang, &reasons);
        return (
            true,
            match lang {
                Language::Es => format!(
                    "Para el dentista o el técnico: {reasons}; la reconstrucción en 3D puede salir mal."
                ),
                Language::En => {
                    format!("For the dentist or technician: {reasons}; the 3D model may be wrong.")
                }
            },
        );
    }
    if spacing_mm > COARSE_SPACING_MM {
        let every = millimetres(lang, spacing_mm);
        return (
            false,
            match lang {
                Language::Es => format!(
                    "Se puede montar en 3D, pero con poco detalle: hay un corte cada {every} mm."
                ),
                Language::En => {
                    format!("It can be used in 3D, with little detail: one slice every {every} mm.")
                }
            },
        );
    }
    (
        false,
        lang.pick("Sirve para trabajar en 3D.", "Good for 3D work.")
            .to_string(),
    )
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
    stacks
        .into_iter()
        .enumerate()
        .map(|(position, stack)| {
            // Files that do not open cannot be assigned to a part of a split
            // series; they are counted once, with the first one.
            let failed: &[FailedRecord] = if position == 0 { &draft.failed } else { &[] };
            build_report(context, raw_uid, draft, stack, failed)
        })
        .collect()
}

fn build_report(
    context: &SeriesContext<'_>,
    raw_uid: &str,
    draft: &SeriesDraft,
    stack: Stack,
    failed: &[FailedRecord],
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
    let readable = stack.slices.len() - corrupt.len();
    let not_open = failed.len() + corrupt.len();
    let total = readable + not_open;
    let mut lost = slices_with_lost_data(draft, &stack);
    lost.retain(|slice| !corrupt.contains(slice));
    let open: Vec<usize> = (0..stack.slices.len())
        .filter(|slice| !corrupt.contains(slice))
        .collect();
    let blank_slices: Vec<bool> = open
        .iter()
        .map(|slice| {
            let (at, frame) = stack.slices[*slice];
            draft.parsed[at].frames.blank.binary_search(&frame).is_ok() && !lost.contains(slice)
        })
        .collect();
    let blank = blank_slices.iter().filter(|blank| **blank).count();
    let mut issues = failure_issues(failed, lang, privacy);
    issues.extend(corrupt_frames_issue(lang, corrupt.len()));
    issues.extend(lost_data_issue(lang, lost.len()));
    issues.extend(blank_issue(
        lang,
        stack.role,
        stack.has_positions(),
        &blank_slices,
    ));
    issues.extend(nonstandard_issue(lang, draft, &files));
    issues.extend(stack.issues);
    let role = if readable > 0 && blank >= readable {
        Role::Unusable
    } else {
        stack.role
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
    } else {
        (false, role.why_not_3d(lang).to_string())
    };
    let usable = role != Role::Unusable;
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
        let message = lang.pick(
            "Se abre, pero parece que ha perdido una parte.",
            "It opens, but seems to have lost a part.",
        );
        let key = &context.media.files[index].key;
        file_issue(lang, privacy, index, key, message)
    });
    let mut corrupt: Vec<usize> = corrupt.iter().map(|&slice| stack.slices[slice].0).collect();
    corrupt.sort_unstable();
    corrupt.dedup();
    let files_with_corrupt_frames = corrupt.iter().map(|&at| {
        let index = draft.parsed[at].file_index;
        let message = lang.pick(
            "Una parte de sus imágenes está dañada.",
            "Some of its images are corrupt.",
        );
        file_issue(
            lang,
            privacy,
            index,
            &context.media.files[index].key,
            message,
        )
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
        uid: privacy.uid(
            stack
                .volume
                .as_ref()
                .map_or(raw_uid, |volume| volume.series_uid.as_str()),
        ),
        modality: modality.clone(),
        body_part: body_part_label(lang, body_part.as_deref()),
        description: privacy.free_text(draft.description.as_deref()),
        what_it_is: format!("{plain_name}, {}", images(lang, total)),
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
    BuiltSeries {
        role,
        report,
        preview: PreviewSource {
            slices: slices_to_try(readable)
                .into_iter()
                .map(|slice| {
                    let (at, frame) = stack.slices[open[slice]];
                    (draft.parsed[at].file_index, frame)
                })
                .collect(),
            memory: files
                .iter()
                .map(|&at| frame_memory(&draft.parsed[at].image))
                .max()
                .unwrap_or(0),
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
    let mut names: Vec<String> = Vec::new();
    for entry in series {
        if !names.contains(&entry.plain_name) {
            names.push(entry.plain_name.clone());
        }
    }
    let more = names.len().saturating_sub(3);
    names.truncate(3);
    if more > 0 {
        names.push(lang.pick("otras", "others").to_string());
    }
    format!(
        "{}: {}, {}",
        join(lang, &names),
        count(
            lang,
            series.len(),
            ("serie", "series"),
            ("series", "series")
        ),
        images(lang, images_total)
    )
}
