use super::*;

#[test]
fn series_emits_contract_json_for_multiple_series() {
    let dir = TempDir::new("cli_series");
    let a0 = spec(
        "1.2.3.1",
        "CT",
        2,
        3,
        vec![1, 2, 3, 4, 5, 6],
        [0.5, 0.25],
        [0.0, 0.0, 0.0],
    );
    let a1 = spec(
        "1.2.3.1",
        "CT",
        2,
        3,
        vec![7, 8, 9, 10, 11, 12],
        [0.5, 0.25],
        [0.0, 0.0, 2.0],
    );
    let b0 = spec(
        "1.2.3.2",
        "MR",
        1,
        2,
        vec![21, 22],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    let b1 = spec(
        "1.2.3.2",
        "MR",
        1,
        2,
        vec![23, 24],
        [1.0, 1.0],
        [0.0, 0.0, 1.0],
    );
    dir.write("z_last.dcm", &image_bytes(&b1));
    dir.write("y_middle.dcm", &image_bytes(&a1));
    dir.write("x_second.dcm", &image_bytes(&b0));
    dir.write("w_first.dcm", &image_bytes(&a0));

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert!(output.stdout.ends_with(b"\n"));

    let text = String::from_utf8(output.stdout.clone()).expect("JSON is UTF-8");
    let parsed: Value = serde_json::from_str(&text).expect("valid JSON");
    let expected = json!({
        "series": [
            {
                "uid": "1.2.3.1",
                "modality": "CT",
                "rows": 2,
                "cols": 3,
                "slices": 2,
                "spacing_mm": [2.0, 0.5, 0.25],
                "warnings": [],
                "series_id": "series-1"
            },
            {
                "uid": "1.2.3.2",
                "modality": "MR",
                "rows": 1,
                "cols": 2,
                "slices": 2,
                "spacing_mm": [1.0, 1.0, 1.0],
                "warnings": [],
                "series_id": "series-2"
            }
        ],
        "skipped": []
    });
    assert_eq!(parsed, expected);
    assert!(text.ends_with(",\"skipped\":[]}\n"), "stdout tail: {text}");

    // Contract field order for the first series object.
    let keys = [
        "\"uid\"",
        "\"modality\"",
        "\"rows\"",
        "\"cols\"",
        "\"slices\"",
        "\"spacing_mm\"",
        "\"warnings\"",
    ];
    let first_object_end = text.find("},{\"uid\"").unwrap_or(text.len());
    let first_object = &text[..first_object_end];
    let positions: Vec<usize> = keys
        .iter()
        .map(|key| {
            first_object
                .find(key)
                .unwrap_or_else(|| panic!("missing {key}"))
        })
        .collect();
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "field order wrong: {positions:?} in {text}"
    );
}

#[test]
fn series_reports_missing_slice_warning() {
    let dir = TempDir::new("cli_missing");
    for (index, (z, value)) in [(0.0, 10), (2.0, 20), (6.0, 30), (8.0, 40)]
        .into_iter()
        .enumerate()
    {
        let slice = spec(
            "1.2.3.30",
            "CT",
            1,
            1,
            vec![value],
            [1.0, 1.0],
            [0.0, 0.0, z],
        );
        dir.write(&format!("slice_{index}.dcm"), &image_bytes(&slice));
    }
    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let series = &parsed["series"][0];
    assert_eq!(series["spacing_mm"], json!([2.0, 1.0, 1.0]));
    assert_eq!(parsed["skipped"], json!([]));
    let warnings = series["warnings"].as_array().expect("warnings array");
    assert_eq!(warnings.len(), 1);
    assert!(
        warnings[0]
            .as_str()
            .expect("warning string")
            .to_lowercase()
            .contains("missing")
    );
}

#[test]
fn series_empty_directory_is_valid_empty_list() {
    let dir = TempDir::new("cli_empty");
    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(parsed, json!({"series": [], "skipped": []}));
}

