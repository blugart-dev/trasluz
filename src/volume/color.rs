//! Colour series: pictures shown one by one, seldom slices with a place in
//! the body.

use std::collections::{BTreeMap, BTreeSet};

use crate::dicom::{DicomImage, FrameMetadata};
use crate::error::Error;

use super::assemble::{assemble_series_groups, ensure_volume_memory_budget};
use super::geometry::{
    Orientation, dot, geometry_error, norm, push_warning_unique, scale, spacing_close, sub,
    typical_gap, validated_orientation,
};
use super::grouping::derived_volume_uid;
use super::{AssembledSeries, DUPLICATE_EPS, ORIENTATION_EPS, SliceData, Volume};

const NOT_A_STACK: &str = "the colour images do not lie one behind another, each at its own position; they are viewable slice by slice only and are not a measurable volume";

/// Whether these images are only pictures, so that one that is missing does
/// not distort the others.
pub(super) fn only_pictures(images: &[DicomImage]) -> bool {
    images
        .iter()
        .all(|image| image.is_color() && !image.has_geometry)
}

/// Tells that `count` files of the series are not among its pictures.
pub(super) fn warn_missing_files(volume: &mut Volume, count: usize) {
    push_warning_unique(
        &mut volume.warnings,
        format!(
            "{count} file(s) of this series could not be used, so their images are missing here"
        ),
    );
}

/// The groups of a series with colour images: its slices in greyscale, if
/// any, and the colour images of each size.
pub(super) fn assemble_color_series_groups(
    images: &[DicomImage],
) -> Result<Vec<AssembledSeries>, Error> {
    let first = &images[0];
    for image in images {
        if image.series_uid != first.series_uid {
            return Err(geometry_error(format!(
                "SeriesInstanceUID mismatch inside assembly: '{}' vs '{}'",
                image.series_uid, first.series_uid
            )));
        }
        if image.modality != first.modality {
            return Err(geometry_error(format!(
                "inconsistent Modality across slices in series: '{}' vs '{}'",
                image.modality, first.modality
            )));
        }
    }
    let mut grey = Vec::new();
    let mut sizes: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (index, image) in images.iter().enumerate() {
        if image.is_color() {
            let size = (image.rows, image.cols);
            sizes.entry(size).or_default().push(index);
        } else {
            grey.push(index);
        }
    }
    let split = sizes.len() + usize::from(!grey.is_empty()) > 1;
    let mut used_uids = BTreeSet::new();
    let mut groups = Vec::new();
    if !grey.is_empty() {
        let slices: Vec<DicomImage> = grey.iter().map(|&index| images[index].clone()).collect();
        groups = assemble_series_groups(&slices)?;
        for group in &mut groups {
            for (image, _) in &mut group.slice_sources {
                *image = grey[*image];
            }
        }
        if let [group] = groups.as_mut_slice() {
            group.volume.series_uid =
                derived_volume_uid(&first.series_uid, "grayscale", &mut used_uids);
            group.volume.description = Some("grayscale images".to_string());
        }
        used_uids.extend(groups.iter().map(|group| group.volume.series_uid.clone()));
    }
    for ((rows, cols), members) in sizes {
        let mut group = assemble_pictures(images, members)?;
        if split {
            let name = format!("color images of {cols}x{rows}");
            group.volume.series_uid = derived_volume_uid(&first.series_uid, &name, &mut used_uids);
            group.volume.description = Some(name);
        }
        groups.push(group);
    }
    Ok(groups)
}

fn frame_metadata(image: &DicomImage, frame: usize) -> Option<&FrameMetadata> {
    image
        .frame_metadata
        .get(frame)
        .or_else(|| image.frame_metadata.first())
        .filter(|_| image.has_geometry)
}

fn is_spacing([dy, dx]: [f64; 2]) -> bool {
    dy.is_finite() && dx.is_finite() && dy > 0.0 && dx > 0.0
}

fn same_spacing(a: [f64; 2], b: [f64; 2]) -> bool {
    spacing_close(a[0], b[0]) && spacing_close(a[1], b[1])
}

/// Frames that lie one behind another in the body.
struct Stack {
    orientation: Orientation,
    origin: [f64; 3],
    positions: Vec<f64>,
}

/// Sorts `frames` by position when each one has its own, along the line that
/// goes through all of them. Otherwise leaves them as they are.
fn stack(images: &[DicomImage], frames: &mut Vec<(usize, usize)>) -> Option<Stack> {
    let all: Vec<&FrameMetadata> = frames
        .iter()
        .map(|&(image, frame)| frame_metadata(&images[image], frame))
        .collect::<Option<_>>()?;
    let first = all[0];
    let orientation = validated_orientation(&first.image_orientation).ok()?;
    let spacing = first.pixel_spacing_mm;
    if !is_spacing(spacing) {
        return None;
    }
    let mut placed = Vec::with_capacity(all.len());
    for (metadata, &source) in all.iter().zip(frames.iter()) {
        let same_direction = metadata
            .image_orientation
            .iter()
            .zip(&first.image_orientation)
            .all(|(a, b)| (a - b).abs() <= ORIENTATION_EPS);
        let from_first = sub(metadata.image_position, first.image_position);
        let along = dot(from_first, orientation.normal);
        let aside = norm(sub(from_first, scale(orientation.normal, along)));
        let in_line = along.is_finite() && aside <= spacing[0].min(spacing[1]) / 10.0;
        if !(same_direction && in_line && same_spacing(metadata.pixel_spacing_mm, spacing)) {
            return None;
        }
        placed.push((along, metadata.image_position, source));
    }
    placed.sort_by(|a, b| a.0.total_cmp(&b.0));
    if placed
        .windows(2)
        .any(|pair| pair[1].0 - pair[0].0 <= DUPLICATE_EPS)
    {
        return None;
    }
    *frames = placed.iter().map(|&(_, _, source)| source).collect();
    let (start, origin, _) = placed[0];
    Some(Stack {
        orientation,
        origin,
        positions: placed.iter().map(|&(along, ..)| along - start).collect(),
    })
}

