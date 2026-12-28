use super::charset::CharacterSet;
use super::metadata::{INDEX_SOP_CLASS, is_known_non_image_sop_class};
use super::primitives::*;
use super::reduce::{Keep, readable_part};
use super::repair::is_implicit_unsaid;
use super::sequences::skip_value_after_header;
use super::tags::*;
use super::types::TransferSyntax;

#[derive(Debug, Clone, Default)]
pub(crate) struct DicomSummary {
    /// What kind of file it says it is.
    pub(crate) sop_class_uid: Option<String>,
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

impl DicomSummary {
    /// Longer texts than this are neither identifiers nor names as the
    /// standard has them.
    const USUAL_LENGTH: usize = 64;

    fn texts(&mut self) -> [&mut Option<String>; 9] {
        [
            &mut self.sop_class_uid,
            &mut self.series_uid,
            &mut self.study_uid,
            &mut self.modality,
            &mut self.transfer_syntax_uid,
            &mut self.patient_name,
            &mut self.patient_id,
            &mut self.patient_birth_date,
            &mut self.accession_number,
        ]
    }

    /// Whether it is an index of a disc, whatever its name is.
    pub(crate) fn is_index(&self) -> bool {
        self.sop_class_uid.as_deref() == Some(INDEX_SOP_CLASS)
    }

    /// Whether it says that it is not an image: a report, annotations…
    pub(crate) fn is_other_object(&self) -> bool {
        let class = self.sop_class_uid.as_deref();
        class.is_some_and(is_known_non_image_sop_class)
    }

    /// Memory that its texts take.
    pub(crate) fn memory(&mut self) -> usize {
        let list = self.image_type.iter().map(|text| {
            // Each has a place of its own, of at least some 32 bytes.
            size_of::<String>() + text.len().max(32)
        });
        let list: usize = list.sum();
        let texts = self.texts().into_iter().flatten();
        list + texts.map(|text| text.len()).sum::<usize>()
    }

    /// Forgets the texts that are longer than they should be.
    pub(crate) fn drop_long_texts(&mut self) {
        self.image_type = Vec::new();
        for text in self.texts() {
            text.take_if(|text| text.len() > Self::USUAL_LENGTH);
        }
    }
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
            TAG_SOP_CLASS_UID => out.sop_class_uid = decode_optional_text(value),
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

/// The kind of file that its header says, from `pos`.
fn class_in_header(data: &[u8], mut pos: usize) -> Option<String> {
    while data.get(pos..)?.starts_with(&[2, 0]) {
        let header = read_header(data, &mut pos, data.len(), true, ByteOrder::Little).ok()?;
        let end = pos.checked_add(usize::try_from(header.length).ok()?)?;
        let value = data.get(pos..end)?;
        if header.tag == TAG_META_SOP_CLASS_UID {
            return decode_optional_text(value);
        }
        pos = end;
    }
    None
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
    let implicit = syntax == TransferSyntax::ImplicitVrLittleEndian
        || is_implicit_unsaid(syntax, &data[pos..]);
    let order = syntax.byte_order();
    let mut summary = DicomSummary {
        transfer_syntax_uid: ts_uid,
        sop_class_uid: class_in_header(data, 132),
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
