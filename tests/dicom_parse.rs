mod common;

use common::*;
use voxel::dicom::{TransferSyntax, parse_dicom};
use voxel::error::Error;

#[test]
fn explicit_le_parses_metadata_and_pixels() {
    let mut spec = ImageSpec::new(
        "1.2.826.0.1.3680043.8.498.1",
        2,
        3,
        vec![1, 200, 3000, 40000, 65535, 17],
    );
    spec.modality = "MR".to_string();
    spec.spacing = [0.5, 0.25];
    spec.ipp = [1.0, 2.0, 3.5];
    spec.slope = 2.0;
    spec.intercept = -1024.0;
    spec.instance_number = 7;

    let image = parse_dicom(&image_bytes(&spec)).expect("parse explicit file");

    assert_eq!(
        image.transfer_syntax,
        TransferSyntax::ExplicitVrLittleEndian
    );
    assert_eq!(image.series_uid, "1.2.826.0.1.3680043.8.498.1");
    assert_eq!(image.modality, "MR");
    assert_eq!(image.rows, 2);
    assert_eq!(image.cols, 3);
    assert_eq!(image.pixel_spacing_mm, [0.5, 0.25]);
    assert_eq!(image.image_position, [1.0, 2.0, 3.5]);
    assert_eq!(image.image_orientation, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    assert_eq!(image.rescale_slope, 2.0);
    assert_eq!(image.rescale_intercept, -1024.0);
    assert_eq!(image.instance_number, Some(7));
    assert_eq!(image.frames.len(), 1);
    assert_eq!(
        image.frames[0].samples,
        vec![1, 200, 3000, 40000, 65535, 17]
    );
}

#[test]
fn rejects_missing_dicm_magic() {
    let spec = ImageSpec::new("1.2.3", 1, 1, vec![1]);
    let mut bytes = image_bytes(&spec);
    bytes[128..132].copy_from_slice(b"NOPE");

    let err = parse_dicom(&bytes).expect_err("must reject missing DICM magic");
    assert!(matches!(err, Error::Parse(_)));
    assert!(err.to_string().to_lowercase().contains("dicm"));
}

#[test]
fn rejects_unsupported_transfer_syntax() {
    let mut bytes = file_meta(TS_JPEG_BASELINE);
    bytes.extend_from_slice(&image_dataset_bytes(&ImageSpec::new(
        "1.2.3",
        1,
        1,
        vec![1],
    )));

    let err = parse_dicom(&bytes).expect_err("must reject unsupported transfer syntax");
    assert!(matches!(err, Error::Unsupported(_)));
    let message = err.to_string();
    assert!(message.contains(TS_JPEG_BASELINE), "message: {message}");
    assert!(
        message.to_lowercase().contains("transfer syntax"),
        "message: {message}"
    );
}

#[test]
fn implicit_le_parses_metadata_and_pixels() {
    let mut spec = ImageSpec::new("1.2.826.0.1.3680043.8.498.2", 2, 2, vec![0, 7, 255, 4096]);
    spec.syntax = TestSyntax::Implicit;
    spec.spacing = [0.75, 0.5];
    spec.ipp = [-3.0, 4.0, 5.0];
    spec.slope = 0.5;
    spec.intercept = -100.0;
    spec.slice_spacing_hint = Some(2.5);
    spec.slice_thickness = Some(2.0);

    let image = parse_dicom(&image_bytes(&spec)).expect("parse implicit file");

    assert_eq!(
        image.transfer_syntax,
        TransferSyntax::ImplicitVrLittleEndian
    );
    assert_eq!(image.series_uid, "1.2.826.0.1.3680043.8.498.2");
    assert_eq!(image.rows, 2);
    assert_eq!(image.cols, 2);
    assert_eq!(image.pixel_spacing_mm, [0.75, 0.5]);
    assert_eq!(image.image_position, [-3.0, 4.0, 5.0]);
    assert_eq!(image.rescale_slope, 0.5);
    assert_eq!(image.rescale_intercept, -100.0);
    assert_eq!(image.spacing_between_slices_mm, Some(2.5));
    assert_eq!(image.slice_thickness_mm, Some(2.0));
    assert_eq!(image.frames[0].samples, vec![0, 7, 255, 4096]);
}

#[test]
fn signed_and_sub_bitsamples_sign_extend() {
    let mut spec = ImageSpec::new(
        "1.2.826.0.1.3680043.8.498.3",
        2,
        3,
        vec![-2048, -1, 0, 1, 2047, 100],
    );
    spec.bits_allocated = 16;
    spec.bits_stored = Some(12);
    spec.high_bit = Some(11);
    spec.pixel_representation = 1;

    let image = parse_dicom(&image_bytes(&spec)).expect("parse signed 12-in-16 pixels");
    assert_eq!(image.pixel_representation, 1);
    assert_eq!(image.bits_stored, 12);
    assert_eq!(image.high_bit, 11);
    assert_eq!(image.frames[0].samples, vec![-2048, -1, 0, 1, 2047, 100]);
}

#[test]
fn eight_bit_pixels_parse_signed_and_unsigned() {
    let mut unsigned = ImageSpec::new("1.2.3.4", 1, 3, vec![0, 128, 255]);
    unsigned.bits_allocated = 8;
    let image = parse_dicom(&image_bytes(&unsigned)).expect("parse unsigned 8-bit");
    assert_eq!(image.bits_allocated, 8);
    assert_eq!(image.frames[0].samples, vec![0, 128, 255]);

    let mut signed = ImageSpec::new("1.2.3.5", 1, 4, vec![-128, -1, 0, 127]);
    signed.bits_allocated = 8;
    signed.pixel_representation = 1;
    let image = parse_dicom(&image_bytes(&signed)).expect("parse signed 8-bit");
    assert_eq!(image.frames[0].samples, vec![-128, -1, 0, 127]);
}

#[test]
fn truncated_prefixes_never_panic() {
    let spec = ImageSpec::new("1.2.3.6", 2, 2, vec![10, 20, 30, 40]);
    let bytes = image_bytes(&spec);
    for cut in 0..bytes.len() {
        assert!(
            parse_dicom(&bytes[..cut]).is_err(),
            "prefix of length {cut} must be rejected"
        );
    }
    parse_dicom(&bytes).expect("full file parses");
}

#[test]
fn rejects_bad_pixel_length() {
    let spec = ImageSpec::new("1.2.3.7", 2, 2, vec![10, 20, 30, 40]);
    let mut bytes = image_bytes(&spec);
    let marker = [0xE0, 0x7F, 0x10, 0x00, b'O', b'W'];
    let header = bytes
        .windows(marker.len())
        .position(|window| window == marker)
        .expect("PixelData header present");
    let shortened = 6u32;
    bytes[header + 8..header + 12].copy_from_slice(&shortened.to_le_bytes());
    bytes.truncate(header + 12 + shortened as usize);
    let err = parse_dicom(&bytes).expect_err("short PixelData must fail");
    assert!(matches!(err, Error::Parse(_)));
    assert!(err.to_string().contains("PixelData"), "message: {err}");
}

#[test]
fn rejects_color_samples() {
    let spec = ImageSpec::new("1.2.3.8", 1, 1, vec![7]);
    let mut bytes = image_bytes(&spec);
    let pattern = [0x28, 0x00, 0x02, 0x00, b'U', b'S', 0x02, 0x00, 0x01, 0x00];
    let index = bytes
        .windows(pattern.len())
        .position(|window| window == pattern)
        .expect("SamplesPerPixel element present");
    bytes[index + 8] = 3;
    let err = parse_dicom(&bytes).expect_err("color samples must be rejected");
    assert!(matches!(err, Error::Unsupported(_)));
    assert!(
        err.to_string().to_lowercase().contains("grayscale")
            && err.to_string().contains("SamplesPerPixel")
            && err.to_string().to_lowercase().contains("color"),
        "message: {err}"
    );
}

#[test]
fn random_bytes_never_panic() {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as u8
    };
    for length in 0..600usize {
        let data: Vec<u8> = (0..length).map(|_| next()).collect();
        let result = std::panic::catch_unwind(|| parse_dicom(&data));
        assert!(result.is_ok(), "parser panicked on {length} random bytes");
    }
}

