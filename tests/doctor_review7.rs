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
