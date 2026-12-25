//! False verdicts found by going again over the changes of review 7, with
//! uncompressed files: pictures that are not slices, cines, and documents.

mod common;

use common::color::{ColorSpec, picture};
use common::doctor::*;
use common::*;

const ROWS: usize = 96;
const COLS: usize = 128;
const FRAME: usize = ROWS * COLS * 3;

/// A series of still pictures.
fn stills(dir: &TempDir, count: usize, change: impl Fn(usize, &mut ColorSpec)) {
    for number in 0..count {
        let mut spec = ColorSpec::new(ROWS, COLS, picture(ROWS, COLS, number));
        spec.number = number as i32 + 1;
        change(number, &mut spec);
        dir.write(&format!("IM{number:04}"), &spec.bytes());
    }
}

fn cine(frames: usize) -> ColorSpec {
    let pixels = (0..frames).flat_map(|seed| picture(ROWS, COLS, seed));
    let mut spec = ColorSpec::new(ROWS, COLS, pixels.collect());
    spec.frames = frames;
    spec
}

#[test]
fn a_picture_is_not_compared_with_unrelated_ones() {
    // One with black below, between two that fill the frame.
    let dir = TempDir::new("doctor-review8-black-below");
    stills(&dir, 7, |number, spec| {
        if number == 3 {
            let mut pixels = picture(ROWS, COLS, number);
            pixels[ROWS * 6 / 10 * COLS * 3..].fill(0);
            *spec = ColorSpec::new(ROWS, COLS, pixels);
            spec.number = 4;
        }
    });
    assert_healthy(&doctor(dir.path()));
}

#[test]
fn a_lost_sector_in_a_picture_is_still_noticed() {
    let dir = TempDir::new("doctor-review8-sector");
    stills(&dir, 5, |_, _| {});
    let path = dir.path().join("IM0002");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[8192..10_240].fill(0);
    std::fs::write(&path, bytes).unwrap();
    assert_defect(&doctor(dir.path()), "lost_data");
}

#[test]
fn an_interrupted_cine_is_noticed() {
    // The copy stopped at a sector inside a frame, and the rest is zeros.
    for (tenths, whole) in [(75, 7), (92, 9), (15, 1)] {
        let dir = TempDir::new("doctor-review8-interrupted");
        let mut bytes = cine(10).bytes();
        let start = bytes.len() - 10 * FRAME;
        let cut = (start + tenths * FRAME / 10).next_multiple_of(4096);
        bytes[cut..].fill(0);
        dir.write("CINE", &bytes);
        let json = doctor(dir.path());
        assert_defect(&json, "lost_data");
        let issue = json["studies"][0]["series"][0]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .find(|issue| issue["code"] == "lost_data")
            .unwrap()
            .clone();
        assert_eq!(issue["count"], 10 - whole, "{issue}");
    }
}

#[test]
fn a_lost_sector_in_a_cine_with_a_black_border_is_noticed() {
    for hole in [false, true] {
        let dir = TempDir::new("doctor-review8-cine-sector");
        let mut spec = cine(10);
        if let color::Stored::Native(pixels) = &mut spec.stored {
            for row in pixels.chunks_mut(COLS * 3) {
                row[..30].fill(0);
            }
        }
        let mut bytes = spec.bytes();
        if hole {
            bytes[100 * 2048..101 * 2048].fill(0);
        }
        dir.write("CINE", &bytes);
        let found = problems(&doctor(dir.path()));
        let expected: &[&str] = if hole { &["defect lost_data"] } else { &[] };
        assert_eq!(found, expected);
    }
}

#[test]
fn black_frames_of_a_cine_are_told_and_not_called_usual() {
    // From one frame on, all are black: a machine can do that, a copy too.
    let dir = TempDir::new("doctor-review8-black-end");
    let mut spec = cine(10);
    if let color::Stored::Native(pixels) = &mut spec.stored {
        pixels[6 * FRAME..].fill(0);
    }
    dir.write("CINE", &spec.bytes());
    let json = doctor(dir.path());
    assert_eq!(problems(&json), ["notice blank_images"]);
}