#[test]
fn rejects_excessive_number_of_frames() {
    let mut spec = ImageSpec::new("1.2.3.9", 1, 1, vec![0; 70_000]);
    spec.number_of_frames = Some(70_000);
    let err = match parse_dicom(&image_bytes(&spec)) {
        Err(err) => err,
        Ok(_) => panic!("excess frames must be rejected"),
    };
    assert!(matches!(err, Error::Parse(_)));
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("frame"),
        "message should mention NumberOfFrames: {err}"
    );
}

#[test]
fn rejects_oversized_declared_pixel_count_without_allocating() {
    let mut spec = ImageSpec::new("1.2.3.10", 65_535, 65_535, Vec::new());
    spec.syntax = TestSyntax::Explicit;
    let mut bytes = file_meta(TS_EXPLICIT_LE);
    bytes.extend_from_slice(&metadata_dataset_bytes(&spec));
    bytes.extend_from_slice(&explicit_elem(TAG_PIXEL_DATA, "OW", &[0, 0]));
    let err = parse_dicom(&bytes).expect_err("oversized image must be rejected");
    assert!(matches!(err, Error::Parse(_)));
    assert!(
        err.to_string().to_lowercase().contains("limit"),
        "message: {err}"
    );
}

#[test]
fn rejects_nonstandard_vr_for_series_instance_uid() {
    let spec = ImageSpec::new("1.2.3.11", 1, 1, vec![1]);
    let mut bytes = image_bytes(&spec);
    let pattern = [0x20, 0x00, 0x0E, 0x00, b'U', b'I'];
    let index = bytes
        .windows(pattern.len())
        .position(|window| window == pattern)
        .expect("SeriesInstanceUID element present");
    bytes[index + 4] = b'L';
    bytes[index + 5] = b'O';

    let err = parse_dicom(&bytes).expect_err("LO is not the standard VR for SeriesInstanceUID");
    assert!(matches!(err, Error::Parse(_)));
    let message = err.to_string();
    assert!(
        message.contains("unexpected VR LO") && message.contains("0020,000E"),
        "message: {message}"
    );
}
