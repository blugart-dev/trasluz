mod common;

use common::*;
use trasluz::dicom::{TransferSyntax, parse_dicom};
use trasluz::error::Error;

fn standard_spec(samples: Vec<i32>) -> ImageSpec {
    ImageSpec::new("1.2.826.0.1.3680043.8.498.100", 2, 2, samples)
}

#[test]
fn explicit_defined_and_undefined_sequences_are_skipped_correctly() {
    let nested_payload = explicit_elem((0x0008, 0x1150), "UI", b"1.2.840.10008.5.1.4.1.1.2");
    let inner_undefined =
        sequence_explicit((0x0008, 0x1140), &[item_undefined(&nested_payload)], true);

    let defined = sequence_explicit(
        (0x0008, 0x1110),
        &[
            item_defined(&explicit_elem((0x0008, 0x1150), "UI", b"1.2.3")),
            item_defined(&[]),
        ],
        false,
    );
    let undefined = sequence_explicit(
        (0x0008, 0x1111),
        &[
            item_defined(&inner_undefined),
            item_undefined(&explicit_elem((0x0008, 0x1150), "UI", b"9.8.7")),
        ],
        true,
    );

    let mut spec = standard_spec(vec![1, 2, 3, 4]);
    spec.extra_elements = vec![defined, undefined];
    let image = parse_dicom(&image_bytes(&spec)).expect("parse explicit sequences");
    assert_eq!(
        image.transfer_syntax,
        TransferSyntax::ExplicitVrLittleEndian
    );
    assert_eq!(image.series_uid, "1.2.826.0.1.3680043.8.498.100");
    assert_eq!(image.frames[0].samples, vec![1, 2, 3, 4]);
}

#[test]
fn implicit_undefined_sequence_items_are_skipped() {
    let payload = implicit_elem((0x0008, 0x1150), b"1.2.840.10008.5.1.4.1.1.2");
    let nested = sequence_implicit(
        (0x0008, 0x1140),
        &[item_undefined(&payload), item_defined(&payload)],
        true,
    );
    let sequence = sequence_implicit(
        (0x0008, 0x1110),
        &[
            item_defined(&payload),
            item_undefined(&nested),
            item_defined(&[]),
        ],
        true,
    );

    let mut spec = standard_spec(vec![5, 6, 7, 8]);
    spec.syntax = TestSyntax::Implicit;
    spec.extra_elements = vec![sequence];
    let image = parse_dicom(&image_bytes(&spec)).expect("parse implicit undefined sequence");
    assert_eq!(
        image.transfer_syntax,
        TransferSyntax::ImplicitVrLittleEndian
    );
    assert_eq!(image.frames[0].samples, vec![5, 6, 7, 8]);
}

#[test]
fn defined_length_implicit_sequence_is_opaque() {
    let fake_series_uid = implicit_elem(TAG_SERIES_UID, b"999.999.999");
    let sequence = sequence_implicit((0x0008, 0x1140), &[item_defined(&fake_series_uid)], false);

    let mut spec = standard_spec(vec![9, 10, 11, 12]);
    spec.syntax = TestSyntax::Implicit;
    spec.extra_elements = vec![sequence];
    let image = parse_dicom(&image_bytes(&spec)).expect("skip opaque defined implicit sequence");
    assert_eq!(image.series_uid, "1.2.826.0.1.3680043.8.498.100");
    assert_eq!(image.frames[0].samples, vec![9, 10, 11, 12]);
}

#[test]
fn deep_sequence_nesting_is_rejected() {
    let mut nested = explicit_elem((0x0008, 0x1150), "UI", b"1.2.3");
    for _ in 0..70 {
        nested = sequence_explicit((0x0008, 0x1140), &[item_undefined(&nested)], true);
    }
    let mut spec = standard_spec(vec![1, 2, 3, 4]);
    spec.extra_elements = vec![nested];
    let err = parse_dicom(&image_bytes(&spec)).expect_err("deeply nested sequence must fail");
    assert!(matches!(err, Error::Parse(_)));
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("depth") || message.contains("nest"),
        "message: {err}"
    );
}

#[test]
fn unterminated_sequences_error() {
    let payload = explicit_elem((0x0008, 0x1150), "UI", b"1.2.3");

    // Undefined-length sequence with no sequence delimitation item.
    let mut bytes = file_meta(TS_EXPLICIT_LE);
    let mut seq = tag_bytes((0x0008, 0x1110)).to_vec();
    seq.extend_from_slice(b"SQ");
    seq.extend_from_slice(&[0, 0]);
    seq.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    seq.extend_from_slice(&item_defined(&payload));
    bytes.extend_from_slice(&seq);
    assert!(
        parse_dicom(&bytes).is_err(),
        "missing sequence delimiter must fail"
    );

    // Undefined-length item with no item delimitation item.
    let mut bytes = file_meta(TS_EXPLICIT_LE);
    let mut seq = tag_bytes((0x0008, 0x1110)).to_vec();
    seq.extend_from_slice(b"SQ");
    seq.extend_from_slice(&[0, 0]);
    seq.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    seq.extend_from_slice(&tag_bytes(TAG_ITEM));
    seq.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    seq.extend_from_slice(&payload);
    seq.extend_from_slice(&tag_bytes(TAG_SEQ_DELIM));
    seq.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&seq);
    assert!(
        parse_dicom(&bytes).is_err(),
        "missing item delimiter must fail"
    );

    // Defined-length sequence truncated in the middle of an item value.
    let defined = sequence_explicit((0x0008, 0x1110), &[item_defined(&payload)], false);
    let mut bytes = file_meta(TS_EXPLICIT_LE);
    bytes.extend_from_slice(&defined[..defined.len() - 1]);
    assert!(
        parse_dicom(&bytes).is_err(),
        "truncated defined sequence must fail"
    );
}

#[test]
fn sequence_delimiter_inside_defined_sequence_errors() {
    let payload = explicit_elem((0x0008, 0x1150), "UI", b"1.2.3");
    let mut seq = tag_bytes((0x0008, 0x1110)).to_vec();
    seq.extend_from_slice(b"SQ");
    seq.extend_from_slice(&[0, 0]);
    let mut body = item_defined(&payload);
    body.extend_from_slice(&tag_bytes(TAG_SEQ_DELIM));
    body.extend_from_slice(&0u32.to_le_bytes());
    seq.extend_from_slice(&(body.len() as u32).to_le_bytes());
    seq.extend_from_slice(&body);

    let mut bytes = file_meta(TS_EXPLICIT_LE);
    bytes.extend_from_slice(&seq);
    let err = parse_dicom(&bytes).expect_err("delimiter inside defined sequence must fail");
    assert!(matches!(err, Error::Parse(_)));
}

#[test]
fn malformed_item_tags_inside_sequences_error() {
    let mut seq = tag_bytes((0x0008, 0x1110)).to_vec();
    seq.extend_from_slice(b"SQ");
    seq.extend_from_slice(&[0, 0]);
    seq.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    seq.extend_from_slice(&tag_bytes((0x0008, 0x0001))); // not FFFE,E000 item tag
    seq.extend_from_slice(&0u32.to_le_bytes());
    seq.extend_from_slice(&tag_bytes(TAG_SEQ_DELIM));
    seq.extend_from_slice(&0u32.to_le_bytes());

    let mut bytes = file_meta(TS_EXPLICIT_LE);
    bytes.extend_from_slice(&seq);
    assert!(parse_dicom(&bytes).is_err());
}
