//! The study check must not call healthy copies damaged, nor damaged ones
//! healthy (review 7).

mod common;

use std::path::Path;

use common::cli::{dir_arg, voxel};
use common::doctor::*;
use common::j2k::{j2k_dicom_file, zero_coefficient_codestream};
use common::*;
use serde_json::Value;

fn doctor_with(path: &Path, extra: &[&str]) -> Value {
    let report = path.with_extension("review7-report.html");
    let mut args = vec!["doctor".to_string(), dir_arg(path)];
    args.extend(extra.iter().map(|arg| arg.to_string()));
    args.extend(["--out".to_string(), dir_arg(&report)]);
    let output = voxel(&args);
    let _ = std::fs::remove_file(&report);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("doctor JSON")
}

fn doctor(path: &Path) -> Value {
    doctor_with(path, &[])
}

/// `severity code` of every problem in the report, wherever it is.
fn problems(json: &Value) -> Vec<String> {
    let mut found = Vec::new();
    let mut add = |list: &Value| {
        for issue in list.as_array().into_iter().flatten() {
            found.push(format!(
                "{} {}",
                issue["severity"].as_str().unwrap_or("?"),
                issue["code"].as_str().unwrap_or("?")
            ));
        }
    };
    add(&json["media"]["problems"]);
    add(&json["issues"]);
    for study in json["studies"].as_array().into_iter().flatten() {
        add(&study["issues"]);
        for series in study["series"].as_array().into_iter().flatten() {
            add(&series["issues"]);
        }
    }
    found.sort();
    found
}

fn asks_for_another_copy(json: &Value) -> bool {
    json["request_text"] != ""
}

#[track_caller]
fn assert_healthy(json: &Value) {
    assert_eq!(json["verdict_code"], "ok", "{}", json["verdict"]);
    assert_eq!(problems(json), Vec::<String>::new());
    assert!(!asks_for_another_copy(json));
}

#[track_caller]
fn assert_defect(json: &Value, code: &str) {
    let found = problems(json);
    assert!(
        found.contains(&format!("defect {code}")),
        "expected {code}: {found:?}, {}",
        json["verdict"]
    );
    assert!(asks_for_another_copy(json), "{}", json["verdict"]);
}

/// A CT-like slice: noise and a gradient, never flat and with no zeros.
fn pixels(rows: usize, cols: usize, seed: usize) -> Vec<i32> {
    let mut state = seed as u32 ^ 0x9E37_79B9;
    (0..rows * cols)
        .map(|index| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (300 + index / cols * 4 + (state >> 27) as usize) as i32
        })
        .collect()
}

fn slice(rows: u16, cols: u16, number: usize) -> ImageSpec {
    let samples = pixels(usize::from(rows), usize::from(cols), number);
    let mut spec = ImageSpec::new("1.2.3.700.1", rows, cols, samples);
    spec.ipp = [0.0, 0.0, number as f64];
    spec.instance_number = number as i32 + 1;
    tag_study_and_identity(
        &mut spec,
        "1.2.3.700",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "DOE^JOHN",
        "SECRET-ID",
    );
    spec
}

// G2: the limits of voxel are not damage.

#[test]
fn a_large_valid_mammogram_opens() {
    let dir = TempDir::new("doctor-review7-mammogram");
    let mut spec = slice(5928, 4728, 0);
    spec.modality = "MG".to_string();
    spec.bits_stored = Some(12);
    spec.high_bit = Some(11);
    for sample in &mut spec.samples {
        *sample &= 0x0FFF;
    }
    dir.write("IM0001", &image_bytes(&spec));
    assert_healthy(&doctor(dir.path()));
}

#[test]
fn an_image_over_the_limits_may_be_fine() {
    let dir = TempDir::new("doctor-review7-over-limit");
    let mut spec = slice(4, 4, 0);
    (spec.rows, spec.cols) = (12_000, 12_000);
    let stream = zero_coefficient_codestream(12_000, 12_000, 16);
    dir.write(
        "IM0001",
        &j2k_dicom_file(&spec, TS_JPEG2000_LOSSLESS, &stream),
    );
    let json = doctor(dir.path());
    assert_eq!(json["verdict_code"], "unchecked", "{}", json["verdict"]);
    assert_eq!(problems(&json), ["notice too_large"]);
    assert!(!asks_for_another_copy(&json));
    let message = json["studies"][0]["series"][0]["issues"][0]["message"].to_string();
    assert!(message.contains("puede que esté bien"), "{message}");
}