#[test]
fn probe_emits_value_and_patient_mm() {
    let dir = TempDir::new("cli_probe");
    let mut s0 = spec(
        "1.2.3.20",
        "CT",
        2,
        2,
        vec![-100, 0, 50, 100],
        [0.75, 0.5],
        [10.0, 20.0, 5.0],
    );
    s0.pixel_representation = 1;
    s0.slope = 2.0;
    s0.intercept = -50.0;
    let mut s1 = spec(
        "1.2.3.20",
        "CT",
        2,
        2,
        vec![-2048, 10, 20, 30],
        [0.75, 0.5],
        [10.0, 20.0, 7.0],
    );
    s1.pixel_representation = 1;
    s1.slope = 0.5;
    s1.intercept = 100.0;
    dir.write("one.dcm", &image_bytes(&s1));
    dir.write("two.dcm", &image_bytes(&s0));

    let output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s("1.2.3.20"),
        s("--voxel"),
        s("0,1,1"),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert!(output.stdout.ends_with(b"\n"));
    let text = String::from_utf8(output.stdout.clone()).expect("UTF-8");
    assert!(text.starts_with("{\"value\":"), "stdout: {text}");
    assert!(text.contains(",\"patient_mm\":["), "stdout: {text}");
    let parsed: Value = serde_json::from_str(&text).expect("valid JSON");
    assert_eq!(parsed.as_object().unwrap().len(), 2);
    assert_eq!(parsed["value"].as_f64(), Some(110.0));
    let patient = parsed["patient_mm"].as_array().expect("patient_mm array");
    assert_eq!(patient.len(), 3);
    let expected = [10.0, 20.75, 7.0];
    for (actual, expected) in patient.iter().zip(expected) {
        let actual = actual.as_f64().expect("number");
        assert!(
            (actual - expected).abs() <= 1e-9,
            "expected {expected}, got {actual}"
        );
    }
}

#[test]
fn series_keeps_good_series_when_localizer_series_is_inconsistent() {
    let dir = TempDir::new("cli_localizer");
    let good_uid = "1.2.3.40";
    for (index, slice) in good_series_specs(good_uid).iter().enumerate() {
        dir.write(&format!("good_{index}.dcm"), &image_bytes(slice));
    }
    let localizer_uid = "1.2.3.41";
    let loc0 = spec(
        localizer_uid,
        "CT",
        1,
        1,
        vec![10],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    let mut loc1 = spec(
        localizer_uid,
        "CT",
        1,
        1,
        vec![20],
        [1.0, 1.0],
        [0.0, 0.0, 1.0],
    );
    loc1.iop = [0.0, 1.0, 0.0, 1.0, 0.0, 0.0];
    dir.write("loc_0.dcm", &image_bytes(&loc0));
    dir.write("loc_1.dcm", &image_bytes(&loc1));

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let series = parsed["series"].as_array().expect("series array");
    assert_eq!(
        series.len(),
        3,
        "good series plus two localizer planes: {parsed}"
    );
    let good = series
        .iter()
        .find(|entry| entry["uid"] == json!(good_uid))
        .expect("good series listed");
    assert_eq!(good["slices"], json!(2));
    let localizer_volumes: Vec<&Value> = series
        .iter()
        .filter(|entry| entry["uid"] != json!(good_uid))
        .collect();
    assert_eq!(localizer_volumes.len(), 2);
    for volume in &localizer_volumes {
        let uid = volume["uid"].as_str().expect("split uid");
        assert!(uid.starts_with(localizer_uid));
        assert_eq!(volume["slices"], json!(1));
        let description = volume["description"].as_str().expect("description");
        assert!(
            description.to_lowercase().contains("orientation"),
            "description: {description}"
        );
    }
    assert!(
        parsed["skipped"]
            .as_array()
            .expect("skipped array")
            .is_empty(),
        "split localizer must not be skipped: {parsed}"
    );

    // Selecting the original UID of a split localizer reports the split.
    let output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(localizer_uid),
        s("--voxel"),
        s("0,0,0"),
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
    assert!(
        stderr.contains("split") || stderr.contains("select"),
        "split selection stderr: {stderr}"
    );

    // The good series remains fully selectable despite the skipped series.
    let output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(good_uid),
        s("--voxel"),
        s("0,0,1"),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let probe: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(probe["value"].as_f64(), Some(2.0));
}

#[test]
fn series_skips_non_image_structured_report_and_selection_fails_with_reason() {
    let dir = TempDir::new("cli_sr");
    let good_uid = "1.2.3.50";
    for (index, slice) in good_series_specs(good_uid).iter().enumerate() {
        dir.write(&format!("good_{index}.dcm"), &image_bytes(slice));
    }
    let sr_uid = "1.2.3.51";
    let mut sr = ImageSpec::new(sr_uid, 1, 1, Vec::new());
    sr.modality = "SR".to_string();
    dir.write("report.dcm", &part10_without_pixel_data(&sr));

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(parsed["series"].as_array().unwrap().len(), 1);
    assert_eq!(parsed["series"][0]["uid"], json!(good_uid));
    let skipped = parsed["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 1, "skipped: {skipped:?}");
    let entry = &skipped[0];
    assert_eq!(entry["file"], json!("report.dcm"));
    assert!(entry.get("uid").is_none());
    assert_eq!(entry.as_object().unwrap().len(), 2);
    let reason = entry["reason"].as_str().expect("reason string");
    assert!(reason.contains("PixelData"), "reason: {reason}");

    assert_skipped_selection_fails(dir.path(), sr_uid, reason, "sr_selected");

    let output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(good_uid),
        s("--voxel"),
        s("0,0,0"),
    ]);
    assert!(output.status.success());
}

