use super::*;

#[test]
fn mcp_downscaled_mip_preserves_bright_voxel_and_slice_is_antialiased() {
    let root = TempDir::new("mcp_downscale_quality");
    let bright_uid = "1.2.3.960.1";
    write_series(
        &root,
        "bright/a",
        bright_uid,
        "CT",
        1024,
        1024,
        1,
        [1.0, 1.0],
        1.0,
        |x, y, _| if x == 1 && y == 1 { 255 } else { 0 },
    );
    let slice_uid = "1.2.3.960.2";
    write_series(
        &root,
        "small/a",
        slice_uid,
        "CT",
        4,
        4,
        1,
        [1.0, 1.0],
        1.0,
        |x, y, _| if x == 3 && y == 3 { 255 } else { 0 },
    );

    let mut session = Session::start(root.path());
    session.initialize();

    let native = session.call_tool(
        "render_mip",
        json!({
            "directory": "bright",
            "series_uid": bright_uid,
            "plane": "axial",
            "window": "127.5,255",
            "max_size": 1024
        }),
    );
    assert!(native.get("isError").is_none(), "native mip: {native:?}");
    let (native_meta, native_png) = content_png(&native);
    assert_eq!(native_meta["width"], json!(1024));
    let (_, _, native_pixels) = decode_png(&native_png);
    assert_eq!(
        native_pixels.iter().copied().max(),
        Some(255),
        "native MIP must retain the bright voxel"
    );

    let downscaled = session.call_tool(
        "render_mip",
        json!({
            "directory": "bright",
            "series_uid": bright_uid,
            "plane": "axial",
            "window": "127.5,255",
            "max_size": 768
        }),
    );
    assert!(
        downscaled.get("isError").is_none(),
        "downscaled mip: {downscaled:?}"
    );
    let (meta, png) = content_png(&downscaled);
    assert_eq!(meta["width"], json!(768));
    let (width, height, pixels) = decode_png(&png);
    assert_eq!((width, height), (768, 768));
    assert_eq!(
        pixels.iter().copied().max(),
        Some(255),
        "downscaled MIP lost the bright voxel maximum"
    );

    // Downscaled slice: source bright pixel at (3,3) in 4x4 -> 3x3 area filter
    // weights [1/4,3/4] along each axis, giving round(255*0.75*0.75) = 143.
    let slice = session.call_tool(
        "render_slice",
        json!({
            "directory": "small",
            "series_uid": slice_uid,
            "plane": "axial",
            "index": 0,
            "window": "127.5,255",
            "max_size": 3
        }),
    );
    assert!(
        slice.get("isError").is_none(),
        "downscaled slice: {slice:?}"
    );
    let (meta, png) = content_png(&slice);
    assert_eq!(meta["width"], json!(3));
    assert_eq!(meta["height"], json!(3));
    let (width, height, pixels) = decode_png(&png);
    assert_eq!((width, height), (3, 3));
    assert_eq!(
        pixels,
        vec![0, 0, 0, 0, 0, 0, 0, 0, 143],
        "slice downscale must area-average, not point-sample/alias"
    );
    session.finish();
}