#[test]
fn damaged_dimensions_are_not_a_large_image() {
    let dir = TempDir::new("doctor-review7-dimensions");
    let mut spec = slice(4, 4, 0);
    (spec.rows, spec.cols) = (65_535, 65_535);
    let mut bytes = file_meta(TS_EXPLICIT_LE);
    bytes.extend_from_slice(&metadata_dataset_bytes(&spec));
    bytes.extend_from_slice(&explicit_elem(TAG_PIXEL_DATA, "OW", &[7; 32]));
    dir.write("IM0001", &bytes);
    assert_defect(&doctor(dir.path()), "corrupt_files");
}

#[test]
fn a_damaged_deflated_file_is_not_a_large_one() {
    let dir = TempDir::new("doctor-review7-deflated");
    let mut dataset = image_dataset_bytes(&slice(8, 8, 0));
    dataset[4..6].copy_from_slice(b"??");
    let mut bytes = file_meta("1.2.840.10008.1.2.1.99");
    bytes.extend_from_slice(&deflate_stored(&dataset));
    dir.write("IM0001", &bytes);
    assert_defect(&doctor(dir.path()), "corrupt_files");
}

// G1: parts of an image lost by the copy are not "no problems", and zeros
// that belong to the image are not damage.

const SIDE: u16 = 64;
const PIXEL_BYTES: usize = SIDE as usize * SIDE as usize * 2;

/// `count` slices; `change` may rewrite the file of each one.
fn write_series(dir: &TempDir, count: usize, change: impl Fn(usize, Vec<u8>) -> Vec<u8>) {
    for number in 0..count {
        let bytes = image_bytes(&slice(SIDE, SIDE, number));
        dir.write(&format!("S/IM{number:04}"), &change(number, bytes));
    }
}

fn zero(mut bytes: Vec<u8>, range: std::ops::Range<usize>) -> Vec<u8> {
    bytes[range].fill(0);
    bytes
}

