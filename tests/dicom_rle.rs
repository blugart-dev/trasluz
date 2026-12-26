mod common;

use common::*;
use trasluz::dicom::{TransferSyntax, parse_dicom};
use trasluz::error::Error;

fn rle_spec(
    series_uid: &str,
    rows: u16,
    cols: u16,
    bits_allocated: u16,
    pixel_representation: u16,
    samples: Vec<i32>,
) -> ImageSpec {
    let mut spec = ImageSpec::new(series_uid, rows, cols, samples);
    spec.bits_allocated = bits_allocated;
    spec.pixel_representation = pixel_representation;
    spec.syntax = TestSyntax::Rle;
    spec
}

fn parse_rle_with_pixel_element(
    spec: &ImageSpec,
    pixel_element: &[u8],
) -> Result<trasluz::dicom::DicomImage, Error> {
    let mut bytes = file_meta(TS_RLE_LOSSLESS);
    bytes.extend_from_slice(&metadata_dataset_bytes(spec));
    bytes.extend_from_slice(pixel_element);
    parse_dicom(&bytes)
}

fn assert_rle_error(label: &str, spec: &ImageSpec, pixel_element: &[u8]) {
    let result = std::panic::catch_unwind(|| parse_rle_with_pixel_element(spec, pixel_element));
    match result {
        Ok(Err(_)) => {}
        Ok(Ok(_)) => panic!("{label}: malformed RLE was accepted"),
        Err(_) => panic!("{label}: parser panicked on malformed RLE"),
    }
}

#[test]
fn rle_8bit_literals_repeats_and_noop() {
    let spec = rle_spec("1.2.3.100", 1, 6, 8, 0, vec![1, 2, 7, 7, 7, 5]);
    // noop, 2 literals (1,2), repeat 3x07, noop, 1 literal (5)
    let encoded_segment = vec![0x80, 0x01, 0x01, 0x02, 0xFE, 0x07, 0x80, 0x00, 0x05];
    let frame = rle_frame_with_encoded_segments(&[encoded_segment]);
    let pixel_element = encapsulated_pixel_data(&[], &[frame]);

    let image = parse_rle_with_pixel_element(&spec, &pixel_element).expect("parse hand-built RLE");
    assert_eq!(image.transfer_syntax, TransferSyntax::RleLossless);
    assert_eq!(image.frames.len(), 1);
    assert_eq!(image.frames[0].samples, vec![1, 2, 7, 7, 7, 5]);
}

#[test]
fn rle_16bit_msb_lsb_signed_and_unsigned() {
    let unsigned = rle_spec(
        "1.2.3.101",
        2,
        2,
        16,
        0,
        vec![0x1234, 0x00FF, 0x8000, 0xFFFF],
    );
    let image = parse_dicom(&image_bytes(&unsigned)).expect("parse unsigned 16-bit RLE");
    assert_eq!(image.transfer_syntax, TransferSyntax::RleLossless);
    assert_eq!(
        image.frames[0].samples,
        vec![0x1234, 0x00FF, 0x8000, 0xFFFF]
    );

    let signed = rle_spec("1.2.3.102", 2, 2, 16, 1, vec![-32768, -1, 0, 32767]);
    let image = parse_dicom(&image_bytes(&signed)).expect("parse signed 16-bit RLE");
    assert_eq!(image.frames[0].samples, vec![-32768, -1, 0, 32767]);

    let mut sub_bits = rle_spec("1.2.3.103", 2, 2, 16, 1, vec![-2048, -1, 0, 2047]);
    sub_bits.bits_stored = Some(12);
    sub_bits.high_bit = Some(11);
    let image = parse_dicom(&image_bytes(&sub_bits)).expect("parse signed 12-in-16 RLE");
    assert_eq!(image.frames[0].samples, vec![-2048, -1, 0, 2047]);
}

#[test]
fn rle_multiframe_with_basic_offset_table() {
    let mut spec = rle_spec(
        "1.2.3.104",
        2,
        3,
        16,
        0,
        vec![1, 2, 3, 4, 5, 6, 100, 200, 300, 400, 500, 600],
    );
    spec.number_of_frames = Some(2);
    let image = parse_dicom(&image_bytes(&spec)).expect("parse multi-frame RLE with BOT");
    assert_eq!(image.number_of_frames, 2);
    assert_eq!(image.frames.len(), 2);
    assert_eq!(image.frames[0].samples, vec![1, 2, 3, 4, 5, 6]);
    assert_eq!(image.frames[1].samples, vec![100, 200, 300, 400, 500, 600]);

    // Empty BOT is allowed when there is exactly one fragment per frame.
    spec.rle_empty_bot = true;
    let image = parse_dicom(&image_bytes(&spec)).expect("parse multi-frame RLE without BOT");
    assert_eq!(image.frames.len(), 2);
    assert_eq!(image.frames[1].samples, vec![100, 200, 300, 400, 500, 600]);
}

