mod common;

use common::j2k::*;
use common::*;
use trasluz::dicom::{TransferSyntax, parse_dicom, parse_dicom_with_memory_limit};

fn spec(rows: u16, cols: u16, bits_allocated: u16, bits_stored: u16) -> ImageSpec {
    let mut spec = ImageSpec::new("1.2.3.900", rows, cols, Vec::new());
    spec.modality = "CT".to_string();
    spec.bits_allocated = bits_allocated;
    spec.bits_stored = Some(bits_stored);
    spec.high_bit = Some(bits_stored - 1);
    spec
}

#[test]
fn jpeg2000_lossless_raw_codestream_parses_with_zero_coefficients() {
    let spec = spec(2, 2, 8, 8);
    let stream = zero_coefficient_codestream(2, 2, 8);
    let file = j2k_dicom_file(&spec, TS_JPEG2000_LOSSLESS, &stream);
    let image = parse_dicom(&file).expect("parse minimal JPEG 2000 lossless");
    assert_eq!(image.transfer_syntax, TransferSyntax::Jpeg2000Lossless);
    assert_eq!(image.frames.len(), 1);
    assert_eq!(image.frames[0].samples, vec![128, 128, 128, 128]);
}

#[test]
fn jpeg2000_lossless_jp2_wrapper_parses_with_zero_coefficients() {
    let spec = spec(2, 2, 8, 8);
    let stream = zero_coefficient_codestream(2, 2, 8);
    let jp2 = jp2_wrap(&stream, 2, 2, 1, 7, false, 17);
    let file = j2k_dicom_file(&spec, TS_JPEG2000_LOSSLESS, &jp2);
    let image = parse_dicom(&file).expect("parse minimal JP2");
    assert_eq!(image.frames[0].samples, vec![128, 128, 128, 128]);
}

#[test]
fn a_last_tile_part_without_its_length_may_have_padding_after_it() {
    let spec = spec(2, 2, 8, 8);
    let mut stream = zero_coefficient_codestream(2, 2, 8);
    let marker = |two: &[u8]| two == [0xFF, 0x90];
    let sot = stream.windows(2).position(marker).expect("SOT");
    stream[sot + 6..sot + 10].fill(0); // Psot
    let decode = |stream: &[u8]| parse_dicom(&j2k_dicom_file(&spec, TS_JPEG2000_LOSSLESS, stream));
    for padding in 0..2 {
        let padded = [&stream[..], &[0][..padding]].concat();
        let image = decode(&padded).expect("Psot=0 reaches the end");
        assert_eq!(image.frames[0].samples, vec![128, 128, 128, 128]);
    }
    assert!(decode(&stream[..stream.len() - 2]).is_err());
}

#[test]
fn malformed_jpeg2000_streams_are_rejected_without_panics() {
    let spec = spec(2, 2, 8, 8);
    let stream = zero_coefficient_codestream(2, 2, 8);
    for length in 0..stream.len() {
        let file = j2k_dicom_file(&spec, TS_JPEG2000_LOSSLESS, &stream[..length]);
        assert!(
            parse_dicom(&file).is_err(),
            "truncated stream of length {length} must be rejected"
        );
    }
    for index in 0..stream.len() {
        let mut corrupted = stream.clone();
        corrupted[index] ^= 0x5A;
        let file = j2k_dicom_file(&spec, TS_JPEG2000_LOSSLESS, &corrupted);
        let _ = parse_dicom(&file);
    }
}

#[test]
fn oversized_jpeg2000_coordinates_and_memory_requests_are_refused() {
    let spec = spec(2, 2, 8, 8);
    let mut stream = zero_coefficient_codestream(2, 2, 8);
    let huge = 1u32 << 29;
    stream[16..20].copy_from_slice(&huge.to_be_bytes()); // XOsiz
    stream[8..12].copy_from_slice(&(huge + 2).to_be_bytes()); // Xsiz
    stream[32..36].copy_from_slice(&huge.to_be_bytes()); // XTOsiz
    let file = j2k_dicom_file(&spec, TS_JPEG2000_LOSSLESS, &stream);
    let err = parse_dicom(&file).expect_err("huge JPEG 2000 coordinates must be refused");
    assert!(
        matches!(err, trasluz::error::Error::Unsupported(_)),
        "error: {err:?}"
    );

    let mut large = spec;
    large.rows = 4096;
    large.cols = 4096;
    large.bits_allocated = 16;
    large.bits_stored = Some(16);
    large.high_bit = Some(15);
    let stream = zero_coefficient_codestream(2, 2, 8);
    let file = j2k_dicom_file(&large, TS_JPEG2000_LOSSLESS, &stream);
    let err = parse_dicom_with_memory_limit(&file, 1 << 20)
        .expect_err("large JPEG 2000 image must respect memory budget");
    assert!(
        err.to_string().to_lowercase().contains("memory")
            || err.to_string().to_lowercase().contains("budget"),
        "error: {err}"
    );
}