#[track_caller]
fn assert_lost_data(json: &Value, count: usize) {
    assert_defect(json, "lost_data");
    assert_eq!(json["verdict_code"], "problem", "{}", json["verdict"]);
    let series = &json["studies"][0]["series"][0];
    let issue = series["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|issue| issue["code"] == "lost_data")
        .expect("in the series");
    assert_eq!(issue["count"], count, "{issue}");
    assert_eq!(series["file_issues"].as_array().unwrap().len(), count);
    let verdict = json["verdict"].as_str().unwrap();
    assert!(verdict.contains("perdido una parte"), "{verdict}");
}

#[test]
fn an_interrupted_copy_with_the_right_size_is_noticed() {
    for tenth in [1, 5] {
        let dir = TempDir::new("doctor-review7-tail");
        write_series(&dir, 30, |number, bytes| {
            let end = bytes.len();
            let start = end - PIXEL_BYTES + PIXEL_BYTES * tenth / 10;
            if (10..13).contains(&number) {
                zero(bytes, start..end)
            } else {
                bytes
            }
        });
        let json = doctor(dir.path());
        assert_lost_data(&json, 3);
        let series = &json["studies"][0]["series"][0];
        assert_eq!(series["three_d_affected"], true);
    }
}

#[test]
fn a_lost_sector_in_plain_pixels_is_noticed() {
    let dir = TempDir::new("doctor-review7-sector");
    write_series(&dir, 25, |number, bytes| {
        if number == 9 {
            zero(bytes, 4096..6144)
        } else {
            bytes
        }
    });
    assert_lost_data(&doctor(dir.path()), 1);
}

#[test]
fn a_lost_sector_in_a_single_radiograph_is_noticed() {
    let dir = TempDir::new("doctor-review7-single");
    let mut spec = slice(200, 200, 0);
    spec.modality = "DX".to_string();
    dir.write("IM1", &zero(image_bytes(&spec), 20_480..22_528));
    assert_lost_data(&doctor(dir.path()), 1);
}

#[test]
fn a_lost_sector_in_compressed_data_is_noticed() {
    // Like most compressed data, a comment can lose bytes and still decode.
    for hole in [false, true] {
        let mut stream = zero_coefficient_codestream(8, 8, 16);
        let tiles = stream.windows(2).position(|pair| pair == [0xFF, 0x90]);
        let mut comment = vec![0xFF, 0x64];
        comment.extend_from_slice(&9004u16.to_be_bytes());
        comment.extend_from_slice(&[0, 0]);
        comment.extend((0..9000u32).map(|byte| (byte % 251) as u8 + 1));
        let tiles = tiles.expect("start of tile");
        stream.splice(tiles..tiles, comment);
        let mut spec = slice(8, 8, 0);
        spec.modality = "MR".to_string();
        let mut bytes = j2k_dicom_file(&spec, TS_JPEG2000_LOSSLESS, &stream);
        if hole {
            bytes = zero(bytes, 4096..6144);
        }
        let dir = TempDir::new("doctor-review7-compressed");
        dir.write("IM1", &bytes);
        let found = problems(&doctor(dir.path()));
        let lost = found.contains(&"defect lost_data".to_string());
        assert_eq!(lost, hole, "{found:?}");
    }
}

#[test]
fn blank_slices_between_others_are_a_defect() {
    let dir = TempDir::new("doctor-review7-blank");
    write_series(&dir, 30, |number, bytes| {
        let end = bytes.len();
        if (10..13).contains(&number) {
            zero(bytes, end - PIXEL_BYTES..end)
        } else {
            bytes
        }
    });
    let json = doctor(dir.path());
    assert_defect(&json, "blank_images");
    assert_eq!(json["studies"][0]["series"][0]["three_d_affected"], true);
}

#[test]
fn zeros_that_belong_to_the_images_are_fine() {
    let side = usize::from(SIDE);
    // Black around a round body that changes size, black rows at the bottom
    // of all slices, and empty slices past the ends.
    for shape in 0..3usize {
        let dir = TempDir::new("doctor-review7-zeros");
        for number in 0..30usize {
            let mut spec = slice(SIDE, SIDE, number);
            let radius = 12.0 + 18.0 * (number as f64 / 29.0 * std::f64::consts::PI).sin();
            for (index, sample) in spec.samples.iter_mut().enumerate() {
                let y = (index / side) as f64 - 31.5;
                let x = (index % side) as f64 - 31.5;
                let black = match shape {
                    0 => y.hypot(x) > radius,
                    1 => index / side >= 40 + number % 2,
                    _ => !(3..27).contains(&number),
                };
                if black {
                    *sample = 0;
                }
            }
            dir.write(&format!("IM{number:04}"), &image_bytes(&spec));
        }
        let json = doctor(dir.path());
        assert_eq!(json["verdict_code"], "ok", "{shape}: {}", json["verdict"]);
        assert!(!asks_for_another_copy(&json));
    }
}

#[test]
fn a_good_report_says_what_it_cannot_see() {
    let dir = TempDir::new("doctor-review7-honest");
    write_series(&dir, 5, |_, bytes| bytes);
    let json = doctor(dir.path());
    assert_healthy(&json);
    let limits = json["disclaimers"]["integrity"].as_str().unwrap_or("");
    assert!(limits.contains("no asegura"), "{limits}");
    let report = dir.path().with_extension("review7-honest.html");
    let args = ["doctor", "--out"].map(str::to_string);
    let [command, out] = args;
    let run = voxel(&[command, dir_arg(dir.path()), out, dir_arg(&report)]);
    assert!(run.status.success());
    let html = std::fs::read_to_string(&report).unwrap();
    let _ = std::fs::remove_file(&report);
    let (note, inside) = (html.find(limits), html.find("Qué hay dentro"));
    assert!(note.is_some() && note < inside, "next to the verdict");
}

// M1: what operating systems and viewers leave on a drive is not a damaged
// image, and what was an image still is.

/// Bytes that look like nothing in particular.
fn odd_bytes(len: usize) -> Vec<u8> {
    (0..len)
        .map(|index| (index * 37 % 128) as u8 | 0x80)
        .collect()
}

#[test]
fn system_and_program_files_are_not_damaged_images() {
    for name in [
        "System Volume Information/IndexerVolumeGuid",
        "SYSTEM VOLUME INFORMATION/IndexerVolumeGuid",
        "$RECYCLE.BIN/S-1-5-21-1004/$I30ABCD",
        ".fseventsd/0000000001a2b3c4",
        ".Spotlight-V100/Store-V2/ABC/0",
        ".Trashes/501/IM0007",
        ".Trash-1000/files/IM0007",
        "S/.git/index",
        "S/.git/objects/3a/5b0c1d",
        "lost+found/12345",
        "VIEWER/jre/lib/zi/Europe/Madrid",
        "VIEWER/jre/lib/zi/EST5EDT",
        "S/version",
    ] {
        for len in [0, 76, 300] {
            let dir = TempDir::new("doctor-review7-company");
            write_series(&dir, 5, |_, bytes| bytes);
            dir.write(name, &odd_bytes(len));
            let json = doctor(dir.path());
            assert_eq!(problems(&json), Vec::<String>::new(), "{name}, {len} bytes");
            assert_eq!(json["verdict_code"], "ok", "{name}, {len} bytes");
        }
    }
}

#[test]
fn system_folders_in_a_zip_are_not_part_of_the_copy() {
    let slices: Vec<Vec<u8>> = (0..5).map(|n| image_bytes(&slice(SIDE, SIDE, n))).collect();
    let names: Vec<String> = (0..5).map(|n| format!("S/IM{n:04}")).collect();
    let odd = odd_bytes(300);
    let mut entries: Vec<(&str, &[u8], ZipMethod)> = names
        .iter()
        .zip(&slices)
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice(), ZipMethod::Stored))
        .collect();
    entries.push(("S/.fseventsd/00000001", &odd, ZipMethod::Stored));
    let dir = TempDir::new("doctor-review7-zip");
    let zip = dir.write("study.zip", &zip_bytes(&entries));
    assert_healthy(&doctor(&zip));
}

