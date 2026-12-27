//! The readable images of a series, as the sets that the report shows apart.

use std::collections::BTreeSet;

use crate::dicom::DicomImage;
use crate::doctor::{Issue, Language, Severity};
use crate::error::Error;
use crate::volume::{
    EVEN_SPACING_TOLERANCE, Volume, assemble_volumes_from_images, is_of_several_people,
    on_another_scale,
};

use super::series::{FEW_SLICES, Role, SeriesDraft, counted};

pub(super) const LOCALIZER_TYPES: &[&str] =
    &["LOCALIZER", "SCOUT", "TOPOGRAM", "SURVIEW", "SCANOGRAM"];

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

/// From a slice to the next one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Distance {
    /// There is room for this many slices between them.
    Whole(usize),
    /// This many times that of the others, which is not of whole slices.
    Uneven(f64),
}

/// The distance from each slice to the next one, if they say where they are.
pub(super) fn distances(volume: &Volume) -> impl Iterator<Item = Distance> {
    let nominal = volume.spacing_mm[0];
    let known = volume.has_geometry && nominal.is_finite() && nominal > 0.0;
    let positions = if known {
        volume.z_positions_mm.as_slice()
    } else {
        &[]
    };
    positions.windows(2).map(move |pair| {
        let times = (pair[1] - pair[0]) / nominal;
        let nearest = times.round();
        if nearest >= 1.0 && (times - nearest).abs() <= EVEN_SPACING_TOLERANCE {
            Distance::Whole(nearest as usize - 1)
        } else {
            Distance::Uneven(times)
        }
    })
}

fn why_unordered(error: &Error, lang: Language) -> &'static str {
    let texts = &lang.texts().findings;
    let lower = error.to_string().to_ascii_lowercase();
    if is_of_several_people(&lower) {
        texts.several_people
    } else if lower.contains("duplicate slice") {
        texts.same_position
    } else if lower.contains("dimensions") {
        texts.several_sizes
    } else if lower.contains("orthogonal") {
        texts.impossible_direction
    } else if lower.contains("orientation") {
        texts.several_directions
    } else if lower.contains("modality") {
        texts.several_modalities
    } else if lower.contains("spacing") {
        texts.several_scales
    } else if lower.contains("memory budget") {
        texts.too_large_for_3d
    } else {
        texts.odd_positions
    }
}

/// Notes the assembler leaves as warnings, in plain words.
fn assembly_notes(volume: &Volume, lang: Language) -> Vec<Issue> {
    let texts = &lang.texts().findings;
    let warned = |needle: &str| {
        volume
            .warnings
            .iter()
            .any(|warning| warning.to_ascii_lowercase().contains(needle))
    };
    let mut notes = Vec::new();
    if warned("lossy") {
        notes.push(Issue::new(
            "lossy_compression",
            Severity::Notice,
            texts.lossy.to_string(),
        ));
    }
    if warned("gantry tilt") {
        notes.push(Issue::new(
            "gantry_tilt",
            Severity::Info,
            texts.gantry_tilt.to_string(),
        ));
    }
    let repeated = volume
        .warnings
        .iter()
        .filter(|warning| warning.contains("dropped duplicate slice"))
        .count();
    notes.extend(counted(
        lang,
        "duplicate_slices",
        Severity::Info,
        repeated,
        &texts.duplicates,
    ));
    notes
}

/// Whether the values of a CT are Hounsfield units, as everyone expects.
fn rescale_issues<'a, I: Iterator<Item = &'a DicomImage>>(
    slices: impl Fn() -> I,
    lang: Language,
) -> Vec<Issue> {
    let texts = &lang.texts().findings;
    let silent = slices().filter(|image| !image.details.has_rescale).count();
    [
        ("no_rescale", silent, &texts.no_rescale),
        (
            "uneven_rescale",
            on_another_scale(slices()),
            &texts.uneven_rescale,
        ),
    ]
    .into_iter()
    .filter_map(|(code, n, text)| counted(lang, code, Severity::Notice, n, text))
    .collect()
}