/// Height and width of the pixels, to draw them with their shape, if every
/// frame says the same.
fn pixel_shape(images: &[DicomImage], frames: &[(usize, usize)]) -> Option<[f64; 2]> {
    let mut spacings = frames.iter().map(|&(image, frame)| {
        frame_metadata(&images[image], frame)
            .map(|metadata| metadata.pixel_spacing_mm)
            .filter(|&spacing| is_spacing(spacing))
    });
    let first = spacings.next()??;
    spacings
        .all(|other| other.is_some_and(|other| same_spacing(other, first)))
        .then_some(first)
}

/// One group with the images of `members`, all colour and of one size.
fn assemble_pictures(
    images: &[DicomImage],
    mut members: Vec<usize>,
) -> Result<AssembledSeries, Error> {
    // Images without a number go last.
    members.sort_by_key(|&index| {
        let number = images[index].instance_number;
        (number.is_none(), number)
    });
    let first = &images[members[0]];
    let (rows, cols) = (first.rows, first.cols);
    if rows == 0 || cols == 0 {
        return Err(geometry_error("Rows and Columns must be positive"));
    }
    let mut frames = Vec::new();
    let mut warnings = Vec::new();
    for &index in &members {
        let image = &images[index];
        if image.number_of_frames == 0
            || (!image.frames.is_empty() && image.frames.len() != image.number_of_frames)
        {
            return Err(geometry_error(format!(
                "decoded frame count {} does not match NumberOfFrames={}",
                image.frames.len(),
                image.number_of_frames
            )));
        }
        frames.extend((0..image.number_of_frames).map(|frame| (index, frame)));
        // The parser already warns about burned-in text and missing geometry.
        for warning in &image.warnings {
            push_warning_unique(&mut warnings, warning.clone());
        }
        let bits = image.color_bits();
        if bits > 8 {
            push_warning_unique(
                &mut warnings,
                format!("colour channels have {bits} bits and are scaled to 8"),
            );
        }
    }
    let stack = stack(images, &mut frames);
    let has_geometry = stack.is_some();
    if !has_geometry && members.iter().all(|&index| images[index].has_geometry) {
        push_warning_unique(&mut warnings, NOT_A_STACK.to_string());
    }
    let slices = frames.len();
    let [dy, dx] = pixel_shape(images, &frames).unwrap_or([1.0, 1.0]);
    let stack = stack.unwrap_or_else(|| Stack {
        orientation: Orientation {
            row: [1.0, 0.0, 0.0],
            col: [0.0, 1.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        },
        origin: [0.0; 3],
        positions: (0..slices).map(|index| index as f64).collect(),
    });
    let gaps: Vec<f64> = stack.positions.windows(2).map(|z| z[1] - z[0]).collect();
    let dz = if gaps.is_empty() {
        [first.spacing_between_slices_mm, first.slice_thickness_mm]
            .into_iter()
            .flatten()
            .find(|value| has_geometry && value.is_finite() && *value > 0.0)
            .unwrap_or(1.0)
    } else {
        typical_gap(&gaps)
    };
    let samples = rows
        .checked_mul(cols)
        .and_then(|pixels| pixels.checked_mul(3))
        .ok_or_else(|| geometry_error("color frame sample count overflow"))?;
    let mut data = Vec::with_capacity(slices);
    for &(index, frame) in &frames {
        let image = &images[index];
        let raw = match image.frames.get(frame) {
            Some(decoded) if decoded.samples.len() != samples => {
                return Err(geometry_error(format!(
                    "color frame {frame} has {} channel samples, expected {samples}",
                    decoded.samples.len()
                )));
            }
            Some(decoded) => decoded
                .samples
                .iter()
                .map(|&value| u16::from(image.color_byte(value)))
                .collect(),
            None => Vec::new(),
        };
        data.push(SliceData {
            raw,
            signed: false,
            slope: 1.0,
            intercept: 0.0,
        });
    }
    let volume = Volume {
        series_uid: first.series_uid.clone(),
        modality: first.modality.clone(),
        monochrome1: false,
        rows,
        cols,
        slices,
        color: true,
        has_geometry,
        photometric_interpretation: Some(first.photometric_interpretation.as_str().to_string()),
        spacing_mm: [dz, dy, dx],
        warnings,
        description: None,
        study_uid: first.study_uid.clone(),
        study_description: first.study_description.clone(),
        series_description: first.series_description.clone(),
        body_part: first.body_part.clone(),
        diffusion_b_value: None,
        diffusion_gradient_orientation: None,
        source_directory: None,
        image_position: stack.origin,
        row_dir: stack.orientation.row,
        col_dir: stack.orientation.col,
        normal: stack.orientation.normal,
        z_positions_mm: stack.positions,
        gantry_tilt: None,
        philips: Vec::new(),
        data,
    };
    ensure_volume_memory_budget(&volume)?;
    Ok(AssembledSeries {
        volume,
        slice_sources: frames,
    })
}
