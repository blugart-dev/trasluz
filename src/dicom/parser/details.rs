//! What a file says besides its image: when it was taken, how to turn its
//! values into others, and how to measure on it. All of it is optional: what
//! is not understood is left out with a warning, and the image still opens.

use std::sync::Arc;

use crate::error::Error;

use super::philips::{MrScale, is_scale_element};
use super::primitives::*;
use super::sequences::{
    SequenceContext, next_item_header, parse_sequence_from_header, skip_value_after_header,
};
use super::tags::*;
use super::types::{Header, RawFields, Warnings};

const TAG_SOP_INSTANCE_UID: Tag = (0x0008, 0x0018);
const TAG_STUDY_DATE: Tag = (0x0008, 0x0020);
const TAG_SERIES_DATE: Tag = (0x0008, 0x0021);
const TAG_ACQUISITION_DATE: Tag = (0x0008, 0x0022);
const TAG_SERIES_TIME: Tag = (0x0008, 0x0031);
const TAG_FRAME_OF_REFERENCE_UID: Tag = (0x0020, 0x0052);
const TAG_RESCALE_TYPE: Tag = (0x0028, 0x1054);

const TAG_PATIENT_ORIENTATION: Tag = (0x0020, 0x0020);
const TAG_ANATOMICAL_ORIENTATION: Tag = (0x0010, 0x2210);

const TAG_PATIENT_WEIGHT: Tag = (0x0010, 0x1030);
const TAG_FRAME_DURATION: Tag = (0x0018, 0x1242);
const TAG_CORRECTED_IMAGE: Tag = (0x0028, 0x0051);
const TAG_UNITS: Tag = (0x0054, 0x1001);
const TAG_SUV_TYPE: Tag = (0x0054, 0x1006);
const TAG_DECAY_CORRECTION: Tag = (0x0054, 0x1102);
const TAG_DECAY_FACTOR: Tag = (0x0054, 0x1321);
const TAG_RADIOPHARMACEUTICAL_SEQUENCE: Tag = (0x0054, 0x0016);
const TAG_RADIOPHARMACEUTICAL_START_TIME: Tag = (0x0018, 0x1072);
const TAG_RADIOPHARMACEUTICAL_START_DATE_TIME: Tag = (0x0018, 0x1078);
const TAG_RADIONUCLIDE_TOTAL_DOSE: Tag = (0x0018, 0x1074);
const TAG_RADIONUCLIDE_HALF_LIFE: Tag = (0x0018, 0x1075);

/// The private block that Philips uses in a PET. With another number, which the
/// standard allows, it is not looked for.
const TAG_PHILIPS_PET_CREATOR: Tag = (0x7053, 0x0010);
const TAG_PHILIPS_SUV_FACTOR: Tag = (0x7053, 0x1000);
const TAG_PHILIPS_ACTIVITY_FACTOR: Tag = (0x7053, 0x1009);
const PHILIPS_PET: &str = "Philips PET Private Group";

const TAG_ULTRASOUND_REGIONS: Tag = (0x0018, 0x6011);
const TAG_REGION_SPATIAL_FORMAT: Tag = (0x0018, 0x6012);
const TAG_REGION_MIN_X: Tag = (0x0018, 0x6018);
const TAG_REGION_MIN_Y: Tag = (0x0018, 0x601A);
const TAG_REGION_MAX_X: Tag = (0x0018, 0x601C);
const TAG_REGION_MAX_Y: Tag = (0x0018, 0x601E);
const TAG_REGION_UNITS_X: Tag = (0x0018, 0x6024);
const TAG_REGION_UNITS_Y: Tag = (0x0018, 0x6026);
const TAG_REGION_DELTA_X: Tag = (0x0018, 0x602C);
const TAG_REGION_DELTA_Y: Tag = (0x0018, 0x602E);

/// Screens have a few regions; the rest are not kept.
const MAX_REGIONS: usize = 64;