/// Whether the values of the image are one, whatever is stored.
fn has_no_scale(image: &DicomImage) -> bool {
    !image.is_color() && image.details.has_rescale && image.rescale_slope == 0.0
}

/// From how many points of reference the images are told. Positions are only
/// comparable from one.
pub(crate) fn references_of<'a>(images: impl Iterator<Item = &'a DicomImage>) -> usize {
    images
        .filter_map(|image| image.details.frame_of_reference_uid.as_deref())
        .collect::<BTreeSet<_>>()
        .len()
}

fn reference_issue<'a>(
    slices: impl Iterator<Item = &'a DicomImage>,
    lang: Language,
) -> Option<Issue> {
    (references_of(slices) > 1).then(|| {
        let text = lang.texts().findings.several_references.to_string();
        Issue::new("several_references", Severity::Notice, text)
    })
}

/// A set of readable images that the report shows as one card.
pub(super) struct Stack {
    pub(super) role: Role,
    /// Position in `SeriesDraft::parsed` and frame of every slice, in order.
    pub(super) slices: Vec<(usize, usize)>,
    pub(super) volume: Option<Volume>,
    pub(super) issues: Vec<Issue>,
}

impl Stack {
    pub(super) fn has_positions(&self) -> bool {
        self.volume
            .as_ref()
            .is_some_and(|volume| volume.has_geometry)
    }
}

pub(super) fn stacks(draft: &SeriesDraft, lang: Language, only_secondary: bool) -> Vec<Stack> {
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
                    let sliced = || sources.iter().map(|&(image, _)| &images[image]);
                    if matches!(role, Role::Volume | Role::Single) && volume.modality == "CT" {
                        issues.extend(rescale_issues(sliced, lang));
                    }
                    issues.extend(reference_issue(sliced(), lang));
                    issues.extend(counted(
                        lang,
                        "zero_slope",
                        Severity::Notice,
                        sliced().filter(|image| has_no_scale(image)).count(),
                        &lang.texts().findings.zero_slope,
                    ));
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
                let mut reason = why_unordered(&error, lang).to_string();
                if role != Role::Localizer {
                    reason = format!("{reason} {}", lang.texts().findings.no_volume);
                }
                out.push(Stack {
                    role,
                    slices: all_frames(&ordered),
                    volume: None,
                    issues: vec![Issue::new("unordered_series", severity, reason)],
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
        let without_position = counted(
            lang,
            "no_geometry",
            Severity::Notice,
            if expected { grey } else { 0 },
            &lang.texts().findings.no_geometry,
        );
        let lossy = loose.iter().any(|&at| {
            let image = &draft.parsed[at].image;
            image.is_color() && (image.transfer_syntax.is_lossy() || image.lossy_image_compression)
        });
        let lossy = lossy.then(|| {
            Issue::new(
                "lossy_compression",
                Severity::Info,
                lang.texts().findings.lossy_color.to_string(),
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

pub(super) fn missing_slices(volume: &Volume, missing: usize, lang: Language) -> Option<Issue> {
    let texts = &lang.texts().findings;
    let every = lang.millimetres(volume.spacing_mm[0]);
    (missing > 0).then(|| {
        Issue::counted(
            "missing_slices",
            Severity::Defect,
            missing,
            lang.count_with(&texts.missing_slices, missing, &every),
        )
    })
}

fn spacing_issues(volume: &Volume, lang: Language) -> Vec<Issue> {
    let texts = &lang.texts().findings;
    let mut missing = 0usize;
    let mut uneven = false;
    for distance in distances(volume) {
        match distance {
            Distance::Whole(more) => missing += more,
            Distance::Uneven(_) => uneven = true,
        }
    }
    let mut issues = Vec::new();
    issues.extend(missing_slices(volume, missing, lang));
    if uneven {
        issues.push(Issue::new(
            "irregular_spacing",
            Severity::Defect,
            texts.irregular_spacing.to_string(),
        ));
    }
    issues
}