#[test]
fn mcp_render_metadata_maps_image_pixels_to_voxel_coordinates() {
    let root = TempDir::new("mcp_image_mapping");
    let uid = "1.2.3.961.1";
    // Prone-like axial orientation: row_dir=-X, col_dir=+Y.
    for k in 0..2 {
        let mut spec = explicit_spec(
            uid,
            8,
            8,
            (0..64).map(|i| k * 100 + (i / 8) * 10 + (i % 8)).collect(),
            [0.8, 0.7],
            [0.0, 0.0, k as f64],
        );
        spec.iop = [-1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        spec.slice_spacing_hint = Some(1.0);
        root.write(&format!("prone/{k}.dcm"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path());
    session.initialize();
    let result = session.call_tool(
        "render_slice",
        json!({
            "directory": "prone",
            "series_uid": uid,
            "plane": "axial",
            "index": 0,
            "window": "127.5,255",
            "max_size": 4
        }),
    );
    assert!(result.get("isError").is_none(), "render error: {result:?}");
    let (meta, png_bytes) = content_png(&result);
    let (width, height, _) = decode_png(&png_bytes);
    assert_eq!((width, height), (4, 4));
    let mapping = &meta["image_mapping"];
    assert_eq!(mapping["column_axis"], json!("x"));
    assert_eq!(mapping["row_axis"], json!("y"));
    assert_eq!(mapping["normal_axis"], json!("z"));
    assert_eq!(mapping["column_direction"], json!(-1));
    assert_eq!(mapping["row_direction"], json!(1));
    assert_eq!(mapping["normal_projection"], json!("slice"));
    assert_eq!(mapping["fixed_normal_voxel_index"], json!(0));
    let expect_array = |value: &Value, expected: [f64; 3], label: &str| {
        let array = value
            .as_array()
            .unwrap_or_else(|| panic!("{label} not array"));
        assert_eq!(array.len(), 3, "{label}");
        for (index, (actual, wanted)) in array.iter().zip(expected).enumerate() {
            let actual = actual.as_f64().unwrap();
            assert!(
                (actual - wanted).abs() < 1e-9,
                "{label}[{index}] = {actual}, expected {wanted}"
            );
        }
    };
    expect_array(
        &mapping["origin_voxel"],
        [4.45 / 0.7, 0.4 / 0.8, 0.0],
        "origin_voxel",
    );
    expect_array(
        &mapping["column_step_voxel"],
        [-1.6 / 0.7, 0.0, 0.0],
        "column_step_voxel",
    );
    expect_array(
        &mapping["row_step_voxel"],
        [0.0, 1.6 / 0.8, 0.0],
        "row_step_voxel",
    );
    expect_array(
        &mapping["origin_patient_mm"],
        [-4.45, 0.4, 0.0],
        "origin_patient_mm",
    );
    expect_array(
        &mapping["column_step_patient_mm"],
        [1.6, 0.0, 0.0],
        "column_step_patient_mm",
    );
    expect_array(
        &mapping["row_step_patient_mm"],
        [0.0, 1.6, 0.0],
        "row_step_patient_mm",
    );
    session.finish();
}

#[test]
fn mcp_tilted_series_warns_and_reports_true_mapping_and_probe_positions() {
    let root = TempDir::new("mcp_tilted");
    let uid = "1.2.3.971.1";
    for k in 0..2usize {
        let samples: Vec<i32> = (0..6)
            .map(|i| (k * 30 + (i / 3) * 10 + (i % 3)) as i32)
            .collect();
        let mut spec = explicit_spec(
            uid,
            2,
            3,
            samples,
            [1.0, 1.0],
            [10.0, 20.0 + 2.0 * k as f64, 30.0 + 5.0 * k as f64],
        );
        spec.slice_spacing_hint = Some(5.0);
        root.write(&format!("tilted/{k}.dcm"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path());
    session.initialize();
    let probe = session.call_tool(
        "probe_voxel",
        json!({
            "directory": "tilted",
            "series_uid": uid,
            "x": 1,
            "y": 1,
            "z": 1
        }),
    );
    assert!(probe.get("isError").is_none(), "probe error: {probe:?}");
    let probe_json = content_json(&probe);
    assert_eq!(probe_json["value"], json!(41.0));
    assert_eq!(probe_json["patient_mm"], json!([11.0, 23.0, 35.0]));

    let render = session.call_tool(
        "render_slice",
        json!({
            "directory": "tilted",
            "series_uid": uid,
            "plane": "axial",
            "index": 1,
            "window": "127.5,255"
        }),
    );
    assert!(render.get("isError").is_none(), "render error: {render:?}");
    let (meta, _) = content_png(&render);
    let warnings = meta["warnings"].as_array().expect("warnings array");
    assert!(
        warnings.iter().any(|warning| {
            let text = warning.as_str().unwrap_or("").to_lowercase();
            text.contains("gantry tilt") && text.contains("21.801")
        }),
        "metadata warnings: {warnings:?}"
    );
    let mapping = &meta["image_mapping"];
    assert_eq!(mapping["origin_voxel"], json!([0.0, 0.0, 1.0]));
    assert_eq!(mapping["column_step_voxel"], json!([1.0, 0.0, 0.0]));
    assert_eq!(mapping["row_step_voxel"], json!([0.0, 1.0, 0.0]));
    assert_eq!(mapping["origin_patient_mm"], json!([10.0, 22.0, 35.0]));
    assert_eq!(mapping["column_step_patient_mm"], json!([1.0, 0.0, 0.0]));
    assert_eq!(mapping["row_step_patient_mm"], json!([0.0, 1.0, 0.0]));
    assert_eq!(mapping["shear_corrected"], json!(false));
    let tilt_deg = mapping["gantry_tilt_deg"].as_f64().expect("tilt angle");
    assert!((tilt_deg - (0.4f64).atan().to_degrees()).abs() < 1e-9);

    let coronal = session.call_tool(
        "render_slice",
        json!({
            "directory": "tilted",
            "series_uid": uid,
            "plane": "coronal",
            "index": 0,
            "window": "127.5,255"
        }),
    );
    assert!(
        coronal.get("isError").is_none(),
        "coronal error: {coronal:?}"
    );
    let (coronal_meta, _) = content_png(&coronal);
    assert_eq!(
        coronal_meta["image_mapping"]["shear_corrected"],
        json!(true)
    );
    session.finish();
}

#[test]
fn shear_corrected_mapping_documents_per_slice_drift_fallback() {
    let root = TempDir::new("shear_mapping");
    let uid = "1.2.3.7001.7";
    for k in 0..3usize {
        let rows = 2usize;
        let cols = 3usize;
        let mut samples = vec![50; rows * cols];
        if k == 2 {
            samples[1] = 200; // raw i=1, j=0 on slice 2
        }
        let mut spec = explicit_spec(
            uid,
            rows as u16,
            cols as u16,
            samples,
            [1.0, 1.0],
            [0.0, 0.5 * k as f64, k as f64],
        );
        spec.slice_spacing_hint = Some(1.0);
        root.write(&format!("shear/{k}.dcm"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path());
    session.initialize();
    let result = session.call_tool(
        "render_slice",
        json!({
            "directory": "shear",
            "series_uid": uid,
            "plane": "coronal",
            "index": 1,
            "window": "127.5,255"
        }),
    );
    assert!(result.get("isError").is_none(), "render error: {result:?}");
    let (meta, png) = content_png(&result);
    let (width, height, pixels) = decode_png(&png);
    assert_eq!((width, height), (3, 3));
    let mapping = &meta["image_mapping"];
    assert_eq!(mapping["shear_corrected"], json!(true));
    let formula = mapping["voxel_formula"]
        .as_str()
        .or_else(|| mapping["shear_fallback_formula"].as_str())
        .unwrap_or("")
        .to_lowercase();
    assert!(
        formula.contains("slice_drift_mm") && formula.contains("acquired"),
        "documented shear fallback must include per-slice drift: {mapping}"
    );
    assert_eq!(
        pixels[1], 200,
        "rendered pixel at col=1,row=0 comes from acquired raw (i=1,j=0,k=2)"
    );
    // Apply the documented shear fallback for screen pixel (col=1,row=0).
    let origin = mapping["origin_axis_mm"].as_array().unwrap();
    let col_step = mapping["column_step_mm"].as_array().unwrap();
    let row_step = mapping["row_step_mm"].as_array().unwrap();
    let drift = mapping["slice_drift_mm"].as_array().unwrap();
    let z = [0.0, 1.0, 2.0];
    let virtual_mm: Vec<f64> = (0..3)
        .map(|axis| {
            origin[axis].as_f64().unwrap()
                + 1.0 * col_step[axis].as_f64().unwrap()
                + 0.0 * row_step[axis].as_f64().unwrap()
        })
        .collect();
    let k = (0..2)
        .find(|&k| virtual_mm[2] >= z[k] - 1e-9 && virtual_mm[2] <= z[k + 1] + 1e-9)
        .unwrap_or(2);
    let k = if (virtual_mm[2] - z[k + 1]).abs() < 1e-9 {
        k + 1
    } else {
        k
    };
    let acquired_i = (virtual_mm[0] - drift[k][0].as_f64().unwrap()) / 1.0;
    let acquired_j = (virtual_mm[1] - drift[k][1].as_f64().unwrap()) / 1.0;
    assert!((acquired_i - 1.0).abs() < 1e-9, "acquired i={acquired_i}");
    assert!((acquired_j - 0.0).abs() < 1e-9, "acquired j={acquired_j}");
    session.finish();
}
