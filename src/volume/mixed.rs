//! Images with one series UID that may not go together. Some programs give the
//! same UID to the series of two people, or to two studies: with only that, one
//! would be a volume on top of the other.

use std::collections::BTreeSet;

use crate::dicom::DicomImage;
use crate::error::Error;
use crate::i18n::Language;
use crate::identity::{Identities, Match, Person, field_label};

use super::AssembledSeries;
use super::geometry::{geometry_error, push_warning_unique};

/// In the reason of an error, and in no other one.
const SEVERAL_PEOPLE: &str = "the images are of more than one person";
const DOUBT: &str = "the patient data differ between images";
const SEVERAL_STUDIES: &str = "the images of this series are of ";
const SEVERAL_REFERENCES: &str = "the images of this volume are told from ";

/// Whether something was refused because it is of two people.
pub(crate) fn is_of_several_people(reason: &str) -> bool {
    reason.contains(SEVERAL_PEOPLE)
}

/// Whether a warning says that the images may not be of one person, study and
/// place. It is never left out.
pub(crate) fn tells_of_a_mixture(warning: &str) -> bool {
    [DOUBT, SEVERAL_STUDIES, SEVERAL_REFERENCES]
        .iter()
        .any(|start| warning.starts_with(start))
}

/// Refuses the images of two people, as the check tells them apart, and gives
/// what has to be said if it is not sure that they go together. Nothing of what
/// the files say of a person is in it.
pub(super) fn check(images: &[DicomImage]) -> Result<Vec<String>, Error> {
    let mut people = Identities::default();
    for image in images {
        people.add(Person::from(image), image.accession_number.as_deref());
    }
    let mut warnings = Vec::new();
    match people.worst() {
        Match::Same => {}
        Match::Unclear => {
            let fields = people.differing_fields().into_iter();
            let fields: Vec<_> = fields.map(|one| field_label(Language::En, one)).collect();
            warnings.push(format!(
                "{DOUBT} ({}); it may be one person written in two ways, or two people: check it",
                fields.join(", ")
            ));
        }
        Match::Different => {
            return Err(geometry_error(format!(
                "{SEVERAL_PEOPLE}, so they are not put together as a volume; use a folder with the files of only one of them"
            )));
        }
    }
    // One that does not say it is not known to be of the study of the others.
    let studies: BTreeSet<Option<&str>> = images
        .iter()
        .map(|image| image.study_uid.as_deref())
        .collect();
    if studies.len() > 1 {
        warnings.push(format!(
            "{SEVERAL_STUDIES}{} different studies (StudyInstanceUID); they may not be aligned with each other",
            studies.len()
        ));
    }
    Ok(warnings)
}

/// From how many points of reference the images are told. Positions are only
/// comparable from one.
pub(crate) fn references_of<'a>(images: impl Iterator<Item = &'a DicomImage>) -> usize {
    images
        .filter_map(|image| image.details.frame_of_reference_uid.as_deref())
        .collect::<BTreeSet<_>>()
        .len()
}

/// Says it in each volume, and also whether its slices have more than one point
/// of reference: their positions cannot be compared then.
pub(super) fn warn(images: &[DicomImage], warnings: &[String], groups: &mut [AssembledSeries]) {
    for group in groups {
        let volume = &mut group.volume;
        for warning in warnings {
            push_warning_unique(&mut volume.warnings, warning.clone());
        }
        let sources = group.slice_sources.iter();
        let references = references_of(sources.map(|&(image, _)| &images[image]));
        if volume.has_geometry && references > 1 {
            let warning = format!(
                "{SEVERAL_REFERENCES}{references} different points of reference (FrameOfReferenceUID); they may not be aligned with each other"
            );
            push_warning_unique(&mut volume.warnings, warning);
        }
    }
}