/// For `largest_value`.
pub(super) const fn is_detail(tag: Tag) -> bool {
    matches!(
        tag,
        TAG_SOP_INSTANCE_UID
            | TAG_STUDY_DATE
            | TAG_SERIES_DATE
            | TAG_ACQUISITION_DATE
            | TAG_SERIES_TIME
            | TAG_FRAME_OF_REFERENCE_UID
            | TAG_RESCALE_TYPE
            | TAG_PATIENT_ORIENTATION
            | TAG_ANATOMICAL_ORIENTATION
            | TAG_PATIENT_WEIGHT
            | TAG_FRAME_DURATION
            | TAG_CORRECTED_IMAGE
            | TAG_UNITS
            | TAG_SUV_TYPE
            | TAG_DECAY_CORRECTION
            | TAG_DECAY_FACTOR
            | TAG_PHILIPS_PET_CREATOR
            | TAG_PHILIPS_SUV_FACTOR
            | TAG_PHILIPS_ACTIVITY_FACTOR
    ) || is_scale_element(tag)
}

pub(super) const fn is_detail_sequence(tag: Tag) -> bool {
    matches!(
        tag,
        TAG_RADIOPHARMACEUTICAL_SEQUENCE | TAG_ULTRASOUND_REGIONS
    )
}

/// The elements read of the items of those sequences.
pub(super) const fn is_detail_item_element(tag: Tag) -> bool {
    matches!(
        tag,
        TAG_RADIOPHARMACEUTICAL_START_TIME
            | TAG_RADIOPHARMACEUTICAL_START_DATE_TIME
            | TAG_RADIONUCLIDE_TOTAL_DOSE
            | TAG_RADIONUCLIDE_HALF_LIFE
            | TAG_REGION_SPATIAL_FORMAT
            | TAG_REGION_MIN_X
            | TAG_REGION_MIN_Y
            | TAG_REGION_MAX_X
            | TAG_REGION_MAX_Y
            | TAG_REGION_UNITS_X
            | TAG_REGION_UNITS_Y
            | TAG_REGION_DELTA_X
            | TAG_REGION_DELTA_Y
    )
}

/// What a PET says of the dose. Times are as they are written.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Pet {
    pub(crate) units: Option<String>,
    pub(crate) suv_type: Option<String>,
    pub(crate) decay_correction: Option<String>,
    pub(crate) corrected: Vec<String>,
    pub(crate) weight_kg: Option<f64>,
    pub(crate) frame_ms: Option<f64>,
    pub(crate) decay_factor: Option<f64>,
    pub(crate) dose_bq: Option<f64>,
    pub(crate) half_life_s: Option<f64>,
    pub(crate) start_time: Option<String>,
    pub(crate) start_date_time: Option<String>,
    /// How many were given. With more than one it is not known which is seen.
    pub(crate) doses: usize,
    pub(crate) philips: Philips,
}

/// What a value of a PET of Philips is multiplied by, in its private elements.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Philips {
    /// Whether these elements are those of Philips: others may use the same
    /// numbers for something else.
    is_theirs: bool,
    pub(crate) to_uptake: Option<f64>,
    pub(crate) to_activity: Option<f64>,
}

/// A part of an ultrasound picture, and what a pixel measures in it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Region {
    /// Left, top, right and bottom, all of them inside.
    pub(crate) bounds: [u32; 4],
    /// Of tissue in two dimensions, and not of a trace or a spectrum.
    pub(crate) is_tissue: bool,
    /// Height and width of a pixel, if both are lengths.
    pub(crate) pixel_mm: Option<[f64; 2]>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Details {
    pub(crate) sop_instance_uid: Option<String>,
    pub(crate) study_date: Option<String>,
    pub(crate) series_date: Option<String>,
    pub(crate) acquisition_date: Option<String>,
    pub(crate) series_time: Option<String>,
    pub(crate) frame_of_reference_uid: Option<String>,
    pub(crate) rescale_type: Option<String>,
    /// Whether every frame says how to turn its values into the real ones.
    pub(crate) has_rescale: bool,
    /// Towards where rows and columns go, in letters.
    pub(crate) patient_orientation: Vec<String>,
    /// Animals on four legs have other names for their sides.
    pub(crate) is_person: bool,
    pub(crate) pet: Pet,
    /// Of an MR of Philips with one image. That of each frame is in its metadata.
    pub(super) mr_scale: MrScale,
    pub(crate) regions: Vec<Region>,
}

