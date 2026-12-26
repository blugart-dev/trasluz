mod common;

use std::path::Path;

use common::cli::{dir_arg, trasluz, was_done};
use common::doctor::*;
use common::*;
use serde_json::Value;

fn s(value: &str) -> String {
    value.to_string()
}

fn slice(uid: &str, study: &str, image_type: &str, z: f64, patient: &str) -> Vec<u8> {
    let mut spec = ImageSpec::new(
        uid,
        4,
        4,
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
    );
    spec.modality = "CT".to_string();
    spec.spacing = [1.0, 1.0];
    spec.ipp = [0.0, 0.0, z];
    tag_study_and_identity(&mut spec, study, image_type, patient, patient);
    add_text(
        &mut spec,
        TAG_SERIES_DESCRIPTION,
        "LO",
        "SECRET SERIES DESC",
    );
    image_bytes(&spec)
}

fn doctor(dir: &Path, extra: &[&str]) -> (Value, String, std::process::Output) {
    let report_path = dir.join(report_name(dir));
    let mut args = vec![s("doctor"), dir_arg(dir)];
    args.extend(extra.iter().map(|arg| s(arg)));
    args.push(s("--out"));
    args.push(dir_arg(&report_path));
    let output = trasluz(&args);
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let json: Value = if was_done(&output) {
        serde_json::from_str(&stdout).expect("doctor JSON")
    } else {
        Value::Null
    };
    let html = std::fs::read_to_string(&report_path).unwrap_or_default();
    (json, html, output)
}

fn report_name(dir: &Path) -> String {
    let file_name = dir.file_name().unwrap().to_string_lossy();
    format!("{file_name}-report.html")
}

