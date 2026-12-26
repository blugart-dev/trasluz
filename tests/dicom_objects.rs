mod common;

use std::ffi::OsStr;
use std::io::Write;

use common::cli::{out_arg, series_json, trasluz_os};
use common::*;
use serde_json::Value;
use trasluz::dicom::parse_dicom;
use trasluz::volume::scan_directory;

const UID: &str = "1.2.826.0.1.3680043.8.498.1200.1";
const TAG_WINDOW_CENTER: Tag = (0x0028, 0x1050);
const TAG_WINDOW_WIDTH: Tag = (0x0028, 0x1051);
const TAG_ECHO_TIME: Tag = (0x0018, 0x0081);
const TAG_SOP_CLASS_UID: Tag = (0x0008, 0x0016);
const TAG_SOP_INSTANCE_UID: Tag = (0x0008, 0x0018);
#[test]
fn multi_valued_window_uses_first_pair() {
    let mut spec = slice_spec(UID, 1, 1, vec![1], [0.0, 0.0, 0.0]);
    extra_text(&mut spec, TAG_WINDOW_CENTER, "DS", "40\\50");
    extra_text(&mut spec, TAG_WINDOW_WIDTH, "DS", "400\\500");
    let image = parse_dicom(&image_bytes(&spec)).expect("multi-valued window must parse");
    assert_eq!(image.window_center, Some(40.0));
    assert_eq!(image.window_width, Some(400.0));
}

#[test]
fn malformed_optional_display_values_are_ignored_with_warning() {
    let dir = TempDir::new("optional");
    for (index, z) in [0.0, 1.0, 2.0].into_iter().enumerate() {
        let mut spec = slice_spec(UID, 1, 1, vec![index as i32 + 1], [0.0, 0.0, z]);
        extra_text(&mut spec, TAG_WINDOW_CENTER, "DS", "not-a-number");
        extra_text(&mut spec, TAG_WINDOW_WIDTH, "DS", "400");
        extra_text(&mut spec, TAG_ECHO_TIME, "DS", "bad");
        dir.write(&format!("slice_{index}.dcm"), &image_bytes(&spec));
    }
    let parsed = series_json(dir.path());
    let series = parsed["series"].as_array().expect("series");
    assert_eq!(
        series.len(),
        1,
        "malformed optional values must not reject: {parsed}"
    );
    assert_eq!(series[0]["slices"], 3);
    let warnings = series[0]["warnings"].as_array().expect("warnings");
    assert!(
        warnings
            .iter()
            .any(|warning| warning.as_str().unwrap().contains("WindowCenter")),
        "warnings should mention ignored WindowCenter: {warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning.as_str().unwrap().contains("EchoTime")),
        "warnings should mention ignored EchoTime: {warnings:?}"
    );
}

fn non_image_object(uid: &str, sop_class: &str, modality: &str) -> Vec<u8> {
    let mut bytes = file_meta(TS_EXPLICIT_LE);
    bytes.extend_from_slice(&explicit_elem(
        TAG_SOP_CLASS_UID,
        "UI",
        sop_class.as_bytes(),
    ));
    bytes.extend_from_slice(&explicit_elem(TAG_SOP_INSTANCE_UID, "UI", b"1.2.3.4.5"));
    bytes.extend_from_slice(&explicit_elem((0x0020, 0x000E), "UI", uid.as_bytes()));
    bytes.extend_from_slice(&explicit_elem((0x0008, 0x0060), "CS", modality.as_bytes()));
    bytes
}