#[test]
fn destroyed_images_are_still_noticed() {
    for (name, len) in [
        ("S/IM0099", 300),
        ("T/IM0001", 300),
        ("VIEWER/IMAGES/00000001", 0),
        ("S/1.2.840.113619.2.5", 100),
    ] {
        let dir = TempDir::new("doctor-review7-destroyed");
        write_series(&dir, 5, |_, bytes| bytes);
        dir.write(name, &odd_bytes(len));
        assert_defect(&doctor(dir.path()), "damaged_files");
    }
}

// M2: names are read in the character set of the file.

/// Two studies of five slices, each with a name (raw bytes), a patient ID, a
/// birth date and maybe a declared character set.
fn two_studies(people: [(&[u8], &str, &str, Option<&str>); 2]) -> Value {
    let dir = TempDir::new("doctor-review7-names");
    for (study, (name, id, birth_date, set)) in people.into_iter().enumerate() {
        for number in 0..5 {
            let mut spec = slice(8, 8, number);
            spec.series_uid = format!("1.2.3.70{study}.1");
            spec.extra_elements.clear();
            if let Some(set) = set {
                add_text(&mut spec, (0x0008, 0x0005), "CS", set);
            }
            add_text(&mut spec, TAG_STUDY_UID, "UI", &format!("1.2.3.70{study}"));
            let name = explicit_elem(TAG_PATIENT_NAME, "PN", name);
            spec.extra_elements.push(name);
            add_text(&mut spec, TAG_PATIENT_ID, "LO", id);
            add_text(&mut spec, TAG_PATIENT_BIRTH_DATE, "DA", birth_date);
            dir.write(&format!("{study}/IM{number}"), &image_bytes(&spec));
        }
    }
    doctor(dir.path())
}

