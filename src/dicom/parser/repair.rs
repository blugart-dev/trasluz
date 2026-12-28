//! Files that do not follow the standard but that other programs read.
//!
//! Only for the study doctor: it must not call such a file damaged. The rest
//! of Trasluz stays strict, as a wrong guess there would give wrong values.

use super::api::{parse_part10_fields, part10_syntax};
use super::primitives::{configured_decode_memory_budget, is_valid_vr};
use super::tags::ByteOrder;
use super::types::{PixelDataRaw, RawFields, TransferSyntax};

/// In the order in which they are told.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Irregularity {
    NoFileHeader,
    /// Without the kind of each value, although its header says it has them.
    ImplicitUnsaid,
    NoModality,
    NoSeries,
    WrongHighBit,
    ZeroSpacing,
    ExtraPixelBytes,
}

/// More bytes than this after the last pixel are not mere padding.
const MAX_EXTRA_BYTES: usize = 64 * 1024;

/// Fills in or corrects what does not change how the pixels look.
pub(super) fn repair(fields: &mut RawFields, syntax: TransferSyntax) -> Vec<Irregularity> {
    let mut found = Vec::new();
    let is_missing = |text: &Option<String>| text.as_deref().is_none_or(str::is_empty);
    if is_missing(&fields.modality) {
        fields.modality = Some("OT".to_string());
        found.push(Irregularity::NoModality);
    }
    if is_missing(&fields.series_uid) {
        // The same for all such files of a study, and only of that study.
        let study = fields.study_uid.as_deref().unwrap_or("0");
        fields.series_uid = Some(format!("{study}.0"));
        found.push(Irregularity::NoSeries);
    }
    if let (Some(allocated), Some(high)) = (fields.bits_allocated, fields.high_bit)
        && let Some(last) = fields.bits_stored.unwrap_or(allocated).checked_sub(1)
        && high != last
        && high < allocated
    {
        if syntax.is_compressed() {
            // The codec says which bits it holds.
            fields.high_bit = Some(last);
        } else {
            // Whichever of the two is wrong, no bit is left out.
            fields.high_bit = Some(high.max(last));
            fields.bits_stored = Some(high.max(last) + 1);
        }
        found.push(Irregularity::WrongHighBit);
    }
    let groups = fields
        .shared_functional_groups
        .iter_mut()
        .chain(&mut fields.per_frame_functional_groups)
        .map(|group| &mut group.pixel_spacing);
    let mut zero_spacing = false;
    for spacing in groups.chain([&mut fields.pixel_spacing]) {
        if spacing.is_some_and(|mm| mm[0] <= 0.0 || mm[1] <= 0.0) {
            *spacing = None;
            zero_spacing = true;
        }
    }
    if zero_spacing {
        found.push(Irregularity::ZeroSpacing);
    }
    let frame_bytes = [
        fields.rows,
        fields.cols,
        Some(fields.samples_per_pixel.unwrap_or(1)),
        fields.bits_allocated.map(|bits| usize::from(bits / 8)),
    ]
    .into_iter()
    .try_fold(1usize, |product, factor| product.checked_mul(factor?));
    let subsampled = fields
        .photometric_interpretation
        .as_deref()
        .is_some_and(|name| name.contains("422"));
    let frames = fields.number_of_frames.unwrap_or(1);
    if let Some(PixelDataRaw::Defined { len, .. }) = &mut fields.pixel_data
        && let Some(frame_bytes) = frame_bytes.filter(|_| !subsampled)
        && let Some(expected) = frame_bytes.checked_mul(frames)
        // One byte more is how odd lengths are written.
        && *len > expected.next_multiple_of(2)
        && *len - expected < frame_bytes.min(MAX_EXTRA_BYTES)
    {
        *len = expected;
        found.push(Irregularity::ExtraPixelBytes);
    }
    found
}

/// What is wrong in a file that only opens once repaired.
pub(crate) fn irregularities(data: &[u8]) -> Vec<Irregularity> {
    configured_decode_memory_budget()
        .and_then(|budget| parse_part10_fields(data, budget, true))
        .map(|mut parsed| {
            let mut found = repair(&mut parsed.fields, parsed.transfer_syntax);
            if part10_syntax(data).is_ok_and(|(said, at)| is_implicit_unsaid(said, &data[at..])) {
                found.insert(0, Irregularity::ImplicitUnsaid);
            }
            found
        })
        .unwrap_or_default()
}

/// Whether the data set that starts like this has implicit VR and its header
/// `said` that it has not. The bytes of its first element tell them apart.
pub(super) fn is_implicit_unsaid(said: TransferSyntax, start: &[u8]) -> bool {
    said != TransferSyntax::ImplicitVrLittleEndian
        && said.byte_order() == ByteOrder::Little
        && !said.is_deflated()
        && headerless_syntax(start) == Some(TransferSyntax::ImplicitVrLittleEndian)
}

/// The transfer syntax of a file that starts with the data set itself, as old
/// programs wrote them.
pub(super) fn headerless_syntax(data: &[u8]) -> Option<TransferSyntax> {
    let start: [u8; 8] = *data.first_chunk()?;
    let explicit = is_valid_vr(&[start[4], start[5]]);
    let (syntax, order) = match (start[0], start[1], explicit) {
        (8, 0, true) => (TransferSyntax::ExplicitVrLittleEndian, ByteOrder::Little),
        (8, 0, false) => (TransferSyntax::ImplicitVrLittleEndian, ByteOrder::Little),
        (0, 8, true) => (TransferSyntax::ExplicitVrBigEndian, ByteOrder::Big),
        _ => return None,
    };
    let element = order.u16([start[2], start[3]]);
    let length = if explicit {
        u32::from(order.u16([start[6], start[7]]))
    } else {
        order.u32([start[4], start[5], start[6], start[7]])
    };
    // Group length, character set, image type, dates, UID, modality...
    (element <= 0x0070 && length <= 256).then_some(syntax)
}

pub(crate) fn starts_with_data_set(prefix: &[u8]) -> bool {
    headerless_syntax(prefix).is_some()
}

/// The file with a header, if it lacks one but holds a data set.
pub(crate) fn with_file_header(data: Vec<u8>) -> Vec<u8> {
    /// The rest of the file stays aligned with the sectors of any disc.
    const HEADER_LEN: usize = 4096;
    let has_header = data.get(128..132) == Some(b"DICM");
    let Some(syntax) = headerless_syntax(&data).filter(|_| !has_header) else {
        return data;
    };
    let uid = syntax.uid().as_bytes();
    let uid_len = uid.len().next_multiple_of(2);
    let mut header = vec![0u8; 128];
    header.extend(b"DICM\x02\x00\x10\x00UI");
    header.extend((uid_len as u16).to_le_bytes());
    header.extend(uid);
    header.resize(128 + 4 + 8 + uid_len, 0);
    // Private information, only to fill.
    header.extend(b"\x02\x00\x02\x01OB\x00\x00");
    let filling = HEADER_LEN - header.len() - 4;
    header.extend((filling as u32).to_le_bytes());
    header.resize(HEADER_LEN, b' ');
    header.extend(data);
    header
}
