mod common;

use common::*;
use serde_json::Value;
use std::ffi::OsStr;
use std::process::Command;
use voxel::dicom::parse_dicom;
use voxel::volume::{assemble_series, scan_directory};

const TAG_WINDOW_CENTER: Tag = (0x0028, 0x1050);
const TAG_WINDOW_WIDTH: Tag = (0x0028, 0x1051);
const TAG_ECHO_TIME: Tag = (0x0018, 0x0081);
const TAG_IMAGE_TYPE: Tag = (0x0008, 0x0008);
const TAG_SOP_CLASS_UID: Tag = (0x0008, 0x0016);
const TAG_SOP_INSTANCE_UID: Tag = (0x0008, 0x0018);
const TAG_MOSAIC_COUNT: Tag = (0x0019, 0x100A);
const TAG_CSA_IMAGE_HEADER: Tag = (0x0029, 0x1010);

const UID: &str = "1.2.826.0.1.3680043.8.498.1200.1";

fn out_arg(path: &std::path::Path) -> &OsStr {
    path.as_os_str()
}

fn voxel(args: &[&OsStr]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_voxel"))
        .args(args)
        .output()
        .expect("run voxel binary")
}

fn series_json(dir: &std::path::Path) -> Value {
    let output = voxel(&[OsStr::new("series"), out_arg(dir)]);
    assert!(
        output.status.success(),
        "series failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("series JSON")
}

fn slice_spec(uid: &str, rows: u16, cols: u16, samples: Vec<i32>, ipp: [f64; 3]) -> ImageSpec {
    let mut spec = ImageSpec::new(uid, rows, cols, samples);
    spec.spacing = [1.0, 1.0];
    spec.ipp = ipp;
    spec
}

fn extra_text(spec: &mut ImageSpec, tag: Tag, vr: &str, text: &str) {
    spec.extra_elements
        .push(explicit_elem(tag, vr, text.as_bytes()));
}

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
    let dir = TempDir::new("fix12_optional");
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
    let dir = TempDir::new("fix13_private_sop");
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
    let output = voxel(&[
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
    let dir = TempDir::new("fix12_non_image");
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

    let output = voxel(&[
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
fn exact_duplicate_slice_is_dropped_with_warning_but_differing_pixels_refused() {
    let dir = TempDir::new("fix12_duplicate");
    let mut specs = vec![
        slice_spec(UID, 1, 1, vec![11], [0.0, 0.0, 0.0]),
        slice_spec(UID, 1, 1, vec![22], [0.0, 0.0, 2.0]),
        slice_spec(UID, 1, 1, vec![33], [0.0, 0.0, 4.0]),
    ];
    let mut duplicate = slice_spec(UID, 1, 1, vec![22], [0.0, 0.0, 2.0]);
    duplicate.instance_number = 99;
    specs.push(duplicate);
    for (index, spec) in specs.iter().enumerate() {
        dir.write(&format!("slice_{index}.dcm"), &image_bytes(spec));
    }

    let parsed = series_json(dir.path());
    let series = parsed["series"].as_array().expect("series");
    assert_eq!(
        series.len(),
        1,
        "duplicate slice must not reject series: {parsed}"
    );
    assert_eq!(series[0]["slices"], 3);
    let warnings = series[0]["warnings"].as_array().expect("warnings");
    assert!(
        warnings.iter().any(|warning| {
            let text = warning.as_str().unwrap().to_lowercase();
            text.contains("duplicate") && (text.contains("drop") || text.contains("identical"))
        }),
        "warnings should mention dropped identical duplicate: {warnings:?}"
    );
    let scan = scan_directory(dir.path()).expect("scan directory");
    let volume = &scan.volumes[0];
    assert_eq!(volume.slices, 3);
    assert_eq!(volume.probe(0, 0, 0).unwrap().value, 11.0);
    assert_eq!(volume.probe(0, 0, 1).unwrap().value, 22.0);
    assert_eq!(volume.probe(0, 0, 2).unwrap().value, 33.0);

    let a = parse_dicom(&image_bytes(&slice_spec(
        UID,
        1,
        1,
        vec![1],
        [0.0, 0.0, 0.0],
    )))
    .expect("parse a");
    let b = parse_dicom(&image_bytes(&slice_spec(
        UID,
        1,
        1,
        vec![2],
        [0.0, 0.0, 0.0],
    )))
    .expect("parse b");
    let err = assemble_series(&[a, b]).expect_err("differing pixels must not be merged");
    assert!(
        err.to_string().to_lowercase().contains("duplicate"),
        "{err}"
    );
}

#[test]
fn series_with_different_image_sizes_splits_by_size() {
    let dir = TempDir::new("fix12_sizes");
    let mut small0 = slice_spec(UID, 2, 2, vec![1, 2, 3, 4], [0.0, 0.0, 0.0]);
    let mut small1 = slice_spec(UID, 2, 2, vec![5, 6, 7, 8], [0.0, 0.0, 2.0]);
    small0.ipp = [0.0, 0.0, 0.0];
    small1.ipp = [0.0, 0.0, 2.0];
    let big0 = slice_spec(UID, 3, 3, (1..=9).collect(), [0.0, 0.0, 0.0]);
    let big1 = slice_spec(UID, 3, 3, (10..=18).collect(), [0.0, 0.0, 2.0]);
    for (name, spec) in [
        ("small0.dcm", &small0),
        ("small1.dcm", &small1),
        ("big0.dcm", &big0),
        ("big1.dcm", &big1),
    ] {
        dir.write(name, &image_bytes(spec));
    }

    let parsed = series_json(dir.path());
    let series = parsed["series"].as_array().expect("series");
    assert_eq!(
        series.len(),
        2,
        "sizes must split into two volumes: {parsed}"
    );
    let mut seen_sizes = Vec::new();
    for entry in series {
        let rows = entry["rows"].as_u64().unwrap();
        let cols = entry["cols"].as_u64().unwrap();
        assert_eq!(rows, cols);
        assert_eq!(entry["slices"], 2);
        let uid = entry["uid"].as_str().unwrap();
        assert!(uid.starts_with(&format!("{UID}#")), "{uid}");
        let description = entry["description"].as_str().unwrap_or("").to_lowercase();
        assert!(
            description.contains("dimension") || description.contains("size"),
            "description should name size: {entry}"
        );
        seen_sizes.push(rows);
    }
    seen_sizes.sort_unstable();
    assert_eq!(seen_sizes, vec![2, 3]);

    let images = [
        parse_dicom(&image_bytes(&small0)).unwrap(),
        parse_dicom(&image_bytes(&small1)).unwrap(),
        parse_dicom(&image_bytes(&big0)).unwrap(),
        parse_dicom(&image_bytes(&big1)).unwrap(),
    ];
    let err = assemble_series(&images).expect_err("direct API reports multiple volumes");
    assert!(
        err.to_string().to_lowercase().contains("dimension"),
        "{err}"
    );
}

#[test]
fn mixed_4mm_and_7mm_slice_intervals_assemble_at_true_positions_with_warning() {
    let z_positions = [0.0, 4.0, 8.0, 15.0, 19.0, 23.0];
    let images: Vec<_> = z_positions
        .iter()
        .enumerate()
        .map(|(index, &z)| {
            let mut spec = slice_spec(UID, 1, 1, vec![index as i32 + 1], [0.0, 0.0, z]);
            let hint = if z < 15.0 { 4.0 } else { 7.0 };
            spec.slice_spacing_hint = Some(hint);
            spec.slice_thickness = Some(hint);
            parse_dicom(&image_bytes(&spec)).expect("parse mixed interval slice")
        })
        .collect();
    let volume = assemble_series(&images).expect("mixed 4/7 mm intervals must assemble");
    assert_eq!(volume.slices, 6);
    assert_eq!(volume.z_positions_mm, z_positions);
    assert!(
        volume.warnings.iter().any(|warning| {
            let text = warning.to_lowercase();
            text.contains("spacing")
                && (text.contains("inconsistent") || text.contains("non-uniform"))
        }),
        "warnings should report mixed spacing: {:?}",
        volume.warnings
    );
    for (z, &expected_z) in z_positions.iter().enumerate() {
        let probe = volume.probe(0, 0, z).unwrap();
        assert!((probe.patient_mm[2] - expected_z).abs() < 1e-9);
    }
}

fn csa2_header(tags: &[(&str, &str, &[u8])]) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend_from_slice(b"SV10");
    data.extend_from_slice(&[4, 3, 2, 1]);
    data.extend_from_slice(&(tags.len() as u32).to_le_bytes());
    data.extend_from_slice(&0x77u32.to_le_bytes());
    for (name_text, vr_text, payload) in tags {
        let mut name = [0u8; 64];
        let name_len = name_text.len().min(64);
        name[..name_len].copy_from_slice(&name_text.as_bytes()[..name_len]);
        data.extend_from_slice(&name);
        data.extend_from_slice(&1i32.to_le_bytes());
        let mut vr = [0u8; 4];
        let vr_len = vr_text.len().min(4);
        vr[..vr_len].copy_from_slice(&vr_text.as_bytes()[..vr_len]);
        data.extend_from_slice(&vr);
        data.extend_from_slice(&0i32.to_le_bytes());
        data.extend_from_slice(&1i32.to_le_bytes());
        data.extend_from_slice(&0i32.to_le_bytes());
        let mut item = payload.to_vec();
        while item.len() % 4 != 0 {
            item.push(0);
        }
        data.extend_from_slice(&(item.len() as u32).to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&item);
    }
    data
}

fn csa2_with_layout() -> Vec<u8> {
    csa2_header(&[("NumberOfImagesInMosaic", "IS", b"4")])
}

fn mosaic_4_slices_spec() -> ImageSpec {
    // Stored 4x4 mosaic of four 2x2 slices in row-major tile order:
    // slice 0 [0,1;2,3], slice 1 [10,11;12,13], slice 2 [20,21;22,23],
    // slice 3 [30,31;32,33].
    let samples = vec![0, 1, 10, 11, 2, 3, 12, 13, 20, 21, 30, 31, 22, 23, 32, 33];
    let mut spec = slice_spec(UID, 4, 4, samples, [10.0, 20.0, 30.0]);
    spec.slice_thickness = Some(2.0);
    spec.slice_spacing_hint = Some(2.0);
    extra_text(&mut spec, TAG_IMAGE_TYPE, "CS", "ORIGINAL\\PRIMARY\\MOSAIC");
    spec.extra_elements.push(explicit_elem(
        TAG_CSA_IMAGE_HEADER,
        "OB",
        &csa2_with_layout(),
    ));
    spec
}

#[test]
fn siemens_mosaic_unpacks_into_volume_with_geometry() {
    let dir = TempDir::new("fix12_mosaic");
    dir.write("mosaic.dcm", &image_bytes(&mosaic_4_slices_spec()));
    let parsed = series_json(dir.path());
    let series = parsed["series"].as_array().expect("series");
    assert_eq!(series.len(), 1, "mosaic should unpack: {parsed}");
    assert_eq!(series[0]["rows"], 2);
    assert_eq!(series[0]["cols"], 2);
    assert_eq!(series[0]["slices"], 4);
    assert_eq!(series[0]["spacing_mm"], serde_json::json!([2.0, 1.0, 1.0]));
    assert!(
        series[0]["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|warning| warning.as_str().unwrap().to_lowercase().contains("mosaic")),
        "mosaic unpack should warn: {}",
        series[0]
    );
    for (z, expected) in [(0, 0.0), (1, 10.0), (2, 20.0), (3, 30.0)] {
        let output = voxel(&[
            OsStr::new("probe"),
            out_arg(dir.path()),
            OsStr::new("--series"),
            OsStr::new(UID),
            OsStr::new("--voxel"),
            OsStr::new(&format!("0,0,{z}")),
        ]);
        assert!(
            output.status.success(),
            "probe z={z} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let probe: Value = serde_json::from_slice(&output.stdout).expect("probe JSON");
        assert_eq!(probe["value"], expected);
        assert!(
            (probe["patient_mm"][2].as_f64().unwrap() - (30.0 + 2.0 * z as f64)).abs() < 1e-9,
            "z position: {probe}"
        );
    }
    let output = voxel(&[
        OsStr::new("probe"),
        out_arg(dir.path()),
        OsStr::new("--series"),
        OsStr::new(UID),
        OsStr::new("--voxel"),
        OsStr::new("1,1,2"),
    ]);
    assert!(output.status.success());
    let probe: Value = serde_json::from_slice(&output.stdout).expect("probe JSON");
    assert_eq!(probe["value"], 23.0);
    assert_eq!(probe["patient_mm"], serde_json::json!([12.0, 22.0, 34.0]));
    let output = voxel(&[
        OsStr::new("probe"),
        out_arg(dir.path()),
        OsStr::new("--series"),
        OsStr::new(UID),
        OsStr::new("--voxel"),
        OsStr::new("0,0,0"),
    ]);
    assert!(output.status.success());
    let probe: Value = serde_json::from_slice(&output.stdout).expect("probe JSON");
    assert_eq!(
        probe["patient_mm"],
        serde_json::json!([11.0, 21.0, 30.0]),
        "Siemens mosaic IPP is the whole-mosaic corner; tile origin is shifted"
    );
}

fn mosaic_anisotropic_csa_normal_spec() -> ImageSpec {
    // Stored 4x6 mosaic of four 2x3 tiles in row-major tile order.
    let samples = vec![
        0, 1, 2, 100, 101, 102, 3, 4, 5, 103, 104, 105, 200, 201, 202, 300, 301, 302, 203, 204,
        205, 303, 304, 305,
    ];
    let mut spec = slice_spec(UID, 4, 6, samples, [10.0, 20.0, 30.0]);
    spec.spacing = [0.5, 1.0];
    spec.slice_thickness = Some(2.0);
    spec.slice_spacing_hint = Some(2.0);
    extra_text(&mut spec, TAG_IMAGE_TYPE, "CS", "ORIGINAL\\PRIMARY\\MOSAIC");
    spec.extra_elements.push(explicit_elem(
        TAG_CSA_IMAGE_HEADER,
        "OB",
        &csa2_header(&[
            ("NumberOfImagesInMosaic", "IS", b"4"),
            ("SliceNormalVector", "FD", b"0\\0\\-1"),
        ]),
    ));
    spec
}

#[test]
fn siemens_mosaic_origin_shift_and_csa_slice_normal_order() {
    let dir = TempDir::new("fix13_mosaic_geometry");
    dir.write(
        "mosaic.dcm",
        &image_bytes(&mosaic_anisotropic_csa_normal_spec()),
    );
    let parsed = series_json(dir.path());
    let series = parsed["series"].as_array().expect("series");
    assert_eq!(series.len(), 1, "{parsed}");
    assert_eq!(series[0]["rows"], 2);
    assert_eq!(series[0]["cols"], 3);
    assert_eq!(series[0]["slices"], 4);
    assert_eq!(series[0]["spacing_mm"], serde_json::json!([2.0, 0.5, 1.0]));
    // IPP [10,20,30] is the whole-mosaic corner. Shift is
    // ((cols-tile_cols)/2, (rows-tile_rows)/2) = (1.5, 1.0) pixels along
    // row/column directions at spacing [row=0.5, col=1.0]: +[1.5, 0.5] mm.
    // CSA SliceNormalVector [0,0,-1] means tile 0 is at z=30 and tile 3 at
    // z=24; canonical axial order is therefore tile3, tile2, tile1, tile0.
    for (z, expected_value, expected_z) in [
        (0, 300.0, 24.0),
        (1, 200.0, 26.0),
        (2, 100.0, 28.0),
        (3, 0.0, 30.0),
    ] {
        let output = voxel(&[
            OsStr::new("probe"),
            out_arg(dir.path()),
            OsStr::new("--series"),
            OsStr::new(UID),
            OsStr::new("--voxel"),
            OsStr::new(&format!("0,0,{z}")),
        ]);
        assert!(
            output.status.success(),
            "probe z={z} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let probe: Value = serde_json::from_slice(&output.stdout).expect("probe JSON");
        assert_eq!(probe["value"], expected_value, "probe z={z}: {probe}");
        assert_eq!(
            probe["patient_mm"],
            serde_json::json!([11.5, 20.5, expected_z]),
            "probe z={z}"
        );
    }
    let output = voxel(&[
        OsStr::new("probe"),
        out_arg(dir.path()),
        OsStr::new("--series"),
        OsStr::new(UID),
        OsStr::new("--voxel"),
        OsStr::new("1,1,1"),
    ]);
    assert!(output.status.success());
    let probe: Value = serde_json::from_slice(&output.stdout).expect("probe JSON");
    assert_eq!(probe["value"], 204.0);
    assert_eq!(probe["patient_mm"], serde_json::json!([12.5, 21.0, 26.0]));
}

#[test]
fn siemens_mosaic_without_usable_csa_geometry_is_skipped_clearly() {
    let dir = TempDir::new("fix12_bad_mosaic");
    let mut spec = slice_spec(UID, 4, 4, vec![1; 16], [0.0, 0.0, 0.0]);
    spec.slice_thickness = Some(2.0);
    extra_text(&mut spec, TAG_IMAGE_TYPE, "CS", "ORIGINAL\\PRIMARY\\MOSAIC");
    dir.write("mosaic.dcm", &image_bytes(&spec));
    let parsed = series_json(dir.path());
    assert_eq!(parsed["series"], serde_json::json!([]), "{parsed}");
    let skipped = parsed["skipped"].as_array().expect("skipped");
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    let reason = skipped[0]["reason"].as_str().unwrap().to_lowercase();
    assert!(reason.contains("mosaic"), "reason: {reason}");
    assert!(
        reason.contains("csa") || reason.contains("number"),
        "reason: {reason}"
    );
    assert!(skipped[0].get("file").is_some(), "{skipped:?}");
}

#[test]
fn siemens_mosaic_non_square_grid_and_private_count_fallback() {
    let dir = TempDir::new("fix12_mosaic3");
    let mut spec = slice_spec(
        UID,
        4,
        4,
        vec![0, 1, 10, 11, 2, 3, 12, 13, 20, 21, 0, 0, 22, 23, 0, 0],
        [0.0, 0.0, 0.0],
    );
    spec.slice_thickness = Some(1.5);
    spec.extra_elements
        .push(explicit_elem(TAG_MOSAIC_COUNT, "US", &3u16.to_le_bytes()));
    dir.write("mosaic.dcm", &image_bytes(&spec));
    let parsed = series_json(dir.path());
    let series = parsed["series"].as_array().expect("series");
    assert_eq!(series.len(), 1, "{parsed}");
    assert_eq!(series[0]["rows"], 2);
    assert_eq!(series[0]["cols"], 2);
    assert_eq!(series[0]["slices"], 3);
    let output = voxel(&[
        OsStr::new("probe"),
        out_arg(dir.path()),
        OsStr::new("--series"),
        OsStr::new(UID),
        OsStr::new("--voxel"),
        OsStr::new("1,1,2"),
    ]);
    assert!(output.status.success());
    let probe: Value = serde_json::from_slice(&output.stdout).expect("probe JSON");
    assert_eq!(probe["value"], 23.0);
}