#[test]
fn names_with_accents_count_like_any_other() {
    let born = "19800101";
    let latin = Some("ISO_IR 100");
    let utf8 = Some("ISO_IR 192");
    let (garcia, garcia_utf8) = (&b"GARC\xCDA^ANA"[..], "GARCÍA^ANA".as_bytes());
    let (luis, eva) = (&b"PE\xD1A^LUIS"[..], &b"PE\xD1A^EVA"[..]);
    let munoz = &b"MU\xD1OZ^EVA"[..];
    for (a, b, expected) in [
        // One person in two hospitals.
        ((garcia, "1", born, latin), (garcia, "2", born, latin), None),
        (
            (garcia, "1", born, latin),
            (garcia_utf8, "2", born, utf8),
            None,
        ),
        (
            (garcia, "1", born, None),
            (b"GARCIA^ANA", "2", born, None),
            None,
        ),
        (
            (garcia, "1", "", latin),
            (garcia, "2", "", latin),
            Some("notice identity_unclear"),
        ),
        // Twins, and two people with no other data.
        (
            (luis, "1", born, latin),
            (eva, "2", born, latin),
            Some("defect multiple_patients"),
        ),
        (
            (luis, "", "", None),
            (munoz, "", "", None),
            Some("defect multiple_patients"),
        ),
        // A Chinese name in two encodings cannot be compared.
        (
            (b"\xCD\xF5^\xD0\xA1", "", "", Some("GB18030")),
            ("王^小".as_bytes(), "", "", utf8),
            Some("notice identity_unclear"),
        ),
    ] {
        let found = problems(&two_studies([a, b]));
        let expected: Vec<&str> = expected.into_iter().collect();
        assert_eq!(found, expected, "{a:?} {b:?}");
    }
}

#[test]
fn a_damaged_file_also_says_whose_it_is() {
    let dir = TempDir::new("doctor-review7-damaged-name");
    for (number, name) in [(0, &b"PE\xD1A^LUIS"[..]), (1, b"MU\xD1OZ^EVA")] {
        let mut spec = slice(8, 8, number);
        spec.extra_elements.clear();
        add_text(&mut spec, TAG_STUDY_UID, "UI", "1.2.3.700");
        let name = explicit_elem(TAG_PATIENT_NAME, "PN", name);
        spec.extra_elements.push(name);
        let mut bytes = image_bytes(&spec);
        if number == 1 {
            bytes.truncate(bytes.len() - 40);
        }
        dir.write(&format!("IM{number}"), &bytes);
    }
    assert_defect(&doctor(dir.path()), "multiple_patients");
}

#[test]
fn descriptions_with_accents_are_shown_when_asked() {
    let dir = TempDir::new("doctor-review7-description");
    let mut spec = slice(8, 8, 0);
    let text = explicit_elem(TAG_STUDY_DESCRIPTION, "LO", b"CR\xC1NEO");
    spec.extra_elements.push(text);
    dir.write("IM1", &image_bytes(&spec));
    let json = doctor_with(dir.path(), &["--show-free-text"]);
    assert_eq!(json["studies"][0]["description"], "CRÁNEO");
}

// M3: the numbers of the images tell of missing ones.

/// Radiographs of one series, without position, with these numbers.
fn radiographs(dir: &TempDir, series: &str, numbers: impl IntoIterator<Item = i32>) {
    for number in numbers {
        let mut spec = slice(8, 8, number as usize);
        spec.series_uid = series.to_string();
        spec.modality = "CR".to_string();
        spec.instance_number = number;
        let nowhere = [(TAG_IPP, Vec::new()), (TAG_IOP, Vec::new())];
        let bytes = image_bytes_with_tag_replacements(&spec, &nowhere);
        dir.write(&format!("{series}/IM{number:04}"), &bytes);
    }
}

#[test]
fn missing_numbers_are_told() {
    let dir = TempDir::new("doctor-review7-numbers");
    radiographs(&dir, "1.2.3.700.1", (1..=8).chain(13..=20));
    let json = doctor(dir.path());
    assert_eq!(problems(&json), ["notice numbering_gaps"]);
    assert_eq!(json["verdict_code"], "notice");
    assert!(!asks_for_another_copy(&json));
    let issue = &json["studies"][0]["series"][0]["issues"][0];
    assert_eq!(issue["count"], 4);
    let message = issue["message"].as_str().unwrap();
    assert!(message.contains("9-12"), "{message}");
}

#[test]
fn every_other_slice_missing_is_told() {
    for (thickness, spacing_tag, expected) in [
        (None, None, "notice numbering_gaps"),
        (Some(1.0), None, "notice numbering_gaps"),
        // Contiguous slices may well be all there is.
        (Some(2.0), None, "info numbering_gaps"),
        // Positions say it better.
        (Some(1.0), Some(1.0), "defect missing_slices"),
    ] {
        let dir = TempDir::new("doctor-review7-every-other");
        for number in (0..60).step_by(2) {
            let mut spec = slice(8, 8, number);
            spec.slice_thickness = thickness;
            spec.slice_spacing_hint = spacing_tag;
            dir.write(&format!("IM{number:04}"), &image_bytes(&spec));
        }
        let found = problems(&doctor(dir.path()));
        assert_eq!(found, [expected], "{thickness:?} {spacing_tag:?}");
    }
}

