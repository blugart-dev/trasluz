use super::charset::CharacterSet;
use super::primitives::*;
use super::reduce::{Keep, readable_part};
use super::sequences::skip_value_after_header;
use super::tags::*;
use super::types::TransferSyntax;

#[derive(Debug, Clone, Default)]
pub(crate) struct DicomSummary {
    pub(crate) series_uid: Option<String>,
    pub(crate) study_uid: Option<String>,
    pub(crate) modality: Option<String>,
    pub(crate) image_type: Vec<String>,
    pub(crate) transfer_syntax_uid: Option<String>,
    pub(crate) patient_name: Option<String>,
    pub(crate) patient_id: Option<String>,
    pub(crate) patient_birth_date: Option<String>,
    pub(crate) accession_number: Option<String>,
    pub(crate) instance_number: Option<i32>,
}

fn decode_optional_text(value: &[u8]) -> Option<String> {
    decode_text(value).ok().filter(|text| !text.is_empty())
}

fn decode_image_type(value: &[u8]) -> Vec<String> {
    decode_text(value)
        .map(|text| {
            text.split('\\')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .take(MAX_TEXT_VALUES)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn scan_dataset(
    data: &[u8],
    start: usize,
    implicit: bool,
    order: ByteOrder,
    out: &mut DicomSummary,
) {
    let mut character_set = CharacterSet::default();
    let mut pos = start;
    let bound = data.len();
    while pos < bound {
        let header = match read_header(data, &mut pos, bound, !implicit, order) {
            Ok(header) => header,
            Err(_) => return,
        };
        if header.tag.0 == 0xFFFE {
            return;
        }
        if header.length == UNDEFINED_LENGTH {
            if skip_value_after_header(data, &mut pos, bound, implicit, 1, &header).is_err() {
                return;
            }
            continue;
        }
        let Ok(len) = usize::try_from(header.length) else {
            return;
        };
        let Some(value_end) = pos.checked_add(len) else {
            return;
        };
        if value_end > bound {
            return;
        }
        // An identifier or a name that long cannot be one.
        let value = &data[pos..value_end];
        let value = if len > LONGEST_NAME { &[] } else { value };
        let text = |value| Some(character_set.decode(value)).filter(|text| !text.is_empty());
        match header.tag {
            TAG_SPECIFIC_CHARACTER_SET => character_set = CharacterSet::from_value(value),
            TAG_SERIES_UID => out.series_uid = decode_optional_text(value),
            TAG_STUDY_UID => out.study_uid = decode_optional_text(value),
            TAG_MODALITY => out.modality = decode_optional_text(value),
            TAG_INSTANCE_NUMBER => {
                out.instance_number =
                    decode_optional_text(value).and_then(|text| text.parse().ok());
            }
            TAG_IMAGE_TYPE => out.image_type = decode_image_type(value),
            TAG_PATIENT_NAME => out.patient_name = text(value),
            TAG_PATIENT_ID => out.patient_id = text(value),
            TAG_PATIENT_BIRTH_DATE => out.patient_birth_date = decode_optional_text(value),
            TAG_ACCESSION_NUMBER => out.accession_number = text(value),
            _ => {}
        }
        // skip nested sequences / values using the validated bounds
        pos = value_end;
        if !implicit && header.vr == Some(*b"SQ") {
            // A defined-length sequence has already been advanced over.
            continue;
        }
    }
}

/// Best-effort read of top-level reporting tags from a Part 10 file. Never
/// returns or logs patient identity values.
pub(crate) fn scan_dicom_summary(data: &[u8]) -> Option<DicomSummary> {
    if data.len() < 132 || data.get(128..132) != Some(b"DICM") {
        return None;
    }
    let mut pos = 132usize;
    let transfer_syntax_uid = parse_transfer_syntax_uid(data, &mut pos).ok();
    let ts_uid = transfer_syntax_uid.clone();
    let syntax = transfer_syntax_uid
        .as_deref()
        .and_then(|uid| TransferSyntax::from_uid(uid).ok())
        .unwrap_or(TransferSyntax::ExplicitVrLittleEndian);
    let implicit = syntax == TransferSyntax::ImplicitVrLittleEndian;
    let order = syntax.byte_order();
    let mut summary = DicomSummary {
        transfer_syntax_uid: ts_uid,
        ..DicomSummary::default()
    };
    if syntax.is_deflated() {
        let Ok(budget) = configured_decode_memory_budget() else {
            return Some(summary);
        };
        let elements = readable_part(&data[pos..], budget, Keep::Image);
        scan_dataset(&elements, 0, false, ByteOrder::Little, &mut summary);
        return Some(summary);
    }
    scan_dataset(data, pos, implicit, order, &mut summary);
    Some(summary)
}