#[test]
fn a_flat_colour_is_as_blank_as_a_flat_grey() {
    let dir = TempDir::new("doctor-review8-flat-colour");
    stills(&dir, 1, |_, spec| {
        let blue = [0u8, 0, 200].repeat(ROWS * COLS);
        *spec = ColorSpec::new(ROWS, COLS, blue);
    });
    assert_defect(&doctor(dir.path()), "blank_images");
}

#[test]
fn pictures_of_several_sizes_are_a_normal_series() {
    let dir = TempDir::new("doctor-review8-sizes");
    stills(&dir, 6, |number, spec| {
        if number % 2 == 1 {
            *spec = ColorSpec::new(ROWS / 2, COLS, picture(ROWS / 2, COLS, number));
            spec.number = number as i32 + 1;
        }
        // Grey ones among them, as ultrasound without Doppler.
        if number == 4 {
            let grey: Vec<u8> = picture(ROWS, COLS, 4).into_iter().step_by(3).collect();
            *spec = ColorSpec::new(ROWS, COLS, grey).photometric("MONOCHROME2");
            spec.samples_per_pixel = 1;
            spec.number = 5;
        }
    });
    let json = doctor(dir.path());
    assert_healthy(&json);
    assert_eq!(json["summary"]["open_image_count"], 6);
    let series = json["studies"][0]["series"].as_array().unwrap();
    assert!(series.iter().all(|s| s["thumbnail_data_uri"].is_string()));
}

#[test]
fn a_grey_cine_without_positions_opens() {
    let dir = TempDir::new("doctor-review8-grey-cine");
    let grey: Vec<u8> = (0..8)
        .flat_map(|seed| picture(ROWS, COLS, seed).into_iter().step_by(3))
        .collect();
    let mut spec = ColorSpec::new(ROWS, COLS, grey).photometric("MONOCHROME2");
    spec.samples_per_pixel = 1;
    spec.frames = 8;
    dir.write("CINE", &spec.bytes());
    let json = doctor(dir.path());
    assert_healthy(&json);
    assert_eq!(json["summary"]["open_image_count"], 8);
}

// Documents.

/// A structured report whose text is `len` bytes long.
fn report(len: usize) -> Vec<u8> {
    let mut bytes = file_meta(TS_EXPLICIT_LE);
    for (tag, vr, value) in [
        ((0x0008, 0x0016), "UI", "1.2.840.10008.5.1.4.1.1.88.11"),
        (TAG_MODALITY, "CS", "SR"),
        (TAG_PATIENT_NAME, "PN", "DOE^JANE"),
        (TAG_PATIENT_ID, "LO", "SECRET-ID"),
        (TAG_STUDY_UID, "UI", "1.2.3.800"),
        (TAG_SERIES_UID, "UI", "1.2.3.800.9"),
        ((0x0040, 0xA160), "UT", &"x".repeat(len)),
    ] {
        bytes.extend(explicit_elem(tag, vr, value.as_bytes()));
    }
    bytes
}

#[test]
fn zeros_after_a_document_are_padding() {
    let dir = TempDir::new("doctor-review8-document");
    stills(&dir, 3, |_, _| {});
    let mut bytes = report(700);
    bytes.resize(bytes.len().next_multiple_of(2048), 0);
    dir.write("SR0001", &bytes);
    let json = doctor(dir.path());
    assert_eq!(json["verdict_code"], "ok", "{}", json["verdict"]);
    assert_eq!(problems(&json), ["info non_image_objects"]);
}

#[test]
fn a_document_that_lost_its_end_is_still_damaged() {
    let dir = TempDir::new("doctor-review8-document-cut");
    stills(&dir, 3, |_, _| {});
    let mut bytes = report(700);
    bytes.extend(explicit_elem((0x0040, 0xA161), "UT", &[b'y'; 5000]));
    bytes[2048..].fill(0);
    bytes.resize(bytes.len() + 64, 0);
    dir.write("SR0001", &bytes);
    let found = problems(&doctor(dir.path()));
    assert!(
        found.iter().any(|problem| problem.starts_with("defect")),
        "{found:?}"
    );
}