#[test]
fn numbers_with_a_reason_are_not_missing_images() {
    // Blocks numbered from 1001, as in-phase and out-of-phase images.
    let dir = TempDir::new("doctor-review7-blocks");
    radiographs(&dir, "1.2.3.700.1", (1..=6).chain(1001..=1006));
    assert_healthy(&doctor(dir.path()));

    // One count for all the series of the study.
    let dir = TempDir::new("doctor-review7-shared-count");
    radiographs(&dir, "1.2.3.700.1", [1, 2, 5, 6]);
    radiographs(&dir, "1.2.3.700.2", [3, 4, 7]);
    assert_healthy(&doctor(dir.path()));

    // The slices are at even distances: nothing is missing between them.
    let dir = TempDir::new("doctor-review7-even");
    for number in 0..20 {
        let mut spec = slice(8, 8, number);
        spec.instance_number = number as i32 + if number < 9 { 1 } else { 8 };
        dir.write(&format!("IM{number:04}"), &image_bytes(&spec));
    }
    assert_healthy(&doctor(dir.path()));
}

#[test]
fn a_damaged_image_is_not_also_missing() {
    let dir = TempDir::new("doctor-review7-damaged-number");
    radiographs(&dir, "1.2.3.700.1", 1..=8);
    let path = dir.path().join("1.2.3.700.1").join("IM0004");
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, &bytes[..bytes.len() - 60]).unwrap();
    let found = problems(&doctor(dir.path()));
    assert_eq!(found, ["defect truncated_files"]);
}

// M4: files that do not follow the standard but can be read are not damaged.

fn write_with(dir: &TempDir, bytes: impl Fn(&mut ImageSpec) -> Vec<u8>) {
    for number in 0..25 {
        let mut spec = slice(16, 16, number);
        dir.write(&format!("IM{number:04}"), &bytes(&mut spec));
    }
}

/// In Implicit VR Little Endian, with a private element at the end.
fn make_implicit(spec: &mut ImageSpec) {
    spec.syntax = TestSyntax::Implicit;
    spec.extra_elements = [
        (TAG_STUDY_UID, &b"1.2.3.700"[..]),
        (TAG_PATIENT_NAME, b"DOE^JOHN"),
        ((0x0029, 0x1010), &[b'x'; 60]),
    ]
    .map(|(tag, value)| implicit_elem(tag, value))
    .to_vec();
}

fn without(spec: &ImageSpec, tag: Tag) -> Vec<u8> {
    image_bytes_with_tag_replacements(spec, &[(tag, Vec::new())])
}

/// The file with `extra` more bytes of pixels.
fn with_longer_pixels(spec: &ImageSpec, extra: usize) -> Vec<u8> {
    let mut pixels: Vec<u8> = spec
        .samples
        .iter()
        .flat_map(|sample| (*sample as u16).to_le_bytes())
        .collect();
    pixels.resize(pixels.len() + extra, 7);
    let pixels = explicit_elem(TAG_PIXEL_DATA, "OW", &pixels);
    image_bytes_with_tag_replacements(spec, &[(TAG_PIXEL_DATA, pixels)])
}

/// What starts at the data set: no preamble, no file header.
fn without_header(spec: &ImageSpec) -> Vec<u8> {
    let first = if spec.syntax == TestSyntax::Implicit {
        implicit_elem((0x0008, 0x0005), b"ISO_IR 100")
    } else {
        explicit_elem((0x0008, 0x0005), "CS", b"ISO_IR 100")
    };
    [first, image_dataset_bytes(spec)].concat()
}