#[test]
fn doctor_reports_health_recommendations_thumbnail_and_request() {
    let dir = TempDir::new("doctor-full");
    for k in 0..4usize {
        let z = if k < 2 { k as f64 } else { k as f64 + 1.0 };
        let bytes = slice(
            "1.2.3.10.1",
            "1.2.3.10",
            "ORIGINAL\\PRIMARY\\AXIAL",
            z,
            "DOE^JOHN",
        );
        dir.write(&format!("DICOM/good_{k}.dcm"), &bytes);
    }
    // Duplicate slice with different pixels is included as a separate file in
    // the same series; it makes the series inconsistent.
    let mut dup = ImageSpec::new("1.2.3.10.1", 4, 4, vec![20; 16]);
    dup.ipp = [0.0, 0.0, 1.0];
    tag_study_and_identity(
        &mut dup,
        "1.2.3.10",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "DOE^JOHN",
        "DOE^JOHN",
    );
    dir.write("DICOM/dup.dcm", &image_bytes(&dup));
    let single = slice(
        "1.2.3.10.2",
        "1.2.3.10",
        "ORIGINAL\\PRIMARY\\LOCALIZER",
        0.0,
        "DOE^JOHN",
    );
    dir.write("DICOM/localizer.dcm", &single);
    let derived = slice(
        "1.2.3.10.3",
        "1.2.3.10",
        "DERIVED\\SECONDARY\\AXIAL",
        0.0,
        "DOE^JOHN",
    );
    dir.write("DICOM/derived0.dcm", &derived);
    let derived2 = slice(
        "1.2.3.10.3",
        "1.2.3.10",
        "DERIVED\\SECONDARY\\AXIAL",
        2.0,
        "DOE^JOHN",
    );
    dir.write("DICOM/derived1.dcm", &derived2);
    let single_img = slice(
        "1.2.3.10.4",
        "1.2.3.10",
        "ORIGINAL\\PRIMARY\\AXIAL",
        0.0,
        "DOE^JOHN",
    );
    dir.write("DICOM/single.dcm", &single_img);

    // Truncated file in another series.
    let mut truncated = slice(
        "1.2.3.10.5",
        "1.2.3.10",
        "ORIGINAL\\PRIMARY\\AXIAL",
        0.0,
        "DOE^JOHN",
    );
    truncated.truncate(truncated.len() - 12);
    dir.write("DICOM/truncated.dcm", &truncated);

    // Unsupported compression by name.
    let ts_uid = "1.2.840.10008.1.2.4.92";
    let mut compressed_spec = ImageSpec::new("1.2.3.10.6", 2, 2, vec![1, 2, 3, 4]);
    compressed_spec.ipp = [0.0, 0.0, 0.0];
    tag_study_and_identity(
        &mut compressed_spec,
        "1.2.3.10",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "DOE^JOHN",
        "DOE^JOHN",
    );
    let mut compressed = file_meta(ts_uid);
    compressed.extend_from_slice(&image_dataset_bytes(&compressed_spec));
    dir.write("DICOM/compressed.dcm", &compressed);

    // Identity inconsistency within the same study (different patient ID).
    let mut mixed = ImageSpec::new("1.2.3.10.7", 2, 2, vec![4, 3, 2, 1]);
    mixed.ipp = [0.0, 0.0, 0.0];
    mixed.modality = "MR".to_string();
    tag_study_and_identity(
        &mut mixed,
        "1.2.3.10",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "OTHER^PATIENT",
        "OTHER-ID-555",
    );
    dir.write("DICOM/mixed.dcm", &image_bytes(&mixed));

    dir.write("viewer.exe", b"MZ\x90\x00viewer");
    dir.write("notes.pdf", b"%PDF-1.4\nhello");
    dir.write("photo.jpg", b"\xFF\xD8\xFF\xE0jpeg");
    dir.write("readme.txt", b"hello");
    dir.write(
        "DICOMDIR",
        &dicomdir_bytes(&[
            ("DICOM\\good_0.dcm", "IMAGE"),
            ("DICOM\\missing.dcm", "IMAGE"),
        ]),
    );

    let (json, html, output) = doctor(dir.path(), &["--lang", "en"]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(json["language"], "en");
    assert_eq!(json["completeness"], "unknown");
    let text = serde_json::to_string(&json).unwrap();
    for secret in [
        "DOE^JOHN",
        "OTHER^PATIENT",
        "OTHER-ID-555",
        "SECRET SERIES DESC",
        "ACC-SECRET",
    ] {
        assert!(
            !text.contains(secret),
            "doctor JSON leaked {secret:?}: {text}"
        );
        assert!(!html.contains(secret), "doctor HTML leaked {secret:?}");
    }
    let studies = json["studies"].as_array().expect("studies");
    assert_eq!(studies.len(), 1, "one study expected: {studies:?}");
    let study = &studies[0];
    assert_eq!(study["identity_inconsistent"], true, "{study:?}");
    let series = study["series"].as_array().expect("series");
    assert!(series.len() >= 5, "series: {series:?}");

    // Two different images at one position: readable, but not a 3D series.
    let unordered = series
        .iter()
        .find(|entry| entry["role"] == "Images without 3D order")
        .unwrap_or_else(|| panic!("ambiguous series missing: {series:?}"));
    assert_eq!(unordered["use_for_3d"], false);
    assert_eq!(unordered["images_without_geometry"], 0);
    assert!(
        unordered["issues"][1]["message"]
            .as_str()
            .unwrap()
            .contains("same position")
    );
    assert!(
        series
            .iter()
            .any(|entry| entry["role"] == "Localizer" && entry["use_for_3d"] == false),
        "localizer classification missing: {series:?}"
    );
    assert!(
        series
            .iter()
            .any(|entry| entry["role"] == "Derived series" && entry["use_for_3d"] == false),
        "derived classification missing: {series:?}"
    );
    assert!(
        series
            .iter()
            .any(|entry| entry["role"] == "Single image" && entry["use_for_3d"] == false),
        "single image classification missing: {series:?}"
    );
    assert!(
        series.iter().any(|entry| {
            entry["unsupported_compression"]
                .as_array()
                .is_some_and(|values| {
                    values
                        .iter()
                        .any(|v| v.as_str().unwrap_or("").contains("JPEG 2000"))
                })
        }),
        "unsupported compression name missing: {series:?}"
    );
    assert!(
        series
            .iter()
            .any(|entry| entry["truncated_or_corrupt_files"].as_u64().unwrap_or(0) > 0),
        "truncated/corrupt signal missing: {series:?}"
    );
    assert!(
        json["non_dicom"].as_array().is_some_and(|items| [
            "viewer or executable",
            "PDF document",
            "JPEG image"
        ]
        .iter()
        .all(|kind| { items.iter().any(|item| item["category"] == *kind) })),
        "non-DICOM categories missing: {}",
        json["non_dicom"]
    );
    let dicomdir = &json["media"]["dicomdir"];
    assert_eq!(dicomdir["present"], true);
    assert_eq!(
        dicomdir["missing"].as_array().unwrap().len(),
        1,
        "{dicomdir}"
    );
    assert!(
        !dicomdir["unreferenced"].as_array().unwrap().is_empty(),
        "{dicomdir}"
    );
    let request = json["request_text"].as_str().expect("request text");
    assert!(request.to_lowercase().contains("missing"), "{request}");
    assert!(
        request.to_lowercase().contains("corrupt") || request.to_lowercase().contains("truncated"),
        "{request}"
    );
    // A format Trasluz cannot read is not the clinic's fault.
    assert!(!request.to_lowercase().contains("jpeg 2000"), "{request}");
    assert!(
        !request.contains("DOE") && !request.contains("OTHER"),
        "{request}"
    );
    assert!(
        json["thumbnails_warning"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("burned-in"),
        "{}",
        json["thumbnails_warning"]
    );
    assert!(
        series.iter().any(|entry| entry["thumbnail_data_uri"]
            .as_str()
            .is_some_and(|uri| uri.starts_with("data:image/png;base64,"))),
        "no series thumbnail: {series:?}"
    );
    assert!(html.contains("<!doctype html>") || html.contains("<!DOCTYPE html>"));
    assert!(html.contains("viewport"), "HTML must be phone-readable");
    assert!(
        html.contains("data:image/png;base64,"),
        "HTML must embed thumbnail"
    );
    assert!(
        html.to_lowercase().contains("burned-in"),
        "thumbnail warning missing in HTML"
    );
    assert!(
        !html.contains("<script>alert"),
        "HTML must escape free text"
    );
    assert!(html.contains("copy-request"), "copy button missing");
    assert!(
        !html.contains("http://") && !html.contains("https://"),
        "HTML must be self-contained"
    );
    assert!(
        html.contains("<!doctype") || html.contains("<!DOCTYPE"),
        "html: {html:?}"
    );
}

#[test]
fn doctor_in_spanish_accepts_show_free_text() {
    let dir = TempDir::new("doctor-es");
    let mut spec = ImageSpec::new("1.2.3.20.1", 2, 2, vec![1, 2, 3, 4]);
    spec.ipp = [0.0, 0.0, 0.0];
    tag_study_and_identity(
        &mut spec,
        "1.2.3.20",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "SECRET^NAME",
        "SECRET-ID",
    );
    add_text(
        &mut spec,
        TAG_STUDY_DESCRIPTION,
        "LO",
        "<script>alert(1)</script>",
    );
    dir.write("one.dcm", &image_bytes(&spec));
    let mut second = ImageSpec::new("1.2.3.20.1", 2, 2, vec![4, 3, 2, 1]);
    second.ipp = [0.0, 0.0, 1.0];
    tag_study_and_identity(
        &mut second,
        "1.2.3.20",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "OTHER^SECRET",
        "OTHER-SECRET-ID",
    );
    dir.write("two.dcm", &image_bytes(&second));
    let report_path = dir.path().join("es-report.html");
    let output = trasluz(&[
        s("doctor"),
        dir_arg(dir.path()),
        s("--out"),
        dir_arg(&report_path),
        s("--show-free-text"),
        s("--lang"),
        s("es"),
    ]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(json["language"], "es");
    let text = serde_json::to_string(&json).unwrap();
    assert!(
        !text.contains("SECRET^NAME")
            && !text.contains("SECRET-ID")
            && !text.contains("OTHER^SECRET")
            && !text.contains("OTHER-SECRET-ID")
    );
    assert_eq!(json["studies"][0]["identity_inconsistent"], true);
    let summary_text = json["summary"]["headline"].as_str().unwrap_or("");
    assert!(
        summary_text.to_lowercase().contains("estudio")
            || summary_text.to_lowercase().contains("serie"),
        "Spanish headline expected: {summary_text}"
    );
    let html = std::fs::read_to_string(&report_path).unwrap();
    assert!(
        html.contains("&#60;script&#62;")
            || html.contains("&lt;script&gt;")
            || !html.contains("<script>alert")
    );
    assert!(!html.contains("SECRET^NAME") && !html.contains("OTHER^SECRET"));
    assert!(html.contains("lang=\"es\""));
    assert!(html.to_lowercase().contains("quemado") || html.to_lowercase().contains("texto"));
    // Invalid language is a usage error.
    let bad = trasluz(&[
        s("doctor"),
        dir_arg(dir.path()),
        s("--lang"),
        s("xx"),
        s("--out"),
        dir_arg(&report_path),
    ]);
    assert!(!bad.status.success());
}

#[test]
fn doctor_recommends_clean_3d_and_reports_spacing_and_duplicates() {
    let dir = TempDir::new("doctor-spacing");
    // Clean two-slice primary series.
    for k in 0..2usize {
        let mut spec = ImageSpec::new("1.2.3.60.1", 2, 2, vec![1, 2, 3, 4]);
        spec.ipp = [0.0, 0.0, k as f64];
        tag_study_and_identity(
            &mut spec,
            "1.2.3.60",
            "ORIGINAL\\PRIMARY\\AXIAL",
            "A^B",
            "ID-A",
        );
        dir.write(&format!("clean_{k}.dcm"), &image_bytes(&spec));
    }
    // Missing one slice between observed positions (z = 0, 1, 3, 4).
    for (index, z) in [0.0, 1.0, 3.0, 4.0].into_iter().enumerate() {
        let mut spec = ImageSpec::new("1.2.3.60.2", 2, 2, vec![5, 6, 7, 8]);
        spec.ipp = [0.0, 0.0, z];
        tag_study_and_identity(
            &mut spec,
            "1.2.3.60",
            "ORIGINAL\\PRIMARY\\AXIAL",
            "A^B",
            "ID-A",
        );
        dir.write(&format!("gap_{index}.dcm"), &image_bytes(&spec));
    }
    // Irregular spacing (z = 0, 1, 2.5).
    for (index, z) in [0.0, 1.0, 2.5].into_iter().enumerate() {
        let mut spec = ImageSpec::new("1.2.3.60.3", 2, 2, vec![9, 10, 11, 12]);
        spec.ipp = [0.0, 0.0, z];
        tag_study_and_identity(
            &mut spec,
            "1.2.3.60",
            "ORIGINAL\\PRIMARY\\AXIAL",
            "A^B",
            "ID-A",
        );
        dir.write(&format!("irregular_{index}.dcm"), &image_bytes(&spec));
    }
    // Exact duplicate slice at z=0 plus one unique slice at z=1.
    let mut dup_spec = ImageSpec::new("1.2.3.60.4", 2, 2, vec![21, 22, 23, 24]);
    dup_spec.ipp = [0.0, 0.0, 0.0];
    tag_study_and_identity(
        &mut dup_spec,
        "1.2.3.60",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "A^B",
        "ID-A",
    );
    let dup_bytes = image_bytes(&dup_spec);
    dir.write("dup_a.dcm", &dup_bytes);
    dir.write("dup_b.dcm", &dup_bytes);
    let mut dup_spec2 = dup_spec.clone();
    dup_spec2.ipp = [0.0, 0.0, 1.0];
    dir.write("dup_c.dcm", &image_bytes(&dup_spec2));

    let (json, _, output) = doctor(dir.path(), &["--lang", "en", "--show-free-text"]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let series = json["studies"][0]["series"].as_array().unwrap();
    let clean_id = series
        .iter()
        .find(|entry| entry["uid"] == "1.2.3.60.1")
        .expect("clean series")["series_id"]
        .as_str()
        .unwrap()
        .to_string();
    let clean = series
        .iter()
        .find(|entry| entry["uid"] == "1.2.3.60.1")
        .unwrap();
    assert_eq!(clean["role"], "3D volume", "{clean:?}");
    assert_eq!(clean["use_for_3d"], true, "{clean:?}");
    assert_eq!(clean["preferred_for_3d"], true, "{clean:?}");
    assert_eq!(clean["usable"], true);
    assert!(
        json["recommended_for_3d_series"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id == &serde_json::json!(clean_id))
    );
    let gap = series
        .iter()
        .find(|entry| entry["uid"] == "1.2.3.60.2")
        .unwrap();
    assert_eq!(gap["missing_slices"], 1, "{gap:?}");
    assert!(
        gap["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["message"].as_str().unwrap_or("").contains("missing"))
    );
    let irregular = series
        .iter()
        .find(|entry| entry["uid"] == "1.2.3.60.3")
        .unwrap();
    assert_eq!(irregular["irregular_spacing"], true, "{irregular:?}");
    let duplicate = series
        .iter()
        .find(|entry| entry["uid"] == "1.2.3.60.4")
        .unwrap();
    assert!(
        duplicate["duplicate_slices"].as_u64().unwrap_or(0) >= 1,
        "{duplicate:?}"
    );
    assert_eq!(duplicate["usable"], true, "{duplicate:?}");
    let request = json["request_text"].as_str().unwrap().to_lowercase();
    assert!(request.contains("missing"), "{request}");
    assert!(request.contains("irregular"), "{request}");
    // An identical duplicate does no harm.
    assert!(!request.contains("duplicate"), "{request}");
}

#[test]
fn doctor_dicomdir_default_output_hides_referenced_file_names() {
    let dir = TempDir::new("doctor-dicomdir-private");
    let mut spec = ImageSpec::new("1.2.3.70.1", 2, 2, vec![1, 2, 3, 4]);
    spec.ipp = [0.0, 0.0, 0.0];
    tag_study_and_identity(
        &mut spec,
        "1.2.3.70",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "A^B",
        "ID-A",
    );
    dir.write("DICOM/IM_0001", &image_bytes(&spec));
    dir.write(
        "DICOMDIR",
        &dicomdir_bytes(&[
            ("DICOM\\IM_0001", "IMAGE"),
            ("DICOM\\PRIVATE_NAME_MISSING.dcm", "IMAGE"),
        ]),
    );
    let (json, html, output) = doctor(dir.path(), &["--lang", "en"]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = serde_json::to_string(&json).unwrap();
    assert!(!text.contains("PRIVATE_NAME_MISSING"));
    assert!(!html.contains("PRIVATE_NAME_MISSING"));
    let missing = json["media"]["dicomdir"]["missing"].as_array().unwrap();
    assert_eq!(missing.len(), 1);
    assert!(missing[0].get("file").is_none());
}

#[test]
fn doctor_reads_zip_in_memory_and_rejects_path_traversal() {
    let dir = TempDir::new("doctor-zip");
    let mut spec = ImageSpec::new("1.2.3.30.1", 2, 2, vec![5, 6, 7, 8]);
    spec.ipp = [0.0, 0.0, 0.0];
    tag_study_and_identity(
        &mut spec,
        "1.2.3.30",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "SECRET^ZIP",
        "SECRET-ZIP-ID",
    );
    let dcm = image_bytes(&spec);
    let archive = zip_bytes(&[
        ("STUDY/one.dcm", &dcm, ZipMethod::Deflate),
        ("../outside.dcm", &dcm, ZipMethod::Deflate),
        ("STUDY/readme.pdf", b"%PDF-1.4", ZipMethod::Stored),
    ]);
    let zip_path = dir.write("disc.zip", &archive);
    let report_path = dir.path().join("zip-report.html");
    let output = trasluz(&[
        s("doctor"),
        dir_arg(&zip_path),
        s("--lang"),
        s("en"),
        s("--out"),
        dir_arg(&report_path),
    ]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(json["input"]["kind"], "zip");
    let text = serde_json::to_string(&json).unwrap();
    assert!(!text.contains("SECRET^ZIP") && !text.contains("SECRET-ZIP-ID"));
    assert!(
        json["media"]["zip"]["unsafe_entries"]
            .as_array()
            .is_some_and(|items| items.len() == 1),
        "unsafe zip entry must be reported: {}",
        json["media"]["zip"]
    );
    assert!(!dir.path().join("../outside.dcm").exists());
    assert_eq!(json["studies"].as_array().unwrap().len(), 1, "{json}");
    assert!(
        json["studies"][0]["series"][0]["thumbnail_data_uri"]
            .as_str()
            .is_some_and(|uri| uri.starts_with("data:image/png;base64,"))
    );
}

#[test]
fn doctor_reports_dicomdir_missing_unreferenced_and_missing_geometry() {
    let dir = TempDir::new("doctor-dicomdir");
    let mut good = ImageSpec::new("1.2.3.40.1", 2, 2, vec![1, 2, 3, 4]);
    good.ipp = [0.0, 0.0, 0.0];
    tag_study_and_identity(
        &mut good,
        "1.2.3.40",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "A^B",
        "ID-A",
    );
    dir.write("DICOM/IM_0001", &image_bytes(&good));
    let mut extra = good.clone();
    extra.series_uid = "1.2.3.40.2".to_string();
    dir.write("DICOM/EXTRA.dcm", &image_bytes(&extra));
    // A grayscale image with geometry removed: omit IPP by replacing the
    // element with an empty value.
    let mut no_geom = ImageSpec::new("1.2.3.40.3", 2, 2, vec![9, 8, 7, 6]);
    tag_study_and_identity(
        &mut no_geom,
        "1.2.3.40",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "A^B",
        "ID-A",
    );
    let no_geom_bytes = image_bytes_with_tag_replacements(
        &no_geom,
        &[(TAG_IPP, explicit_elem(TAG_IPP, "DS", b""))],
    );
    dir.write("DICOM/NO_GEOM.dcm", &no_geom_bytes);
    dir.write(
        "DICOMDIR",
        &dicomdir_bytes(&[
            ("DICOM\\IM_0001", "IMAGE"),
            ("DICOM\\MISSING_0002", "IMAGE"),
        ]),
    );
    let report_path = dir.path().join("d-report.html");
    let output = trasluz(&[
        s("doctor"),
        dir_arg(dir.path()),
        s("--lang"),
        s("en"),
        s("--show-free-text"),
        s("--out"),
        dir_arg(&report_path),
    ]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    let dicomdir = &json["media"]["dicomdir"];
    assert_eq!(dicomdir["present"], true);
    let missing = dicomdir["missing"].as_array().unwrap();
    assert_eq!(missing.len(), 1, "{dicomdir}");
    assert_eq!(missing[0]["file"], "DICOM/MISSING_0002");
    let unreferenced = dicomdir["unreferenced"].as_array().unwrap();
    assert!(
        unreferenced
            .iter()
            .any(|entry| entry["file"] == "DICOM/EXTRA.dcm"),
        "{dicomdir}"
    );
    let series = json["studies"][0]["series"].as_array().unwrap();
    let no_geom_series = series
        .iter()
        .find(|entry| entry["images_without_geometry"].as_u64().unwrap_or(0) > 0)
        .expect("no-geometry series");
    // It can be viewed, though not used in 3D.
    assert_eq!(no_geom_series["usable"], true);
    assert_eq!(no_geom_series["use_for_3d"], false);
    assert_eq!(no_geom_series["geometry_available"], false);
    assert!(
        no_geom_series["issues"][0]["message"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("geometry")
    );
    assert!(
        json["summary"]["headline"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("study")
    );
    // Never claim completeness.
    let report_text = serde_json::to_string(&json).unwrap().to_lowercase();
    assert!(!report_text.contains("\"complete\":true"));
    assert!(
        report_text.contains("completeness cannot") || report_text.contains("cannot be determined")
    );
}

#[test]
fn doctor_mcp_tool_matches_health_check_and_privacy() {
    let root = TempDir::new("doctor-mcp");
    let mut good = ImageSpec::new("1.2.3.50.1", 2, 2, vec![1, 2, 3, 4]);
    good.ipp = [0.0, 0.0, 0.0];
    tag_study_and_identity(
        &mut good,
        "1.2.3.50",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "MCP^SECRET",
        "MCP-ID-123",
    );
    add_text(&mut good, TAG_SERIES_DESCRIPTION, "LO", "MCP SECRET DESC");
    root.write("mcpcases/one.dcm", &image_bytes(&good));
    root.write("mcpcases/secret-name.pdf", b"%PDF-1.4");
    let mut session = common::mcp::Session::start(root.path());
    session.initialize();
    let result = session.call_tool(
        "doctor",
        serde_json::json!({"directory": "mcpcases", "lang": "en"}),
    );
    assert!(result.get("isError").is_none(), "{result:?}");
    let raw = result.to_string() + &session.last_raw;
    for secret in [
        "MCP^SECRET",
        "MCP-ID-123",
        "MCP SECRET DESC",
        "mcpcases",
        "secret-name",
    ] {
        assert!(!raw.contains(secret), "MCP doctor leaked {secret:?}: {raw}");
    }
    let payload = common::mcp::content_json(&result);
    assert_eq!(payload["language"], "en");
    assert_eq!(payload["completeness"], "unknown");
    assert_eq!(payload["studies"].as_array().unwrap().len(), 1, "{payload}");
    assert_eq!(payload["verdict_code"], "ok", "{payload}");
    assert_eq!(payload["request_text"], "");
    // Neither the page nor the pictures, which are most of it, unless asked.
    assert!(payload["html_report"].is_null());
    assert!(!raw.contains("data:image"), "{raw}");
    let mut asked = |more: Value| {
        let mut args = serde_json::json!({"directory": "mcpcases"});
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        common::mcp::content_json(&session.call_tool("doctor", args))
    };
    let picture =
        |payload: &Value| payload["studies"][0]["series"][0]["thumbnail_data_uri"].is_string();
    let page = |payload: &Value| payload["html_report"].as_str().map(str::to_string);
    let html = asked(serde_json::json!({"include_html": true}));
    assert!(!picture(&html));
    assert!(!page(&html).unwrap().contains("data:image/png;base64,"));
    let pictures = asked(serde_json::json!({"include_thumbnails": true}));
    assert!(picture(&pictures) && page(&pictures).is_none());
    let both = asked(serde_json::json!({"include_thumbnails": true, "include_html": true}));
    assert!(picture(&both));
    assert!(page(&both).unwrap().contains("data:image/png;base64,"));
    // Same check as CLI for the same directory.
    let report_path = root.path().join("mcp-cli.html");
    let cli = trasluz(&[
        s("doctor"),
        dir_arg(&root.path().join("mcpcases")),
        s("--lang"),
        s("en"),
        s("--out"),
        dir_arg(&report_path),
    ]);
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let cli_json: Value = serde_json::from_slice(&cli.stdout).expect("CLI JSON");
    assert_eq!(
        payload["summary"]["series_count"],
        cli_json["summary"]["series_count"]
    );
    assert_eq!(
        payload["studies"].as_array().unwrap().len(),
        cli_json["studies"].as_array().unwrap().len()
    );
    assert_eq!(payload["request_text"], cli_json["request_text"]);
    session.finish();
}