#[test]
fn series_handles_hospital_cd_folder_junk() {
    let dir = TempDir::new("cli_cd_junk");
    let good_uid = "1.2.3.60";
    for (index, slice) in good_series_specs(good_uid).iter().enumerate() {
        dir.write(&format!("good_{index}.dcm"), &image_bytes(slice));
    }

    // Non-DICOM file.
    dir.write("notes.txt", b"this is not DICOM\n");

    // DICOMDIR-like Part 10 file with standard VRs and no image dataset.
    let mut dicomdir = file_meta(TS_EXPLICIT_LE);
    dicomdir.extend_from_slice(&explicit_elem(
        (0x0008, 0x0016),
        "UI",
        b"1.2.840.10008.1.3.10",
    ));
    dicomdir.extend_from_slice(&explicit_elem((0x0008, 0x0018), "UI", b"1.2.3.999"));
    dicomdir.extend_from_slice(&explicit_elem((0x0004, 0x1130), "CS", b"TEST"));
    dir.write("DICOMDIR", &dicomdir);

    // Colour secondary capture (SamplesPerPixel = 3).
    let color_uid = "1.2.3.61";
    let mut color = spec(color_uid, "OT", 1, 1, vec![7], [1.0, 1.0], [0.0, 0.0, 0.0]);
    color.samples_per_pixel = 3;
    dir.write("color.dcm", &image_bytes(&color));

    // Unsupported compressed syntax.
    let compressed_uid = "1.2.3.62";
    let compressed_spec = spec(
        compressed_uid,
        "CT",
        1,
        1,
        vec![1],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    let mut compressed = file_meta("1.2.840.10008.1.2.4.92");
    compressed.extend_from_slice(&image_dataset_bytes(&compressed_spec));
    dir.write("compressed.dcm", &compressed);

    // Corrupt/truncated DICOM file in its own series.
    let truncated_uid = "1.2.3.63";
    let mut truncated = image_bytes(&spec(
        truncated_uid,
        "CT",
        1,
        1,
        vec![1],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    ));
    truncated.truncate(truncated.len() - 10);
    dir.write("truncated.dcm", &truncated);

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let series = parsed["series"].as_array().expect("series array");
    assert_eq!(series.len(), 1, "good series must survive junk: {series:?}");
    assert_eq!(series[0]["uid"], json!(good_uid));
    let skipped = parsed["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 5, "skipped: {skipped:?}");

    for file in [
        "notes.txt",
        "DICOMDIR",
        "color.dcm",
        "compressed.dcm",
        "truncated.dcm",
    ] {
        let entry = find_skipped(&parsed, "file", file);
        assert_eq!(entry.as_object().unwrap().len(), 2, "entry: {entry}");
        assert!(entry.get("uid").is_none());
        let reason = entry["reason"].as_str().expect("reason string");
        assert!(!reason.is_empty());
    }
    let notes_reason = find_skipped(&parsed, "file", "notes.txt")["reason"]
        .as_str()
        .unwrap()
        .to_lowercase();
    assert!(
        notes_reason.contains("dicm") || notes_reason.contains("part 10"),
        "reason: {notes_reason}"
    );
    let color_reason = find_skipped(&parsed, "file", "color.dcm")["reason"]
        .as_str()
        .unwrap()
        .to_lowercase();
    assert!(
        color_reason.contains("color") && color_reason.contains("samplesperpixel"),
        "reason: {color_reason}"
    );
    let dicomdir_reason = find_skipped(&parsed, "file", "DICOMDIR")["reason"]
        .as_str()
        .unwrap()
        .to_lowercase();
    assert!(
        dicomdir_reason.contains("pixeldata") || dicomdir_reason.contains("image"),
        "reason: {dicomdir_reason}"
    );
    let compressed_reason = find_skipped(&parsed, "file", "compressed.dcm")["reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        compressed_reason.to_lowercase().contains("transfer syntax")
            && compressed_reason.contains("1.2.840.10008.1.2.4.92"),
        "reason: {compressed_reason}"
    );

    assert_skipped_selection_fails(
        dir.path(),
        color_uid,
        find_skipped(&parsed, "file", "color.dcm")["reason"]
            .as_str()
            .unwrap(),
        "color_selected",
    );
    assert_skipped_selection_fails(
        dir.path(),
        compressed_uid,
        &compressed_reason,
        "compressed_selected",
    );
    assert_skipped_selection_fails(
        dir.path(),
        truncated_uid,
        find_skipped(&parsed, "file", "truncated.dcm")["reason"]
            .as_str()
            .unwrap(),
        "truncated_selected",
    );

    let output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(good_uid),
        s("--voxel"),
        s("0,0,0"),
    ]);
    assert!(output.status.success());
}