#[test]
fn files_that_bend_the_standard_are_not_damaged() {
    type Change = fn(&mut ImageSpec) -> Vec<u8>;
    let cases: [(&str, Change, &[&str]); 8] = [
        ("no modality", |spec| without(spec, TAG_MODALITY), &[]),
        ("no series", |spec| without(spec, TAG_SERIES_UID), &[]),
        (
            "high bit",
            |spec| {
                spec.bits_stored = Some(12);
                spec.high_bit = Some(15);
                image_bytes(spec)
            },
            &[],
        ),
        (
            "zero spacing",
            |spec| {
                spec.spacing = [0.0, 0.0];
                image_bytes(spec)
            },
            &["notice no_geometry"],
        ),
        ("longer pixels", |spec| with_longer_pixels(spec, 40), &[]),
        ("no header", |spec| without_header(spec), &[]),
        (
            "no header, implicit",
            |spec| {
                make_implicit(spec);
                without_header(spec)
            },
            &[],
        ),
        (
            "no header nor series",
            |spec| {
                let header = file_meta(spec.syntax.transfer_syntax_uid()).len();
                without(spec, TAG_SERIES_UID).split_off(header)
            },
            &[],
        ),
    ];
    for (name, change, others) in cases {
        let dir = TempDir::new("doctor-review7-odd");
        write_with(&dir, change);
        let json = doctor(dir.path());
        let mut expected = others.to_vec();
        expected.push("notice nonstandard_files");
        assert_eq!(problems(&json), expected, "{name}");
        assert_eq!(json["verdict_code"], "notice", "{name}");
        assert_eq!(json["summary"]["open_image_count"], 25, "{name}");
        assert!(!asks_for_another_copy(&json), "{name}");
        assert_eq!(json["studies"].as_array().unwrap().len(), 1, "{name}");
        let series = json["studies"][0]["series"].as_array().unwrap();
        assert_eq!(series.len(), 1, "{name}");
        assert!(series[0]["thumbnail_data_uri"].is_string(), "{name}");
    }
}

#[test]
fn damage_does_not_pass_for_a_bent_standard() {
    let dir = TempDir::new("doctor-review7-header-hole");
    let mut spec = slice(16, 16, 0);
    make_implicit(&mut spec);
    let bytes = image_bytes(&spec);
    dir.write("IM0001", &bytes);
    assert_healthy(&doctor(dir.path()));
    let name = bytes.windows(8).position(|part| part == b"DOE^JOHN");
    // The hole starts at a data element, as if a sector was lost.
    let hole = name.expect("the name is in the file") - 8;
    dir.write("IM0001", &zero(bytes, hole..hole + 16));
    assert_defect(&doctor(dir.path()), "corrupt_files");

    let dir = TempDir::new("doctor-review7-wrong-rows");
    write_with(&dir, |spec| {
        let bytes = image_bytes(spec);
        spec.rows = 8;
        spec.samples.truncate(8 * 16);
        let half = image_bytes(spec);
        // The header of an image half as tall.
        let mut mixed = half[..half.len() - 8 * 16 * 2 - 4].to_vec();
        mixed.extend(&bytes[bytes.len() - 16 * 16 * 2 - 4..]);
        mixed
    });
    assert_defect(&doctor(dir.path()), "corrupt_files");

    let dir = TempDir::new("doctor-review7-cut-raw");
    write_with(&dir, |spec| {
        let bytes = without_header(spec);
        bytes[..bytes.len() - 100].to_vec()
    });
    assert_defect(&doctor(dir.path()), "truncated_files");
}

#[test]
fn images_without_their_first_bytes_are_a_damaged_study() {
    let dir = TempDir::new("doctor-review7-beheaded");
    write_with(&dir, |spec| image_bytes(spec).split_off(132));
    let json = doctor(dir.path());
    assert_eq!(json["verdict_code"], "unusable", "{}", json["verdict"]);
    assert_defect(&json, "damaged_files");
}

#[test]
fn zeros_after_the_pixels_are_padding() {
    let dir = TempDir::new("doctor-review7-padding");
    write_with(&dir, |spec| {
        let mut bytes = image_bytes(spec);
        bytes.resize(bytes.len().next_multiple_of(2048), 0);
        bytes
    });
    assert_healthy(&doctor(dir.path()));
}

// Minor findings.

/// A study of one series whose person is this one.
fn write_person(dir: &TempDir, study: usize, name: &str, id: &str, born: &str) {
    for number in 0..3 {
        let mut spec = slice(8, 8, number);
        spec.series_uid = format!("1.2.3.71{study}.1");
        spec.extra_elements.clear();
        add_text(&mut spec, TAG_STUDY_UID, "UI", &format!("1.2.3.71{study}"));
        add_text(&mut spec, TAG_PATIENT_NAME, "PN", name);
        add_text(&mut spec, TAG_PATIENT_ID, "LO", id);
        add_text(&mut spec, TAG_PATIENT_BIRTH_DATE, "DA", born);
        dir.write(&format!("{study}/IM{number}"), &image_bytes(&spec));
    }
}

