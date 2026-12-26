//! Compressed colour images, as ultrasound machines save them.

mod common;

use common::color::{ColorSpec, Stored, offsets, palette, picture};
use common::doctor::*;
use common::jpeg::*;
use common::jpeg_ls::*;
use common::*;
use trasluz::dicom::parse_dicom;
use trasluz::error::Error;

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
        let json = doctor(dir.path());
        assert_corrupt_frames(&json, 1, 11);
    }

    // With none that opens, it is the file that is damaged.
    let mut spec = spec.clone();
    let encoded: Vec<Vec<u8>> = encoded.iter().map(|frame| frame[..300].to_vec()).collect();
    spec.stored = Stored::Fragments(offsets(&encoded), encoded);
    dir.write("CINE", &spec.bytes());
    let json = doctor(dir.path());
    assert_defect(&json, "corrupt_files");
    assert_eq!(json["verdict_code"], "unusable");
}

#[track_caller]
fn assert_corrupt_frames(json: &serde_json::Value, corrupt: usize, open: usize) {
    assert_defect(json, "corrupt_frames");
    assert_eq!(problems(json).len(), 1, "{:?}", problems(json));
    assert_eq!(json["verdict_code"], "problem");
    assert_eq!(json["summary"]["open_image_count"], open);
    let series = &json["studies"][0]["series"][0];
    assert_eq!(series["readable_image_count"], open);
    assert_eq!(series["image_count"], open + corrupt);
    assert_eq!(series["file_issues"].as_array().map(Vec::len), Some(1));
    assert!(series["thumbnail_data_uri"].is_string());
    let verdict = json["verdict"].as_str().expect("a verdict");
    assert!(
        verdict.contains(&format!("{open} de {}", open + corrupt)),
        "{verdict}"
    );
}

// JPEG and JPEG-LS: streams of other encoders with the pixels of other
// decoders (see `tools/oracle/make_color_vectors.py`).

struct Vector {
    name: String,
    syntax: String,
    rows: usize,
    cols: usize,
    photometric: String,
    stream: Vec<u8>,
    pixels: Vec<i32>,
}

impl Vector {
    fn all() -> Vec<Self> {
        let read = |name: &str| {
            std::fs::read(format!("tests/fixtures/color/{name}")).expect("read a fixture")
        };
        let index = String::from_utf8(read("index.txt")).expect("text");
        let vectors: Vec<Self> = index
            .lines()
            .map(|line| {
                let fields: Vec<&str> = line.split_whitespace().collect();
                Self {
                    name: fields[0].to_string(),
                    syntax: fields[1].to_string(),
                    rows: fields[2].parse().expect("rows"),
                    cols: fields[3].parse().expect("columns"),
                    photometric: fields[4].to_string(),
                    stream: read(&format!("{}.bin", fields[0])),
                    pixels: as_samples(&read(&format!("{}.raw", fields[0]))),
                }
            })
            .collect();
        assert!(vectors.len() >= 31);
        vectors
    }

    fn named(name: &str) -> Self {
        Self::all()
            .into_iter()
            .find(|vector| vector.name == name)
            .expect("a vector with this name")
    }

    fn spec(&self, streams: Vec<Vec<u8>>) -> ColorSpec {
        ColorSpec::encapsulated(self.rows, self.cols, &self.syntax, streams)
            .photometric(&self.photometric)
    }
}

