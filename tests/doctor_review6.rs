mod common;

use std::path::Path;

use common::cli::{dir_arg, voxel};
use common::doctor::*;
use common::j2k::{j2k_dicom_file, zero_coefficient_codestream};
use common::*;
use serde_json::Value;

fn s(value: &str) -> String {
    value.to_string()
}

fn run_doctor(path: &Path, extra: &[&str]) -> (Value, String, String) {
    let report = path.with_extension("review6-report.html");
    let mut args = vec![s("doctor"), dir_arg(path)];
    args.extend(extra.iter().map(|arg| s(arg)));
    args.push(s("--out"));
    args.push(dir_arg(&report));
    let output = voxel(&args);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let json: Value = serde_json::from_str(&stdout).expect("doctor JSON");
    let html = std::fs::read_to_string(&report).unwrap_or_default();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    (json, html, stderr)
}

fn ct_slice(_uid: &str, study: &str, series: &str, instance: usize, z: f64) -> Vec<u8> {
    let mut spec = ImageSpec::new(series, 4, 4, vec![10 + instance as i32; 16]);
    spec.modality = "CT".to_string();
    spec.ipp = [0.0, 0.0, z];
    spec.instance_number = instance as i32;
    tag_study_and_identity(
        &mut spec,
        study,
        "ORIGINAL\\PRIMARY\\AXIAL",
        "DOE^JOHN",
        "SECRET-ID",
    );
    image_bytes(&spec)
}

fn all_issues_text(json: &Value) -> String {
    let mut text = String::new();
    if let Some(items) = json["issues"].as_array() {
        for item in items {
            text.push_str(item["message"].as_str().unwrap_or(""));
            text.push('\n');
        }
    }
    if let Some(items) = json["media"]["problems"].as_array() {
        for item in items {
            text.push_str(item["message"].as_str().unwrap_or(""));
            text.push('\n');
        }
    }
    if let Some(studies) = json["studies"].as_array() {
        for study in studies {
            if let Some(items) = study["issues"].as_array() {
                for item in items {
                    text.push_str(item["message"].as_str().unwrap_or(""));
                    text.push('\n');
                }
            }
            if let Some(series) = study["series"].as_array() {
                for entry in series {
                    if let Some(items) = entry["issues"].as_array() {
                        for item in items {
                            text.push_str(item["message"].as_str().unwrap_or(""));
                            text.push('\n');
                        }
                    }
                }
            }
        }
    }
    text
}