#[test]
fn a_shorter_name_is_not_another_patient() {
    for (a, b, expected) in [
        (("GARCIA^ANA", "", ""), "notice identity_unclear"),
        (("GARCIA^ANA", "2", ""), "notice identity_unclear"),
        (("GARCIA^ANA", "2", "19800101"), "notice identity_unclear"),
        (("GARCIA^ANA", "", "19500101"), "defect multiple_patients"),
        (("GARCIA^EVA", "", ""), "defect multiple_patients"),
        (("GARCIA^EVA", "2", "19800101"), "defect multiple_patients"),
    ]
    .map(|(other, expected)| (("GARCIA LOPEZ^ANA", "1", "19800101"), other, expected))
    {
        let dir = TempDir::new("doctor-review7-short-name");
        // What one of the two does not say is compared with nothing.
        let first = if b.1.is_empty() { "" } else { a.1 };
        let born = if b.2.is_empty() { "" } else { a.2 };
        write_person(&dir, 0, a.0, first, born);
        write_person(&dir, 1, b.0, b.1, b.2);
        assert_eq!(problems(&doctor(dir.path())), [expected], "{b:?}");
    }
}

#[test]
fn numbers_inside_identifiers_are_not_shown() {
    const DOCUMENT: &str = "12345678";
    let dir = TempDir::new("doctor-review7-uid");
    for number in 0..4 {
        let mut spec = slice(8, 8, number);
        spec.series_uid = format!("1.2.840.{DOCUMENT}.2");
        spec.extra_elements.clear();
        let study = format!("1.2.840.{DOCUMENT}.1");
        add_text(&mut spec, TAG_STUDY_UID, "UI", &study);
        let bytes = image_bytes(&spec);
        let bytes = if number == 3 {
            // An unknown compression.
            let syntax = format!("1.2.840.{DOCUMENT}.3");
            let data_set = &bytes[file_meta(spec.syntax.transfer_syntax_uid()).len()..];
            [&file_meta(&syntax), data_set].concat()
        } else {
            bytes
        };
        dir.write(&format!("IM{number}"), &bytes);
    }
    let html = dir.path().with_extension("review7-uid.html");
    for (extra, shown) in [(None, false), (Some("--show-free-text"), true)] {
        let mut args = vec!["doctor".to_string(), dir_arg(dir.path())];
        args.extend(["--out".to_string(), dir_arg(&html)]);
        args.extend(extra.map(str::to_string));
        let output = voxel(&args);
        let page = std::fs::read_to_string(&html).unwrap();
        let _ = std::fs::remove_file(&html);
        let json = String::from_utf8(output.stdout).unwrap();
        assert_eq!(json.contains(DOCUMENT), shown, "{json}");
        assert_eq!(page.contains(DOCUMENT), shown, "{extra:?}");
        assert_eq!(page.contains("UID"), shown, "{extra:?}");
    }
}

#[test]
fn showing_texts_does_not_promise_to_hide_the_name() {
    let dir = TempDir::new("doctor-review7-promise");
    dir.write("IM1", &image_bytes(&slice(8, 8, 0)));
    let json = doctor_with(dir.path(), &["--show-free-text"]);
    let promise = json["disclaimers"]["privacy"].as_str().unwrap();
    assert!(promise.contains("pueden contener el nombre"), "{promise}");
    assert!(!promise.contains("nunca"), "{promise}");
}

/// Names that Windows programs cannot open in the usual way.
#[cfg(windows)]
#[test]
fn files_with_names_that_windows_reserves_are_read() {
    let dir = TempDir::new("doctor-review7-names-windows");
    let verbatim = std::fs::canonicalize(dir.path()).unwrap();
    let names = ["IM0001", "NUL", "IM0003.", "IM0004 "];
    for (number, name) in names.into_iter().enumerate() {
        let bytes = image_bytes(&slice(8, 8, number));
        std::fs::write(verbatim.join(name), bytes).unwrap();
    }
    let json = doctor(dir.path());
    for name in names {
        std::fs::remove_file(verbatim.join(name)).unwrap();
    }
    assert_healthy(&json);
    assert_eq!(json["summary"]["open_image_count"], 4);
}