impl Default for Details {
    fn default() -> Self {
        Self {
            sop_instance_uid: None,
            study_date: None,
            series_date: None,
            acquisition_date: None,
            series_time: None,
            frame_of_reference_uid: None,
            rescale_type: None,
            has_rescale: false,
            patient_orientation: Vec::new(),
            is_person: true,
            pet: Pet::default(),
            mr_scale: MrScale::default(),
            regions: Vec::new(),
        }
    }
}

impl Details {
    pub(crate) fn memory(&self) -> usize {
        let pet = &self.pet;
        let texts = [
            &self.sop_instance_uid,
            &self.study_date,
            &self.series_date,
            &self.acquisition_date,
            &self.series_time,
            &self.frame_of_reference_uid,
            &self.rescale_type,
            &pet.units,
            &pet.suv_type,
            &pet.decay_correction,
            &pet.start_time,
            &pet.start_date_time,
        ];
        let lists = pet
            .corrected
            .iter()
            .chain(&self.patient_orientation)
            .map(|text| size_of::<String>() + text.len());
        size_of::<Self>()
            + size_of_val(self.regions.as_slice())
            + texts.into_iter().flatten().map(String::len).sum::<usize>()
            + lists.sum::<usize>()
    }
}

impl RawFields {
    pub(super) fn shared_details(&mut self, has_rescale: bool) -> Arc<Details> {
        self.details.has_rescale = has_rescale;
        Arc::new(std::mem::take(&mut self.details))
    }
}