fn damaged_variants(original: &[u8]) -> [(&'static str, Vec<u8>); 4] {
    [
        ("zeroed", vec![0u8; original.len()]),
        ("empty", Vec::new()),
        ("cut100", original[..100].to_vec()),
        ("nopreamble", original[132..].to_vec()),
    ]
}

#[test]
fn doctor_reports_damaged_files_without_dcm_extension() {
    for (label, damage) in [
        ("zeroed", 0usize),
        ("empty", 1),
        ("cut100", 2),
        ("nopreamble", 3),
    ] {
        let dir = TempDir::new(&format!("doctor-review6-{label}"));
        let mut slices = Vec::new();
        for k in 0..10usize {
            slices.push(ct_slice(
                "1.2.3.10.1",
                "1.2.3.10",
                "1.2.3.10.2",
                k,
                k as f64,
            ));
        }
        let damaged = damaged_variants(&slices[8]);
        let damage_bytes = &damaged[damage].1;
        for (k, bytes) in slices.iter().enumerate() {
            let payload = if k >= 8 { damage_bytes } else { bytes };
            dir.write(&format!("IM{k:04}"), payload);
        }
        let (json, _, _) = run_doctor(dir.path(), &["--lang", "en"]);
        let verdict = json["verdict"].as_str().unwrap_or("").to_lowercase();
        assert!(
            !verdict.contains("complete as far as can be known"),
            "{label}: damaged non-.dcm files must not be ignored: {verdict}"
        );
        assert!(
            verdict.contains("usable with problems") || verdict.contains("cannot be used"),
            "{label}: unexpected verdict: {verdict}"
        );
        assert_eq!(
            json["non_dicom"].as_array().unwrap().len(),
            2,
            "{label}: both damaged files must be classified and reported: {}",
            json["non_dicom"]
        );
        for entry in json["non_dicom"].as_array().unwrap() {
            assert!(
                !entry["category"].as_str().unwrap_or("").is_empty(),
                "{label}: category missing: {entry}"
            );
            assert!(
                !entry["message"].as_str().unwrap_or("").is_empty(),
                "{label}: message missing: {entry}"
            );
        }
        let issues = all_issues_text(&json).to_lowercase();
        assert!(
            (issues.contains("unrecognized")
                || issues.contains("blank")
                || issues.contains("empty")
                || issues.contains("damaged"))
                && issues.contains('2'),
            "{label}: suspicious files must count in issues: {issues}"
        );
        assert!(
            json["request_text"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("2"),
            "{label}: request text must mention the damaged files: {}",
            json["request_text"]
        );
    }
}

#[test]
fn doctor_decodes_every_image_and_reports_progress() {
    let dir = TempDir::new("doctor-review6-decode");
    let good_stream = zero_coefficient_codestream(4, 4, 8);
    let sod = good_stream
        .windows(2)
        .rposition(|pair| pair == [0xFF, 0x93])
        .expect("SOD");
    // Break only the packet data after SOD: the metadata structure still
    // parses, but decoding the pixels fails.
    let mut bad_stream = good_stream.clone();
    let packet_index = sod + 2;
    bad_stream[packet_index] = 0xFF;
    for k in 0..10usize {
        let mut spec = ImageSpec::new("1.2.3.20.2", 4, 4, Vec::new());
        spec.modality = "CT".to_string();
        spec.ipp = [0.0, 0.0, k as f64];
        spec.bits_allocated = 8;
        spec.bits_stored = Some(8);
        spec.high_bit = Some(7);
        spec.instance_number = k as i32;
        tag_study_and_identity(
            &mut spec,
            "1.2.3.20",
            "ORIGINAL\\PRIMARY\\AXIAL",
            "DOE^JOHN",
            "SECRET-ID",
        );
        let stream = if k == 0 { &good_stream } else { &bad_stream };
        let bytes = j2k_dicom_file(&spec, TS_JPEG2000_LOSSLESS, stream);
        dir.write(&format!("IM{k:04}.dcm"), &bytes);
    }
    let (json, _, stderr) = run_doctor(dir.path(), &["--lang", "en"]);
    let verdict = json["verdict"].as_str().unwrap_or("").to_lowercase();
    assert!(
        verdict.contains("usable with problems") || verdict.contains("cannot be used"),
        "corrupt pixel data must change the verdict: {verdict}"
    );
    assert_eq!(
        json["summary"]["open_image_count"], 1,
        "only the decoded image should count as open: {}",
        json["summary"]
    );
    let series = &json["studies"][0]["series"][0];
    assert_eq!(series["readable_image_count"], 1, "{series}");
    assert_eq!(series["image_count"], 10, "{series}");
    assert!(
        series["truncated_or_corrupt_files"].as_u64().unwrap_or(0) >= 9,
        "corrupt pixel files must be reported: {series}"
    );
    let text = all_issues_text(&json).to_lowercase();
    assert!(
        text.contains("corrupt") || text.contains("truncated") || text.contains("damaged"),
        "{text}"
    );
    let stderr_lower = stderr.to_lowercase();
    assert!(
        stderr_lower.contains("decod") && stderr_lower.contains("10"),
        "progress must be shown on stderr: {stderr:?}"
    );
    assert!(
        stderr_lower.contains("1/10") || stderr_lower.contains("10/10"),
        "progress should include counts: {stderr:?}"
    );
}

#[test]
fn doctor_checks_every_dicomdir() {
    let dir = TempDir::new("doctor-review6-multidir");
    for (disc, study, series, base_instance) in [
        (0usize, "1.2.4.1", "1.2.4.2", 0usize),
        (1usize, "1.2.5.1", "1.2.5.2", 10usize),
    ] {
        let mut refs: Vec<(String, &'static str)> = Vec::new();
        for k in 0..6usize {
            let name = format!("IM{k:04}");
            dir.write(
                &format!("disc{disc}/{name}"),
                &ct_slice(series, study, series, base_instance + k, k as f64),
            );
            refs.push((name, "IMAGE"));
        }
        let reference_pairs: Vec<(&str, &str)> = refs
            .iter()
            .map(|(name, kind)| (name.as_str(), *kind))
            .collect();
        dir.write(
            &format!("disc{disc}/DICOMDIR"),
            &dicomdir_bytes(&reference_pairs),
        );
    }
    std::fs::remove_file(dir.path().join("disc1/IM0004")).unwrap();
    std::fs::remove_file(dir.path().join("disc1/IM0005")).unwrap();
    let (json, _, _) = run_doctor(dir.path(), &["--lang", "en"]);
    assert_eq!(
        json["media"]["dicomdir"]["missing_count"], 2,
        "second DICOMDIR must be audited: {}",
        json["media"]["dicomdir"]
    );
    assert_eq!(json["summary"]["dicomdir_missing_count"], 2);
    let issues = all_issues_text(&json).to_lowercase();
    assert!(
        issues.contains("missing") && issues.contains("dicomdir"),
        "missing files from second DICOMDIR must be reported: {issues}"
    );
    let verdict = json["verdict"].as_str().unwrap_or("").to_lowercase();
    assert!(
        !verdict.contains("complete as far as can be known"),
        "{verdict}"
    );
}

#[test]
fn doctor_treats_normal_media_content_as_not_a_problem() {
    let dir = TempDir::new("doctor-review6-normal-cd");
    let mut refs: Vec<(String, &'static str)> = Vec::new();
    for k in 0..10usize {
        let name = format!("IM{k:04}");
        dir.write(
            &name,
            &ct_slice("1.2.3.30.2", "1.2.3.30", "1.2.3.30.2", k, k as f64),
        );
        refs.push((name, "IMAGE"));
    }
    let reference_pairs: Vec<(&str, &str)> = refs
        .iter()
        .map(|(name, kind)| (name.as_str(), *kind))
        .collect();
    dir.write("DICOMDIR", &dicomdir_bytes(&reference_pairs));
    dir.write("VIEWER.EXE", b"MZ\x90\x00viewer");
    dir.write("AUTORUN.INF", b"[autorun]\nopen=VIEWER.EXE\n");
    dir.write("README.TXT", b"normal media readme");
    let (json, _, _) = run_doctor(dir.path(), &["--lang", "en"]);
    let verdict = json["verdict"].as_str().unwrap_or("").to_lowercase();
    assert!(
        verdict.contains("complete as far as can be known"),
        "normal media files must not make the copy defective: {verdict}; problems: {}",
        json["media"]["problems"]
    );
    assert_eq!(
        json["media"]["dicomdir"]["unreferenced_count"], 0,
        "{}",
        json["media"]["dicomdir"]
    );
    assert_eq!(json["media"]["problems"].as_array().unwrap().len(), 0);
    // They are still classified and reported.
    let categories: Vec<&str> = json["non_dicom"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry["category"].as_str())
        .collect();
    assert!(categories.len() >= 3, "{categories:?}");
}

#[test]
fn doctor_reports_multiple_patients_without_identities() {
    let dir = TempDir::new("doctor-review6-patients");
    for k in 0..5usize {
        let mut spec = ImageSpec::new("1.2.3.40.2", 4, 4, vec![1; 16]);
        spec.ipp = [0.0, 0.0, k as f64];
        tag_study_and_identity(
            &mut spec,
            "1.2.3.40",
            "ORIGINAL\\PRIMARY\\AXIAL",
            "ALICE^FIRST",
            "PATIENT-A-ID",
        );
        dir.write(&format!("A{k:04}.dcm"), &image_bytes(&spec));
    }
    for k in 0..5usize {
        let mut spec = ImageSpec::new("1.2.3.41.2", 4, 4, vec![2; 16]);
        spec.ipp = [0.0, 0.0, k as f64];
        tag_study_and_identity(
            &mut spec,
            "1.2.3.41",
            "ORIGINAL\\PRIMARY\\AXIAL",
            "BOB^SECOND",
            "PATIENT-B-ID",
        );
        dir.write(&format!("B{k:04}.dcm"), &image_bytes(&spec));
    }
    let (json, html, _) = run_doctor(dir.path(), &["--lang", "en"]);
    let verdict = json["verdict"].as_str().unwrap_or("").to_lowercase();
    assert!(
        !verdict.contains("complete as far as can be known"),
        "multiple patients must be reported: {verdict}"
    );
    let issues = all_issues_text(&json).to_lowercase();
    assert!(
        issues.contains("more than one patient")
            || issues.contains("multiple patients")
            || issues.contains("different patients"),
        "{issues}"
    );
    let report = serde_json::to_string(&json).unwrap();
    for identity in ["ALICE^FIRST", "PATIENT-A-ID", "BOB^SECOND", "PATIENT-B-ID"] {
        assert!(!report.contains(identity), "leaked identity {identity}");
        assert!(!html.contains(identity), "leaked identity {identity}");
    }
}