#[test]
fn rle_single_frame_empty_bot_multiple_fragments() {
    let spec = rle_spec(
        "1.2.3.105",
        2,
        2,
        16,
        0,
        vec![0x1234, 0x00FF, 0x8000, 0xFFFF],
    );
    let frame = rle_frame_for_spec(&spec, 0);
    assert!(frame.len() > 20);
    let fragments = vec![frame[..17].to_vec(), frame[17..].to_vec()];
    let pixel_element = encapsulated_pixel_data(&[], &fragments);

    let image =
        parse_rle_with_pixel_element(&spec, &pixel_element).expect("parse fragmented RLE frame");
    assert_eq!(
        image.frames[0].samples,
        vec![0x1234, 0x00FF, 0x8000, 0xFFFF]
    );
}

#[test]
fn malformed_rle_is_rejected_without_panic() {
    let base8 = rle_spec("1.2.3.110", 1, 4, 8, 0, vec![1, 2, 3, 4]);
    let base2 = rle_spec("1.2.3.111", 1, 2, 8, 0, vec![1, 2]);
    let base16 = rle_spec("1.2.3.112", 1, 2, 16, 0, vec![1, 2]);

    // Frame shorter than the 64-byte RLE header.
    assert_rle_error(
        "short frame",
        &base2,
        &encapsulated_pixel_data(&[], &[vec![0u8; 10]]),
    );

    // 16-bit data with only one segment in the RLE header.
    let one_segment = rle_frame_with_encoded_segments(&[vec![0x01, 0x00, 0x01]]);
    assert_rle_error(
        "wrong segment count",
        &base16,
        &encapsulated_pixel_data(&[], &[one_segment]),
    );

    // Two segments where the second segment offset points backwards.
    let good16 = rle_frame_for_spec(&base16, 0);
    let mut backwards = good16.clone();
    let seg0_offset = 64u32;
    let seg1_offset = u32::from_le_bytes(backwards[8..12].try_into().unwrap());
    backwards[4..8].copy_from_slice(&(seg1_offset + 1).to_le_bytes());
    backwards[8..12].copy_from_slice(&seg0_offset.to_le_bytes());
    assert_rle_error(
        "non-ascending offsets",
        &base16,
        &encapsulated_pixel_data(&[], &[backwards]),
    );

    // Segment offset outside frame bounds.
    let mut out_of_bounds = good16.clone();
    out_of_bounds[4..8].copy_from_slice(&10_000u32.to_le_bytes());
    assert_rle_error(
        "offset outside frame",
        &base16,
        &encapsulated_pixel_data(&[], &[out_of_bounds]),
    );

    // Header claims 16 segments (> 15 max).
    let mut too_many_segments = good16.clone();
    too_many_segments[0..4].copy_from_slice(&16u32.to_le_bytes());
    assert_rle_error(
        "too many segments",
        &base16,
        &encapsulated_pixel_data(&[], &[too_many_segments]),
    );

    // PackBits literal run overruns expected output (expects 2 samples, decodes 3).
    let overrun = rle_frame_with_encoded_segments(&[vec![0x02, 1, 2, 3]]);
    assert_rle_error(
        "packbits overrun",
        &base2,
        &encapsulated_pixel_data(&[], &[overrun]),
    );

    // PackBits repeat overruns expected output (repeat 3 times, expects 2).
    let repeat_overrun = rle_frame_with_encoded_segments(&[vec![0xFE, 0x07]]);
    assert_rle_error(
        "packbits repeat overrun",
        &base2,
        &encapsulated_pixel_data(&[], &[repeat_overrun]),
    );

    // PackBits stream ends before filling the expected output (underrun).
    let underrun = rle_frame_with_encoded_segments(&[vec![0x00, 1]]);
    assert_rle_error(
        "packbits underrun",
        &base2,
        &encapsulated_pixel_data(&[], &[underrun]),
    );

    // Literal run claims more input bytes than the segment contains.
    let truncated_literal = rle_frame_with_encoded_segments(&[vec![0x03, 1, 2]]);
    assert_rle_error(
        "truncated literal run",
        &base8,
        &encapsulated_pixel_data(&[], &[truncated_literal]),
    );

    // Multi-frame with BOT: wrong entry count and bad offset.
    let multi = {
        let mut spec = rle_spec("1.2.3.113", 1, 2, 8, 0, vec![1, 2, 3, 4]);
        spec.number_of_frames = Some(2);
        spec
    };
    let frag0 = rle_frame_for_spec(&multi, 0);
    let frag1 = rle_frame_for_spec(&multi, 1);
    let frags = vec![frag0, frag1];
    assert_rle_error(
        "BOT wrong count",
        &multi,
        &encapsulated_pixel_data(&[0], &frags),
    );
    assert_rle_error(
        "BOT bad offset",
        &multi,
        &encapsulated_pixel_data(&[0, 12_345], &frags),
    );
    assert_rle_error(
        "BOT duplicate offsets",
        &multi,
        &encapsulated_pixel_data(&[0, 0], &frags),
    );
    assert_rle_error(
        "empty BOT wrong fragment count",
        &multi,
        &encapsulated_pixel_data(&[], &[frags[0].clone(), frags[1].clone(), frags[0].clone()]),
    );

    // BOT item length is not a multiple of four.
    let mut bad_bot = Vec::new();
    bad_bot.extend_from_slice(&tag_bytes(TAG_PIXEL_DATA));
    bad_bot.extend_from_slice(b"OB");
    bad_bot.extend_from_slice(&[0, 0]);
    bad_bot.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    bad_bot.extend_from_slice(&tag_bytes(TAG_ITEM));
    bad_bot.extend_from_slice(&2u32.to_le_bytes());
    bad_bot.extend_from_slice(&[0, 0]);
    bad_bot.extend_from_slice(&tag_bytes(TAG_ITEM));
    bad_bot.extend_from_slice(&(frags[0].len() as u32).to_le_bytes());
    bad_bot.extend_from_slice(&frags[0]);
    bad_bot.extend_from_slice(&tag_bytes(TAG_SEQ_DELIM));
    bad_bot.extend_from_slice(&0u32.to_le_bytes());
    assert_rle_error("BOT bad length", &multi, &bad_bot);

    // Defined-length PixelData under RLE is not valid RLE encapsulation.
    let defined_pixel = explicit_elem(TAG_PIXEL_DATA, "OB", &[0, 1, 0, 2]);
    assert_rle_error("defined PixelData under RLE", &base2, &defined_pixel);

    // Missing sequence delimitation item after fragments.
    let mut valid = file_meta(TS_RLE_LOSSLESS);
    valid.extend_from_slice(&metadata_dataset_bytes(&base2));
    valid.extend_from_slice(&encapsulated_pixel_data(
        &[],
        &[rle_frame_for_spec(&base2, 0)],
    ));
    valid.truncate(valid.len() - 8);
    assert!(parse_dicom(&valid).is_err());

    // Encapsulated Pixel Data under Explicit VR Little Endian is rejected.
    let mut uncompressed_spec = base2.clone();
    uncompressed_spec.syntax = TestSyntax::Explicit;
    let mut wrong_ts = file_meta(TS_EXPLICIT_LE);
    wrong_ts.extend_from_slice(&metadata_dataset_bytes(&uncompressed_spec));
    wrong_ts.extend_from_slice(&encapsulated_pixel_data(
        &[],
        &[rle_frame_for_spec(&base2, 0)],
    ));
    let result = std::panic::catch_unwind(|| parse_dicom(&wrong_ts));
    assert!(
        matches!(result, Ok(Err(_))),
        "encapsulated data under explicit LE must fail"
    );
}

#[test]
fn too_many_rle_fragments_is_rejected() {
    let spec = rle_spec("1.2.3.120", 1, 2, 8, 0, vec![1, 2]);
    let mut fragments = Vec::with_capacity(65_538);
    fragments.push(rle_frame_for_spec(&spec, 0));
    for _ in 0..65_537 {
        fragments.push(Vec::new());
    }
    let pixel_element = encapsulated_pixel_data(&[], &fragments);
    let err = parse_rle_with_pixel_element(&spec, &pixel_element)
        .expect_err("excessive RLE fragment count must be rejected");
    assert!(matches!(err, Error::Parse(_)));
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("fragment") && (message.contains("limit") || message.contains("maximum")),
        "message: {err}"
    );
}