/// One element outside of sequences.
pub(super) fn take_detail(
    details: &mut Details,
    warnings: &mut Warnings,
    header: &Header,
    value: &[u8],
) {
    let text = |vr: &[u8; 2], name: &'static str| {
        expect_vr(header, &[*vr])
            .and_then(|()| decode_optional_text(value, name))
            .map_err(|error| optional_warning(name, &error))
    };
    let number = |vrs: &[[u8; 2]], name: &'static str| {
        expect_vr(header, vrs)
            .and_then(|()| decode_optional_ds(value, name))
            .map_err(|error| optional_warning(name, &error))
    };
    let pet = &mut details.pet;
    let done = match header.tag {
        TAG_SOP_INSTANCE_UID => {
            text(b"UI", "SOPInstanceUID").map(|uid| details.sop_instance_uid = uid)
        }
        TAG_STUDY_DATE => text(b"DA", "StudyDate").map(|date| details.study_date = date),
        TAG_SERIES_DATE => text(b"DA", "SeriesDate").map(|date| details.series_date = date),
        TAG_ACQUISITION_DATE => {
            text(b"DA", "AcquisitionDate").map(|date| details.acquisition_date = date)
        }
        TAG_SERIES_TIME => text(b"TM", "SeriesTime").map(|time| details.series_time = time),
        TAG_FRAME_OF_REFERENCE_UID => {
            text(b"UI", "FrameOfReferenceUID").map(|uid| details.frame_of_reference_uid = uid)
        }
        TAG_RESCALE_TYPE => text(b"LO", "RescaleType").map(|kind| details.rescale_type = kind),
        TAG_PATIENT_ORIENTATION => expect_vr(header, &[*b"CS"])
            .and_then(|()| decode_multi_text(value, "PatientOrientation"))
            .map(|list| details.patient_orientation = list)
            .map_err(|error| optional_warning("PatientOrientation", &error)),
        TAG_ANATOMICAL_ORIENTATION => text(b"CS", "AnatomicalOrientationType")
            .map(|kind| details.is_person = kind.is_none_or(|kind| kind == "BIPED")),
        TAG_PATIENT_WEIGHT => {
            number(&[*b"DS"], "PatientWeight").map(|weight| pet.weight_kg = weight)
        }
        TAG_FRAME_DURATION => {
            number(&[*b"IS"], "ActualFrameDuration").map(|time| pet.frame_ms = time)
        }
        TAG_CORRECTED_IMAGE => expect_vr(header, &[*b"CS"])
            .and_then(|()| decode_multi_text(value, "CorrectedImage"))
            .map(|list| pet.corrected = list)
            .map_err(|error| optional_warning("CorrectedImage", &error)),
        TAG_UNITS => text(b"CS", "Units").map(|units| pet.units = units),
        TAG_SUV_TYPE => text(b"CS", "SUVType").map(|kind| pet.suv_type = kind),
        TAG_DECAY_CORRECTION => {
            text(b"CS", "DecayCorrection").map(|kind| pet.decay_correction = kind)
        }
        TAG_DECAY_FACTOR => number(&[*b"DS"], "DecayFactor").map(|by| pet.decay_factor = by),
        // It goes before the others, as tags are in order.
        TAG_PHILIPS_PET_CREATOR => {
            let creator = decode_optional_text(value, "").ok().flatten();
            pet.philips.is_theirs = creator.as_deref() == Some(PHILIPS_PET);
            Ok(())
        }
        TAG_PHILIPS_SUV_FACTOR if pet.philips.is_theirs => {
            number(&[*b"DS"], "SUV factor of Philips").map(|by| pet.philips.to_uptake = by)
        }
        TAG_PHILIPS_ACTIVITY_FACTOR if pet.philips.is_theirs => {
            number(&[*b"DS"], "activity factor of Philips").map(|by| pet.philips.to_activity = by)
        }
        tag if is_scale_element(tag) => {
            details.mr_scale.take(header, value);
            Ok(())
        }
        _ => Ok(()),
    };
    if let Err(warning) = done {
        warnings.push(warning);
    }
}

/// The elements of an item that are used, in order.
type Item = Vec<(Header, Vec<u8>)>;

fn read_item(
    data: &[u8],
    pos: &mut usize,
    item_end: Option<usize>,
    ctx: SequenceContext,
) -> Result<Item, Error> {
    let mut item = Item::new();
    let bound = item_end.unwrap_or(ctx.bound);
    while let Some(header) = next_item_header(data, pos, item_end, ctx, "optional sequence")? {
        let start = *pos;
        skip_value_after_header(data, pos, bound, ctx.implicit, ctx.depth, &header)?;
        // There is one place for each of them.
        if is_detail_item_element(header.tag)
            && header.length != UNDEFINED_LENGTH
            && header.length <= 64
            && item.iter().all(|(other, _)| other.tag != header.tag)
        {
            let value = data[start..*pos].to_vec();
            item.push((header, value));
        }
    }
    Ok(item)
}

fn value_of(item: &Item, tag: Tag) -> Option<&(Header, Vec<u8>)> {
    item.iter().find(|(header, _)| header.tag == tag)
}

fn text_of(item: &Item, tag: Tag) -> Option<String> {
    let (_, value) = value_of(item, tag)?;
    decode_optional_text(value, "").ok().flatten()
}

fn number_of(item: &Item, tag: Tag) -> Option<f64> {
    let (_, value) = value_of(item, tag)?;
    decode_optional_ds(value, "").ok().flatten()
}

/// A number written in binary, of the size that it has.
fn binary_of(item: &Item, tag: Tag) -> Option<f64> {
    let (header, value) = value_of(item, tag)?;
    match value.len() {
        2 => decode_us(value, "", header.order).ok().map(f64::from),
        4 => decode_single_u32(value, "", header.order)
            .ok()
            .map(f64::from),
        _ => decode_optional_fd(value, "", header.order).ok().flatten(),
    }
}