#[test]
fn private_sop_class_object_without_pixel_data_is_skipped_on_its_own() {
    let dir = TempDir::new("private_sop");
    for (index, z) in [0.0, 2.0].into_iter().enumerate() {
        let spec = slice_spec(UID, 2, 2, vec![index as i32 + 1; 4], [0.0, 0.0, z]);
        dir.write(&format!("image_{index}.dcm"), &image_bytes(&spec));
    }
    let mut private_spec = slice_spec(UID, 2, 2, Vec::new(), [0.0, 0.0, 0.0]);
    private_spec.modality = "MR".to_string();
    let mut private = file_meta(TS_EXPLICIT_LE);
    private.extend_from_slice(&metadata_dataset_bytes(&private_spec));
    private.extend_from_slice(&explicit_elem(
        TAG_SOP_CLASS_UID,
        "UI",
        b"1.3.46.670589.11.0.0.12.2",
    ));
    dir.write("private_object.dcm", &private);

    let parsed = series_json(dir.path());
    let series = parsed["series"].as_array().expect("series");
    assert_eq!(
        series.len(),
        1,
        "private non-image object must not poison the image series: {parsed}"
    );
    assert_eq!(series[0]["uid"], UID);
    assert_eq!(series[0]["slices"], 2);
    let skipped = parsed["skipped"].as_array().expect("skipped");
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    assert_eq!(skipped[0]["file"], "private_object.dcm");
    assert!(skipped[0].get("uid").is_none(), "{skipped:?}");
    assert!(
        skipped[0]["reason"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("imagedata")
            || skipped[0]["reason"]
                .as_str()
                .unwrap()
                .to_lowercase()
                .contains("pixeldata")
            || skipped[0]["reason"]
                .as_str()
                .unwrap()
                .to_lowercase()
                .contains("image")
    );
    let output = trasluz_os(&[
        OsStr::new("probe"),
        out_arg(dir.path()),
        OsStr::new("--series"),
        OsStr::new(UID),
        OsStr::new("--voxel"),
        OsStr::new("0,0,1"),
    ]);
    assert!(
        output.status.success(),
        "probe after skipping private object failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let probe: Value = serde_json::from_slice(&output.stdout).expect("probe JSON");
    assert_eq!(probe["value"], 2.0);
}

#[test]
fn non_image_object_sharing_series_uid_is_skipped_individually() {
    let dir = TempDir::new("non_image");
    for (index, z) in [0.0, 2.0].into_iter().enumerate() {
        let spec = slice_spec(UID, 1, 1, vec![index as i32 + 1], [0.0, 0.0, z]);
        dir.write(&format!("image_{index}.dcm"), &image_bytes(&spec));
    }
    dir.write(
        "presentation.dcm",
        &non_image_object(UID, "1.2.840.10008.5.1.4.1.1.11.1", "PR"),
    );
    dir.write(
        "rawdata.dcm",
        &non_image_object(UID, "1.2.840.10008.5.1.4.1.1.66", "OT"),
    );

    let parsed = series_json(dir.path());
    let series = parsed["series"].as_array().expect("series");
    assert_eq!(series.len(), 1, "image series must survive: {parsed}");
    assert_eq!(series[0]["uid"], UID);
    assert_eq!(series[0]["slices"], 2);
    let skipped = parsed["skipped"].as_array().expect("skipped");
    let file_names: Vec<&str> = skipped
        .iter()
        .filter_map(|entry| entry["file"].as_str())
        .collect();
    assert_eq!(file_names, vec!["presentation.dcm", "rawdata.dcm"]);
    assert!(
        skipped.iter().all(|entry| entry.get("uid").is_none()),
        "non-image objects must not poison the UID: {skipped:?}"
    );
    assert!(
        !skipped.iter().any(|entry| entry.get("uid").is_some()),
        "no series-level skip expected: {skipped:?}"
    );

    let output = trasluz_os(&[
        OsStr::new("probe"),
        out_arg(dir.path()),
        OsStr::new("--series"),
        OsStr::new(UID),
        OsStr::new("--voxel"),
        OsStr::new("0,0,1"),
    ]);
    assert!(
        output.status.success(),
        "probe selection failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let probe: Value = serde_json::from_slice(&output.stdout).expect("probe JSON");
    assert_eq!(probe["value"], 2.0);
}

#[test]
fn scanning_checks_preamble_before_reading_and_bounds_file_size() {
    let root = TempDir::new("huge_files");
    let uid = "1.2.3.9906.1";
    for k in 0..2usize {
        let mut spec = ImageSpec::new(uid, 2, 2, vec![5 + k as i32; 4]);
        spec.ipp = [0.0, 0.0, k as f64];
        spec.slice_spacing_hint = Some(1.0);
        root.write(&format!("huge/good_{k}.dcm"), &image_bytes(&spec));
    }
    let stray_path = root.path().join("huge/stray_1_5gb.bin");
    let stray = std::fs::File::create(&stray_path).expect("create stray huge file");
    stray
        .set_len(1_500_000_000)
        .expect("sparse stray huge file size");
    drop(stray);
    let fake_path = root.path().join("huge/fake_1_5gb.dcm");
    let mut fake = std::fs::File::create(&fake_path).expect("create fake huge DICOM");
    fake.write_all(&preamble_dicm())
        .expect("write preamble/magic");
    fake.set_len(1_500_000_000)
        .expect("sparse fake huge DICOM size");
    drop(fake);

    let scan = scan_directory(&root.path().join("huge")).expect("scan directory with huge files");
    assert_eq!(
        scan.volumes.len(),
        1,
        "good series must survive huge skipped files: {:?}",
        scan.skipped
    );
    let stray_entry = scan
        .skipped
        .iter()
        .find(|entry| entry.file.as_deref() == Some("stray_1_5gb.bin"))
        .expect("stray file should be reported skipped");
    let stray_reason = stray_entry.reason.to_lowercase();
    assert!(
        stray_reason.contains("dicom"),
        "stray non-DICOM file should be rejected by preamble: {stray_reason}"
    );
    let fake_entry = scan
        .skipped
        .iter()
        .find(|entry| entry.file.as_deref() == Some("fake_1_5gb.dcm"))
        .expect("oversized DICOM-like file should be reported skipped");
    let fake_reason = fake_entry.reason.to_lowercase();
    assert!(
        fake_reason.contains("large")
            || fake_reason.contains("size")
            || fake_reason.contains("limit"),
        "oversized file should be rejected before reading: {fake_reason}"
    );
    drop(std::fs::remove_file(stray_path));
    drop(std::fs::remove_file(fake_path));
}