#[test]
fn colour_jpeg_matches_other_decoders() {
    let mut wrong = Vec::new();
    for vector in Vector::all() {
        let spec = vector.spec(vec![vector.stream.clone()]);
        match parse_dicom(&spec.bytes()) {
            Ok(image) if image.frames[0].samples == vector.pixels => {}
            Ok(image) => {
                let most = image.frames[0]
                    .samples
                    .iter()
                    .zip(&vector.pixels)
                    .map(|(a, b)| (a - b).abs())
                    .max();
                wrong.push(format!("{}: differs by up to {most:?}", vector.name));
            }
            Err(error) => wrong.push(format!("{}: {error}", vector.name)),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn lossless_ybr_and_palette_are_converted() {
    for name in ["lossless_1", "jls_ilv0_near0", "jls_ilv2_near0"] {
        let mut vector = Vector::named(name);
        vector.photometric = "YBR_FULL".to_string();
        let bytes: Vec<u8> = vector.pixels.iter().map(|&value| value as u8).collect();
        let expected: Vec<i32> = bytes.chunks(3).flat_map(rgb).collect();
        assert_eq!(
            frames(&vector.spec(vec![vector.stream.clone()]))[0],
            expected,
            "{name}"
        );
    }
    let colors: Vec<[u8; 3]> = (0..=255u8).map(|v| [v, 255 - v, v / 2]).collect();
    let indices: Vec<i32> = (0..ROWS * COLS).map(|at| (at * 7 % 256) as i32).collect();
    let raw: Vec<u16> = indices.iter().map(|&index| index as u16).collect();
    let streams = [
        (
            TS_JPEG_LOSSLESS_SV1,
            encode_lossless_jpeg(&LosslessJpegSpec {
                width: COLS,
                height: ROWS,
                precision: 8,
                predictor: 1,
                point_transform: 0,
                restart_interval: 0,
                samples: &raw,
            }),
        ),
        (
            TS_JPEG_LS_LOSSLESS,
            encode_jpegls_jpeg(&JlsJpegSpec {
                width: COLS,
                height: ROWS,
                precision: 8,
                near: 0,
                samples: &raw,
            }),
        ),
    ];
    for (syntax, stream) in streams {
        let mut spec =
            ColorSpec::encapsulated(ROWS, COLS, syntax, vec![stream]).photometric("PALETTE COLOR");
        spec.samples_per_pixel = 1;
        spec.extra = palette(&colors);
        let expected: Vec<i32> = indices
            .iter()
            .flat_map(|&index| colors[index as usize].map(i32::from))
            .collect();
        assert_eq!(frames(&spec)[0], expected, "{syntax}");
    }
}

#[test]
fn every_truncation_of_colour_jpeg_is_an_error() {
    for vector in Vector::all() {
        for keep in (2..vector.stream.len() - 2).step_by(13) {
            let spec = vector.spec(vec![vector.stream[..keep].to_vec()]);
            let error = parse_dicom(&spec.bytes()).expect_err("truncated");
            assert!(
                matches!(error, Error::Parse(_)),
                "{} at {keep}: {error}",
                vector.name
            );
        }
    }
}

#[test]
fn any_frame_of_a_compressed_cine_can_be_read() {
    for group in [
        &["dct_420_rgb", "dct_444_ybr_full_422", "dct_restarts"][..],
        &["lossless_1", "lossless_6", "lossless_scans"],
        &["jls_ilv0_near0", "jls_ilv1_near0", "jls_ilv2_near0_flat"],
    ] {
        let vectors: Vec<Vector> = group.iter().map(|name| Vector::named(name)).collect();
        let order = [0, 1, 2, 1, 0, 2, 2];
        let streams: Vec<Vec<u8>> = order
            .iter()
            .map(|&at| pad_even(vectors[at].stream.clone(), 0))
            .collect();
        let whole = vectors[0].spec(streams.clone());
        // Three fragments per frame, with and without offsets, and one per
        // frame without them.
        let pieces: Vec<Vec<u8>> = streams
            .iter()
            .flat_map(|stream| {
                let (a, rest) = stream.split_at(200);
                let (b, c) = rest.split_at(100);
                [a.to_vec(), b.to_vec(), c.to_vec()]
            })
            .collect();
        let starts: Vec<u32> = offsets(&pieces).into_iter().step_by(3).collect();
        let mut specs = vec![whole.clone(); 4];
        specs[1].stored = Stored::Fragments(Vec::new(), streams.clone());
        specs[2].stored = Stored::Fragments(starts, pieces.clone());
        specs[3].stored = Stored::Fragments(Vec::new(), pieces);
        for spec in &specs {
            let decoded = frames(spec);
            assert_eq!(decoded.len(), order.len());
            for (decoded, &at) in decoded.iter().zip(&order) {
                assert_eq!(*decoded, vectors[at].pixels, "{}", vectors[at].name);
            }
        }
    }
}

#[test]
fn doctor_checks_colour_jpeg() {
    for name in ["jls_ilv0_near0", "lossless_1", "jls_ilv2_near0"] {
        let vector = Vector::named(name);
        let streams = vec![pad_even(vector.stream.clone(), 0); 6];
        let mut spec = vector.spec(streams.clone());
        let dir = TempDir::new("color-jpeg-doctor");
        dir.write("CINE", &spec.bytes());
        let json = doctor(dir.path());
        assert_healthy(&json);
        assert_eq!(json["summary"]["open_image_count"], 6, "{name}");
        assert!(json["studies"][0]["series"][0]["thumbnail_data_uri"].is_string());

        // The middle one, from which the preview would come.
        let mut streams = streams;
        streams[3].truncate(400);
        for bot in [offsets(&streams), Vec::new()] {
            spec.stored = Stored::Fragments(bot, streams.clone());
            dir.write("CINE", &spec.bytes());
            assert_corrupt_frames(&doctor(dir.path()), 1, 5);
        }
    }
}

/// The usual compression of colour pictures is not a problem, only worth
/// knowing.
#[test]
fn lossy_colour_is_not_a_problem() {
    let vector = Vector::named("dct_420_rgb");
    let spec = vector.spec(vec![vector.stream.clone(); 3]);
    let dir = TempDir::new("color-jpeg-lossy");
    dir.write("CINE", &spec.bytes());
    let json = doctor(dir.path());
    assert_eq!(json["verdict_code"], "ok", "{}", json["verdict"]);
    assert_eq!(problems(&json), ["info lossy_compression"]);
    assert!(!asks_for_another_copy(&json));
}

/// Without offsets and with several fragments per frame, only the streams
/// tell where each frame ends.
#[test]
fn a_damaged_frame_does_not_hide_the_next_ones() {
    let vector = Vector::named("lossless_1");
    let mut damaged = vector.stream.clone();
    // Codes that do not exist, without the bytes that would end the scan.
    let scan = damaged
        .windows(2)
        .position(|pair| pair == [0xFF, 0xDA])
        .expect("a scan");
    let end = damaged.len() - 40;
    for pair in damaged[scan + 40..end].as_chunks_mut::<2>().0 {
        pair.copy_from_slice(&[0xFF, 0]);
    }
    let fragments: Vec<Vec<u8>> = [&vector.stream, &damaged, &vector.stream]
        .into_iter()
        .flat_map(|stream| {
            let stream = pad_even(stream.clone(), 0);
            let (a, b) = stream.split_at(300);
            [a.to_vec(), b.to_vec()]
        })
        .collect();
    let mut spec = vector.spec(vec![Vec::new(); 3]);
    spec.stored = Stored::Fragments(Vec::new(), fragments);
    let dir = TempDir::new("color-jpeg-next");
    dir.write("CINE", &spec.bytes());
    assert_corrupt_frames(&doctor(dir.path()), 1, 2);
}