fn region_of(item: &Item) -> Option<Region> {
    const TWO_DIMENSIONS: f64 = 1.0;
    const CENTIMETRES: f64 = 3.0;
    let bound = |tag| binary_of(item, tag).map(|value| value as u32);
    let size = |units, delta| {
        let size = binary_of(item, delta).map(|cm| cm.abs() * 10.0);
        size.filter(|mm| binary_of(item, units) == Some(CENTIMETRES) && (1e-4..=1e2).contains(mm))
    };
    let height = size(TAG_REGION_UNITS_Y, TAG_REGION_DELTA_Y);
    let width = size(TAG_REGION_UNITS_X, TAG_REGION_DELTA_X);
    let bounds = [
        bound(TAG_REGION_MIN_X)?,
        bound(TAG_REGION_MIN_Y)?,
        bound(TAG_REGION_MAX_X)?,
        bound(TAG_REGION_MAX_Y)?,
    ];
    (bounds[0] <= bounds[2] && bounds[1] <= bounds[3]).then(|| Region {
        bounds,
        is_tissue: binary_of(item, TAG_REGION_SPATIAL_FORMAT) == Some(TWO_DIMENSIONS),
        pixel_mm: height.zip(width).map(|(height, width)| [height, width]),
    })
}

/// Reads one of these sequences, or leaves it to be skipped as any other: then
/// it returns `false`, and `pos` does not move.
pub(super) fn take_detail_sequence(
    fields: &mut RawFields,
    data: &[u8],
    pos: &mut usize,
    header: &Header,
    implicit: bool,
) -> bool {
    // With another VR, nobody can tell what is inside.
    if !implicit && header.vr != Some(*b"SQ") {
        return false;
    }
    let ctx = SequenceContext {
        bound: data.len(),
        depth: 1,
        implicit,
        max_items: MAX_FRAMES,
        order: header.order,
    };
    let is_regions = header.tag == TAG_ULTRASOUND_REGIONS;
    let mut regions = Vec::new();
    let mut first = None;
    let mut end = *pos;
    // Items are not kept: there may be as many as the file has room for.
    let read = parse_sequence_from_header(data, &mut end, header, ctx, |data, pos, end, ctx| {
        let item = read_item(data, pos, end, ctx)?;
        if !is_regions {
            first.get_or_insert(item);
        } else if regions.len() < MAX_REGIONS {
            regions.extend(region_of(&item));
        }
        Ok(())
    });
    let count = match read {
        Ok(items) => items.len(),
        Err(error) => {
            let name = match is_regions {
                true => "SequenceOfUltrasoundRegions",
                false => "RadiopharmaceuticalInformationSequence",
            };
            fields.warnings.push(optional_warning(name, &error));
            return false;
        }
    };
    *pos = end;
    if is_regions {
        fields.details.regions = regions;
        return true;
    }
    let pet = &mut fields.details.pet;
    pet.doses = count;
    if let Some(item) = first {
        pet.dose_bq = number_of(&item, TAG_RADIONUCLIDE_TOTAL_DOSE);
        pet.half_life_s = number_of(&item, TAG_RADIONUCLIDE_HALF_LIFE);
        pet.start_time = text_of(&item, TAG_RADIOPHARMACEUTICAL_START_TIME);
        pet.start_date_time = text_of(&item, TAG_RADIOPHARMACEUTICAL_START_DATE_TIME);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::super::pixel_data::parse_dataset;
    use super::*;

    fn element(tag: Tag, vr: &[u8; 2], value: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(tag.0.to_le_bytes());
        out.extend(tag.1.to_le_bytes());
        out.extend(vr);
        if vr == b"SQ" {
            out.extend([0, 0]);
            out.extend((value.len() as u32).to_le_bytes());
        } else {
            out.extend((value.len() as u16).to_le_bytes());
        }
        out.extend(value);
        out
    }

    fn item(elements: &[Vec<u8>]) -> Vec<u8> {
        let value = elements.concat();
        let mut out = vec![0xFE, 0xFF, 0x00, 0xE0];
        out.extend((value.len() as u32).to_le_bytes());
        out.extend(value);
        out
    }

    fn read(data: &[u8]) -> RawFields {
        parse_dataset(data, 0, false, ByteOrder::Little).expect("data set")
    }

    #[test]
    fn regions_of_an_ultrasound_give_the_size_of_their_pixels() {
        let region = |units: u16, format: u16| {
            item(&[
                element(TAG_REGION_SPATIAL_FORMAT, b"US", &format.to_le_bytes()),
                element(TAG_REGION_MIN_X, b"UL", &10u32.to_le_bytes()),
                element(TAG_REGION_MIN_Y, b"UL", &20u32.to_le_bytes()),
                element(TAG_REGION_MAX_X, b"UL", &110u32.to_le_bytes()),
                element(TAG_REGION_MAX_Y, b"UL", &220u32.to_le_bytes()),
                element(TAG_REGION_UNITS_X, b"US", &units.to_le_bytes()),
                element(TAG_REGION_UNITS_Y, b"US", &3u16.to_le_bytes()),
                element(TAG_REGION_DELTA_X, b"FD", &0.02f64.to_le_bytes()),
                element(TAG_REGION_DELTA_Y, b"FD", &(-0.04f64).to_le_bytes()),
            ])
        };
        let items = [region(3, 1), region(4, 3)].concat();
        let regions = read(&element(TAG_ULTRASOUND_REGIONS, b"SQ", &items))
            .details
            .regions;
        let bounds = [10, 20, 110, 220];
        let expected = [(true, Some([0.4, 0.2])), (false, None)];
        assert_eq!(regions.len(), 2);
        for (region, (is_tissue, pixel_mm)) in regions.iter().zip(expected) {
            assert_eq!(region.bounds, bounds);
            assert_eq!(region.is_tissue, is_tissue);
            assert_eq!(region.pixel_mm, pixel_mm);
        }
    }

    #[test]
    fn only_so_many_regions_are_kept() {
        let corner = |tag| element(tag, b"UL", &1u32.to_le_bytes());
        let region = item(&[
            corner(TAG_REGION_MIN_X),
            corner(TAG_REGION_MIN_Y),
            corner(TAG_REGION_MAX_X),
            corner(TAG_REGION_MAX_Y),
        ]);
        let fields = read(&element(TAG_ULTRASOUND_REGIONS, b"SQ", &region.repeat(500)));
        assert_eq!(fields.details.regions.len(), MAX_REGIONS);
    }

    /// An image does not stop opening for what it says besides.
    #[test]
    fn what_is_not_understood_is_left_out() {
        let broken = [
            element(TAG_STUDY_DATE, b"DA", &[0xFF, 0xFE]),
            element(TAG_PATIENT_WEIGHT, b"DS", b"heavy "),
            element(TAG_ULTRASOUND_REGIONS, b"OB", b"").to_vec(),
        ];
        // `OB` has a long header.
        let long = [&broken[2][..6], &[0, 0, 4, 0, 0, 0, 1, 2, 3, 4]].concat();
        let data = [broken[0].clone(), broken[1].clone(), long].concat();
        let fields = read(&data);
        assert_eq!(fields.details, Details::default());
        assert_eq!(fields.warnings.into_vec().len(), 2);
    }

    #[test]
    fn a_broken_sequence_without_vr_is_skipped() {
        let mut data = Vec::new();
        data.extend(TAG_RADIOPHARMACEUTICAL_SEQUENCE.0.to_le_bytes());
        data.extend(TAG_RADIOPHARMACEUTICAL_SEQUENCE.1.to_le_bytes());
        data.extend(6u32.to_le_bytes());
        data.extend(b"abcdef");
        let fields = parse_dataset(&data, 0, true, ByteOrder::Little).expect("data set");
        assert_eq!(fields.details, Details::default());
        assert_eq!(fields.warnings.into_vec().len(), 1);
    }
}