#[test]
fn series_all_unusable_reports_skipped_json() {
    let dir = TempDir::new("cli_all_skipped");
    dir.write("notes.txt", b"not DICOM");
    let truncated_uid = "1.2.3.70";
    let mut broken = image_bytes(&spec(
        truncated_uid,
        "CT",
        1,
        1,
        vec![1],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    ));
    broken.truncate(broken.len() - 10);
    dir.write("broken.dcm", &broken);

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(parsed["series"], json!([]));
    let skipped = parsed["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 2, "skipped: {skipped:?}");
    assert_eq!(
        skipped
            .iter()
            .map(|entry| entry["file"].as_str().unwrap())
            .collect::<Vec<_>>()
            .len(),
        2
    );
    find_skipped(&parsed, "file", "notes.txt");
    let broken_entry = find_skipped(&parsed, "file", "broken.dcm");
    let reason = broken_entry["reason"].as_str().unwrap();
    assert!(!reason.is_empty());
    assert_skipped_selection_fails(dir.path(), truncated_uid, reason, "broken_selected");
}

#[test]
fn series_reports_unsupported_transfer_syntax_as_skipped() {
    let dir = TempDir::new("cli_bad_ts");
    let spec = mip_volume();
    let mut bytes = file_meta("1.2.840.10008.1.2.4.92");
    bytes.extend_from_slice(&image_dataset_bytes(&spec));
    dir.write("jpeg.dcm", &bytes);

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(parsed["series"], json!([]));
    let entry = find_skipped(&parsed, "file", "jpeg.dcm");
    let reason = entry["reason"].as_str().unwrap();
    assert!(
        reason.to_lowercase().contains("transfer syntax"),
        "reason: {reason}"
    );
    assert!(
        reason.contains("1.2.840.10008.1.2.4.92"),
        "reason: {reason}"
    );
    assert_skipped_selection_fails(dir.path(), "1.2.3.10", reason, "jpeg_selected");
}

#[test]
fn series_with_unusable_member_file_is_skipped_as_incomplete() {
    let dir = TempDir::new("cli_poisoned_series");
    let uid = "1.2.3.80";
    for (index, z) in [0.0, 1.0, 2.0].into_iter().enumerate() {
        let mut slice = spec(
            uid,
            "CT",
            1,
            1,
            vec![index as i32 + 1],
            [1.0, 1.0],
            [0.0, 0.0, z],
        );
        slice.instance_number = index as i32 + 1;
        let bytes = image_bytes(&slice);
        if index == 2 {
            let mut broken = bytes;
            broken.truncate(broken.len() - 10);
            dir.write("slice_2.dcm", &broken);
        } else {
            dir.write(&format!("slice_{index}.dcm"), &bytes);
        }
    }

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(parsed["series"], json!([]));
    let skipped = parsed["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 2, "skipped: {skipped:?}");
    let file_entry = find_skipped(&parsed, "file", "slice_2.dcm");
    assert!(file_entry.get("uid").is_none());
    let series_entry = find_skipped(&parsed, "uid", uid);
    assert!(series_entry.get("file").is_none());
    let reason = series_entry["reason"].as_str().unwrap();
    assert!(
        reason.contains("unusable files") && reason.contains("slice_2.dcm"),
        "reason: {reason}"
    );
    assert_skipped_selection_fails(dir.path(), uid, reason, "poisoned_selected");
}
