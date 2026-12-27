//! The two scales of an MR of Philips. The one of the standard gives what the
//! console of the scanner shows, which may be on another scale in each slice or
//! in each series. The private one gives the values that the maker calls
//! floating point, that can be compared: the stored value less the private
//! intercept, over the private slope. With the names of Chenevert and others
//! (Transl Oncol 2014;7:65), it is `(PV·RS + RI) / (RS·SS)`, with `SI = -RI/RS`.

use crate::dicom::DicomImage;

use super::{SliceData, Volume};

/// How far, in stored values, the two intercepts may be: both are rounded.
const SAME_ORIGIN: f64 = 0.5;
/// How far two scales may be, as a part of them, and be the same.
const SAME_SCALE: f64 = 1e-4;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= SAME_SCALE * a.abs().max(b.abs()).max(1e-9)
}

/// From a stored value to that of the maker, if nothing contradicts it.
fn of_frame(image: &DicomImage, frame: usize) -> Option<[f64; 2]> {
    let metadata = image.frame_metadata.get(frame)?;
    let [slope, intercept] = metadata.philips_scale?;
    // In older files the public scale is not there.
    let agree = !image.details.has_rescale
        || metadata.rescale_slope != 0.0
            && (metadata.rescale_intercept / metadata.rescale_slope + intercept).abs()
                <= SAME_ORIGIN;
    agree.then_some([1.0 / slope, 0.0 - intercept / slope])
}

/// What the warning of a second scale begins with.
const SECOND_SCALE: &str = "this MR of Philips has a second scale";

/// The warnings of a volume whose values are given by the private scale: that
/// they are of the other one would not be true.
pub(crate) fn warnings_with_it(volume: &Volume) -> Vec<String> {
    let mut warnings = volume.warnings.clone();
    warnings.retain(|warning| !warning.starts_with(SECOND_SCALE));
    warnings.push(
        "the values are those that Philips calls floating point, by its private elements (2005,100E) and (2005,100D), and not those of the standard rescale"
            .to_string(),
    );
    warnings
}

fn warning(data: &[SliceData], scales: &[Option<[f64; 2]>]) -> Option<String> {
    let slices = || data.iter().zip(scales);
    // As the public scale is, nothing would change.
    let same = |(slice, scale): (&SliceData, &Option<[f64; 2]>)| {
        scale.is_some_and(|[by, plus]| close(by, slice.slope) && close(plus, slice.intercept))
    };
    if slices().all(same) {
        return None;
    }
    let ratio = |(slice, scale): (&SliceData, &Option<[f64; 2]>)| Some(slice.slope / (*scale)?[0]);
    let ratios: Option<Vec<f64>> = slices().map(ratio).collect();
    let even = |ratios: Vec<f64>| ratios.iter().all(|ratio| close(*ratio, ratios[0]));
    let more = match ratios.is_some_and(even) {
        true => "",
        false => {
            "; it is not in the same proportion in all the slices, so do not compare the values of one with those of another"
        }
    };
    Some(format!(
        "{SECOND_SCALE} in private elements, (2005,100E) and (2005,100D): the values given are those of the standard rescale, and not those that the maker calls floating point{more}"
    ))
}

/// Reads the private scale of each slice of a volume, and says it if there is
/// one.
pub(super) fn take(volume: &mut Volume, images: &[DicomImage], sources: &[(usize, usize)]) {
    if volume.modality != "MR" || volume.color {
        return;
    }
    let mut said = sources
        .iter()
        .filter_map(|&(image, frame)| images[image].frame_metadata.get(frame));
    if said.all(|metadata| metadata.philips_scale.is_none()) {
        return;
    }
    let scales: Vec<_> = sources
        .iter()
        .map(|&(image, frame)| of_frame(&images[image], frame))
        .collect();
    volume.warnings.extend(warning(&volume.data, &scales));
    volume.philips = scales;
}
