mod common;

use std::ffi::OsStr;

use common::cli::{out_arg, series_json, trasluz_os};
use common::mcp::*;
use common::*;
use serde_json::{Value, json};
use trasluz::dicom::parse_dicom;
use trasluz::volume::scan_directory;

const UID: &str = "1.2.826.0.1.3680043.8.498.1200.1";
const TAG_IMAGE_TYPE: Tag = (0x0008, 0x0008);
const TAG_MOSAIC_COUNT: Tag = (0x0019, 0x100A);
const TAG_CSA_IMAGE_HEADER: Tag = (0x0029, 0x1010);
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
    let dir = TempDir::new("mosaic");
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
        let output = trasluz_os(&[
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
    let output = trasluz_os(&[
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
    let output = trasluz_os(&[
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
    let dir = TempDir::new("mosaic_geometry");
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
        let output = trasluz_os(&[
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
    let output = trasluz_os(&[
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
    let dir = TempDir::new("bad_mosaic");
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
    let dir = TempDir::new("mosaic3");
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
    let output = trasluz_os(&[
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

#[test]
fn siemens_mosaic_warns_when_spacing_or_slice_order_is_assumed() {
    let root = TempDir::new("mosaic_assumed");
    let uid = "1.2.3.9905.1";
    let mut spec = ImageSpec::new(uid, 4, 4, vec![1; 16]);
    spec.modality = "MR".to_string();
    spec.ipp = [0.0, 0.0, 0.0];
    spec.slice_thickness = Some(2.0);
    spec.extra_elements.push(explicit_elem(
        (0x0008, 0x0008),
        "CS",
        b"ORIGINAL\\PRIMARY\\MOSAIC",
    ));
    let csa = csa2_header(&[("NumberOfImagesInMosaic", "IS", b"4")]);
    spec.extra_elements
        .push(explicit_elem(TAG_CSA_IMAGE_HEADER, "OB", &csa));
    root.write("mosaic/m.dcm", &image_bytes(&spec));
    let scan = scan_directory(&root.path().join("mosaic")).expect("scan mosaic");
    assert_eq!(scan.volumes.len(), 1, "skipped: {:?}", scan.skipped);
    let warnings = scan.volumes[0].warnings.join("\n").to_lowercase();
    assert!(
        warnings.contains("assum") && warnings.contains("spacing"),
        "missing assumed-spacing warning: {warnings}"
    );
    assert!(
        warnings.contains("assum")
            && (warnings.contains("order") || warnings.contains("slicenormalvector")),
        "missing assumed-order warning: {warnings}"
    );
}

fn mosaic_dti_spec(uid: &str, b_value: &str, direction: &str, marker: i32) -> ImageSpec {
    let samples: Vec<i32> = (0..16).map(|index| marker * 100 + index).collect();
    let mut spec = explicit_spec(uid, 4, 4, samples, [1.0, 1.0], [0.0, 0.0, 0.0]);
    spec.modality = "MR".to_string();
    spec.slice_thickness = Some(2.0);
    spec.slice_spacing_hint = Some(2.0);
    spec.extra_elements.push(explicit_elem(
        (0x0008, 0x0008),
        "CS",
        b"ORIGINAL\\PRIMARY\\MOSAIC",
    ));
    let csa = csa2_header(&[
        ("NumberOfImagesInMosaic", "IS", b"4"),
        ("B_value", "IS", b_value.as_bytes()),
        ("DiffusionGradientDirection", "FD", direction.as_bytes()),
    ]);
    spec.extra_elements
        .push(explicit_elem((0x0029, 0x1010), "OB", &csa));
    spec
}

#[test]
fn siemens_mosaic_dti_reports_b_values_and_orders_split_volumes() {
    let uid = "1.2.3.993.1";
    let high_y = mosaic_dti_spec(uid, "1000", "0\\1\\0", 3);
    let parsed = parse_dicom(&image_bytes(&high_y)).expect("parse DTI mosaic");
    assert_eq!(parsed.frame_metadata[0].diffusion_b_value, Some(1000.0));
    assert_eq!(
        parsed.frame_metadata[0].diffusion_gradient_orientation,
        Some([0.0, 1.0, 0.0])
    );

    let root = TempDir::new("dti");
    let files = [
        ("m_1000_y.dcm", mosaic_dti_spec(uid, "1000", "0\\1\\0", 3)),
        ("m_0.dcm", mosaic_dti_spec(uid, "0", "0\\0\\0", 1)),
        ("m_1000_x.dcm", mosaic_dti_spec(uid, "1000", "1\\0\\0", 2)),
    ];
    for (name, spec) in files {
        root.write(&format!("dti/{name}"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path());
    session.initialize();
    let listed = session.call_tool("list_series", json!({"directory": "dti"}));
    assert!(listed.get("isError").is_none(), "{listed:?}");
    let payload = content_json(&listed);
    let series = payload["series"].as_array().expect("series");
    assert_eq!(series.len(), 3, "DTI volumes should split: {payload}");
    let b_values: Vec<f64> = series
        .iter()
        .map(|entry| entry["b_value"].as_f64().expect("b_value reported"))
        .collect();
    assert_eq!(b_values, vec![0.0, 1000.0, 1000.0], "{series:?}");
    let first_dir = series[1]["diffusion_gradient_orientation"]
        .as_array()
        .expect("gradient reported");
    assert_eq!(first_dir, &vec![json!(0.0), json!(1.0), json!(0.0)]);
    let second_dir = series[2]["diffusion_gradient_orientation"]
        .as_array()
        .expect("gradient reported");
    assert_eq!(second_dir, &vec![json!(1.0), json!(0.0), json!(0.0)]);
    assert!(
        series
            .iter()
            .all(|entry| entry.get("description").is_none()),
        "descriptions are omitted by default: {series:?}"
    );
    session.finish();
}
