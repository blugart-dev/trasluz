//! Where the images of a series are in the patient.

use crate::dicom::DicomImage;
use crate::doctor::album::Place;

/// The place of each image, if its file says it, and the points of reference
/// that they are told from.
pub(super) fn places<'a>(
    images: impl Iterator<Item = (&'a DicomImage, usize)>,
) -> (Vec<Option<Place>>, Vec<String>) {
    let mut references: Vec<String> = Vec::new();
    let mut place = |image: &DicomImage, frame: usize| {
        if !image.has_geometry {
            return None;
        }
        let metadata = image.frame_metadata.get(frame)?;
        let [a, b, c, d, e, f] = metadata.image_orientation;
        let [row_mm, col_mm] = metadata.pixel_spacing_mm;
        let along = |way: [f64; 3], mm: f64| way.map(|part| part * mm);
        let across = along([a, b, c], col_mm);
        let down = along([d, e, f], row_mm);
        let uid = image.details.frame_of_reference_uid.as_deref();
        let reference = uid.filter(|uid| !uid.is_empty()).map(|uid| {
            let known = references.iter().position(|one| one == uid);
            known.unwrap_or_else(|| {
                references.push(uid.to_string());
                references.len() - 1
            })
        });
        // The position that the file gives is that of the middle of a pixel.
        let half = |axis: usize| (across[axis] + down[axis]) / 2.0;
        Some(Place {
            corner: std::array::from_fn(|axis| metadata.image_position[axis] - half(axis)),
            across: along(across, image.cols as f64),
            down: along(down, image.rows as f64),
            reference,
        })
    };
    let places = images.map(|(image, frame)| place(image, frame)).collect();
    (places, references)
}
