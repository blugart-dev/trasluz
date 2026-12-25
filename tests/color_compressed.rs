//! Compressed colour images, as ultrasound machines save them.

mod common;

use common::color::{ColorSpec, Stored, offsets, palette, picture};
use common::doctor::*;
use common::*;
use voxel::dicom::parse_dicom;
use voxel::error::Error;

const ROWS: usize = 24;
const COLS: usize = 40;

/// The planes of an interleaved picture, one after another.
fn planes(pixels: &[u8]) -> Vec<Vec<u8>> {
    (0..3)
        .map(|channel| pixels.iter().skip(channel).step_by(3).copied().collect())
        .collect()
}

fn rle_color(pixels: &[u8]) -> Vec<u8> {
    let segments: Vec<Vec<u8>> = planes(pixels)
        .iter()
        .map(|plane| packbits_encode(plane))
        .collect();
    rle_frame_with_encoded_segments(&segments)
}

fn as_samples(pixels: &[u8]) -> Vec<i32> {
    pixels.iter().map(|&value| i32::from(value)).collect()
}

/// RGB of a YBR_FULL pixel, by the formula of the standard.
fn rgb(ybr: &[u8]) -> [i32; 3] {
    let [y, cb, cr] = [ybr[0], ybr[1], ybr[2]].map(f64::from);
    let (cb, cr) = (cb - 128.0, cr - 128.0);
    [
        y + 1.402 * cr,
        y - 0.344_136 * cb - 0.714_136 * cr,
        y + 1.772 * cb,
    ]
    .map(|value| value.round().clamp(0.0, 255.0) as i32)
}

#[track_caller]
fn frames(spec: &ColorSpec) -> Vec<Vec<i32>> {
    let image = parse_dicom(&spec.bytes()).expect("it opens");
    assert!(image.is_color());
    image
        .frames
        .into_iter()
        .map(|frame| frame.samples)
        .collect()
}

// RLE.

#[test]
fn rle_colour_frames_decode() {
    let pictures: Vec<Vec<u8>> = (0..5).map(|seed| picture(ROWS, COLS, seed)).collect();
    let encoded = pictures.iter().map(|pixels| rle_color(pixels)).collect();
    let mut spec = ColorSpec::encapsulated(ROWS, COLS, TS_RLE_LOSSLESS, encoded);
    // The planar configuration says nothing about RLE, which is always planar.
    for planar in [0, 1] {
        spec.planar = planar;
        let decoded = frames(&spec);
        assert_eq!(decoded.len(), 5);
        for (decoded, pixels) in decoded.iter().zip(&pictures) {
            assert_eq!(*decoded, as_samples(pixels));
        }
    }
    // Without offsets, a fragment is a frame.
    let Stored::Fragments(bot, _) = &mut spec.stored else {
        unreachable!()
    };
    bot.clear();
    assert_eq!(frames(&spec)[4], as_samples(&pictures[4]));
}

#[test]
fn rle_ybr_is_converted_to_rgb() {
    let pixels = picture(ROWS, COLS, 3);
    let expected: Vec<i32> = pixels.chunks(3).flat_map(rgb).collect();
    for photometric in ["YBR_FULL", "YBR_FULL_422"] {
        let spec = ColorSpec::encapsulated(ROWS, COLS, TS_RLE_LOSSLESS, vec![rle_color(&pixels)])
            .photometric(photometric);
        assert_eq!(frames(&spec)[0], expected, "{photometric}");
    }
}

#[test]
fn rle_palette_goes_through_its_colours() {
    let colors: Vec<[u8; 3]> = (0..=255u8).map(|v| [v, 255 - v, v / 2]).collect();
    let indices: Vec<u8> = (0..ROWS * COLS).map(|at| (at * 7 % 256) as u8).collect();
    let segment = packbits_encode(&indices);
    let frame = rle_frame_with_encoded_segments(&[segment]);
    let mut spec = ColorSpec::encapsulated(ROWS, COLS, TS_RLE_LOSSLESS, vec![frame])
        .photometric("PALETTE COLOR");
    spec.samples_per_pixel = 1;
    spec.extra = palette(&colors);
    let expected: Vec<i32> = indices
        .iter()
        .flat_map(|&index| colors[usize::from(index)].map(i32::from))
        .collect();
    assert_eq!(frames(&spec)[0], expected);
}

#[test]
fn damaged_rle_colour_is_an_error() {
    let good = rle_color(&picture(ROWS, COLS, 1));
    let grey = rle_frame_with_encoded_segments(&[packbits_encode(&[9; ROWS * COLS])]);
    for bad in [good[..good.len() / 2].to_vec(), good[..40].to_vec(), grey] {
        let spec = ColorSpec::encapsulated(ROWS, COLS, TS_RLE_LOSSLESS, vec![bad]);
        let error = parse_dicom(&spec.bytes()).expect_err("damaged");
        assert!(matches!(error, Error::Parse(_)), "{error}");
    }
}

#[test]
fn doctor_checks_every_frame_of_a_compressed_cine() {
    let pictures: Vec<Vec<u8>> = (0..12).map(|seed| picture(ROWS, COLS, seed)).collect();
    let encoded: Vec<Vec<u8>> = pictures.iter().map(|pixels| rle_color(pixels)).collect();
    let spec = ColorSpec::encapsulated(ROWS, COLS, TS_RLE_LOSSLESS, encoded.clone());
    let dir = TempDir::new("color-compressed-doctor");
    dir.write("CINE", &spec.bytes());
    let json = doctor(dir.path());
    assert_healthy(&json);
    assert_eq!(json["summary"]["open_image_count"], 12);
    let series = &json["studies"][0]["series"][0];
    assert_eq!(series["role_code"], "color");
    assert!(series["thumbnail_data_uri"].is_string());

    // A single damaged frame, wherever it is.
    for bad in [0, 7, 11] {
        let mut spec = spec.clone();
        let mut encoded = encoded.clone();
        encoded[bad].truncate(300);
        for frame in &mut encoded {
            if frame.len() % 2 == 1 {
                frame.push(0);
            }
        }
        spec.stored = Stored::Fragments(offsets(&encoded), encoded);
        dir.write("CINE", &spec.bytes());
        assert_defect(&doctor(dir.path()), "truncated_files");
    }
}
