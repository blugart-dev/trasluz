use super::*;

#[test]
fn mcp_render_probe_edges_presets_and_size_cap_are_correct() {
    let root = TempDir::new("mcp_render");
    let uid = "1.2.3.931.1";
    write_series(
        &root,
        "render/a",
        uid,
        "CT",
        3,
        4,
        3,
        [1.0, 1.0],
        1.0,
        |x, y, k| (k * 60 + y * 10 + x) as i32,
    );
    let mut session = Session::start(root.path());
    session.initialize();

    // Explicit window axial slice with identity mapping.
    let result = session.call_tool(
        "render_slice",
        json!({
            "directory": "render",
            "series_uid": uid,
            "plane": "axial",
            "index": 1,
            "window": "127.5,255"
        }),
    );
    assert!(
        result.get("isError").is_none(),
        "render_slice error: {result:?}"
    );
    let (meta, png_bytes) = content_png(&result);
    assert_eq!(meta["plane"], json!("axial"));
    assert_eq!(meta["index"], json!(1));
    assert_eq!(meta["width"], json!(4));
    assert_eq!(meta["height"], json!(3));
    assert_eq!(meta["mm_per_pixel"], json!(1.0));
    assert_eq!(meta["window"]["center"], json!(127.5));
    assert_eq!(meta["window"]["width"], json!(255.0));
    assert_eq!(meta["window"]["source"], json!("explicit"));
    assert_eq!(meta["screen_edges"]["left"]["code"], json!("R"));
    assert_eq!(meta["screen_edges"]["right"]["code"], json!("L"));
    assert_eq!(meta["screen_edges"]["top"]["code"], json!("A"));
    assert_eq!(meta["screen_edges"]["bottom"]["code"], json!("P"));
    let (width, height, pixels) = decode_png(&png_bytes);
    assert_eq!((width, height), (4, 3));
    assert_eq!(pixels, vec![60, 61, 62, 63, 70, 71, 72, 73, 80, 81, 82, 83]);

    // Coronal/sagittal screen edge patient directions.
    let coronal = session.call_tool(
        "render_slice",
        json!({
            "directory": "render",
            "series_uid": uid,
            "plane": "coronal",
            "index": 0,
            "window": "127.5,255"
        }),
    );
    let (meta, _) = content_png(&coronal);
    assert_eq!(meta["screen_edges"]["left"]["code"], json!("R"));
    assert_eq!(meta["screen_edges"]["right"]["code"], json!("L"));
    assert_eq!(meta["screen_edges"]["top"]["code"], json!("S"));
    assert_eq!(meta["screen_edges"]["bottom"]["code"], json!("I"));
    let sagittal = session.call_tool(
        "render_slice",
        json!({
            "directory": "render",
            "series_uid": uid,
            "plane": "sagittal",
            "index": 0,
            "window": "127.5,255"
        }),
    );
    let (meta, _) = content_png(&sagittal);
    assert_eq!(meta["screen_edges"]["left"]["code"], json!("A"));
    assert_eq!(meta["screen_edges"]["right"]["code"], json!("P"));
    assert_eq!(meta["screen_edges"]["top"]["code"], json!("S"));
    assert_eq!(meta["screen_edges"]["bottom"]["code"], json!("I"));

    // MIP has index null and takes max before windowing.
    let mip = session.call_tool(
        "render_mip",
        json!({
            "directory": "render",
            "series_uid": uid,
            "plane": "axial",
            "window": "127.5,255"
        }),
    );
    assert!(mip.get("isError").is_none(), "render_mip error: {mip:?}");
    let (meta, png_bytes) = content_png(&mip);
    assert_eq!(meta["plane"], json!("axial"));
    assert_eq!(meta["index"], Value::Null);
    let (_, _, pixels) = decode_png(&png_bytes);
    assert_eq!(
        pixels,
        vec![120, 121, 122, 123, 130, 131, 132, 133, 140, 141, 142, 143]
    );

    // Window presets and modality default (CT -> soft-tissue).
    let default_window = session.call_tool(
        "render_slice",
        json!({
            "directory": "render",
            "series_uid": uid,
            "plane": "axial",
            "index": 0
        }),
    );
    let (meta, _) = content_png(&default_window);
    assert_eq!(meta["window"]["source"], json!("modality_default"));
    assert_eq!(meta["window"]["name"], json!("soft-tissue"));
    assert_eq!(meta["window"]["center"], json!(40.0));
    assert_eq!(meta["window"]["width"], json!(400.0));
    for (preset, center, width) in [
        ("lung", -600.0, 1500.0),
        ("soft-tissue", 40.0, 400.0),
        ("bone", 400.0, 1800.0),
        ("brain", 40.0, 80.0),
    ] {
        let result = session.call_tool(
            "render_slice",
            json!({
                "directory": "render",
                "series_uid": uid,
                "plane": "axial",
                "index": 0,
                "window": preset
            }),
        );
        assert!(
            result.get("isError").is_none(),
            "preset {preset}: {result:?}"
        );
        let (meta, _) = content_png(&result);
        assert_eq!(meta["window"]["source"], json!("preset"));
        assert_eq!(meta["window"]["name"], json!(preset));
        assert_eq!(meta["window"]["center"], json!(center));
        assert_eq!(meta["window"]["width"], json!(width));
    }
    let mr_uid = "1.2.3.931.3";
    write_series(
        &root,
        "mr/a",
        mr_uid,
        "MR",
        2,
        2,
        1,
        [1.0, 1.0],
        1.0,
        |x, y, _| (x + y) as i32,
    );
    let mr_default = session.call_tool(
        "render_slice",
        json!({
            "directory": "mr",
            "series_uid": mr_uid,
            "plane": "axial",
            "index": 0
        }),
    );
    let (meta, _) = content_png(&mr_default);
    assert_eq!(meta["window"]["source"], json!("auto"));
    assert_eq!(meta["window"]["name"], json!("auto"));
    assert_eq!(meta["window"]["modality"], json!("MR"));
    assert!(
        meta["window"]["center"]
            .as_f64()
            .is_some_and(f64::is_finite)
    );
    assert!(
        meta["window"]["width"]
            .as_f64()
            .is_some_and(|width| width.is_finite() && width > 0.0)
    );

    // Probe returns rescaled value and patient mm.
    let probe = session.call_tool(
        "probe_voxel",
        json!({
            "directory": "render",
            "series_uid": uid,
            "x": 2,
            "y": 1,
            "z": 2
        }),
    );
    let probe_payload = content_json(&probe);
    assert_eq!(probe_payload["value"], json!(132.0));
    assert_eq!(probe_payload["patient_mm"], json!([2.0, 1.0, 2.0]));

    // Image cap: anisotropic spacing, long side capped by max_size.
    let aniso_uid = "1.2.3.931.2";
    write_series(
        &root,
        "aniso/a",
        aniso_uid,
        "CT",
        4,
        5,
        2,
        [2.0, 3.0],
        2.0,
        |x, y, k| (k * 50 + y * 10 + x) as i32,
    );
    let capped = session.call_tool(
        "render_slice",
        json!({
            "directory": "aniso",
            "series_uid": aniso_uid,
            "plane": "axial",
            "index": 0,
            "window": "127.5,255",
            "max_size": 4
        }),
    );
    assert!(capped.get("isError").is_none(), "capped error: {capped:?}");
    let (meta, png_bytes) = content_png(&capped);
    let (width, height, _) = decode_png(&png_bytes);
    assert_eq!(width, meta["width"].as_u64().unwrap() as u32);
    assert_eq!(height, meta["height"].as_u64().unwrap() as u32);
    assert!(
        width.max(height) <= 4,
        "image not capped: {}x{}",
        width,
        height
    );
    assert_eq!(width, 4);
    let mm = meta["mm_per_pixel"].as_f64().unwrap();
    assert!((mm - 3.75).abs() < 1e-9, "mm_per_pixel {mm}");

    // Server-level configurable default cap.
    let mut capped_session = Session::start_with_args(root.path(), &["--max-size", "4"]);
    capped_session.initialize();
    let result = capped_session.call_tool(
        "render_slice",
        json!({
            "directory": "aniso",
            "series_uid": aniso_uid,
            "plane": "axial",
            "index": 0,
            "window": "127.5,255"
        }),
    );
    let (meta, png_bytes) = content_png(&result);
    let (width, height, _) = decode_png(&png_bytes);
    assert!(width.max(height) <= 4);
    assert_eq!(width, 4);
    assert_eq!(meta["mm_per_pixel"], json!(3.75));
    capped_session.finish();

    // Bad arguments and invalid window/index produce errors but keep serving.
    let bad_plane = session.request(
        "tools/call",
        json!({
            "name": "render_slice",
            "arguments": {
                "directory": "render",
                "series_uid": uid,
                "plane": "diagonal",
                "index": 0
            }
        }),
    );
    assert_rpc_error(&bad_plane, -32602);
    let bad_window = session.request(
        "tools/call",
        json!({
            "name": "render_slice",
            "arguments": {
                "directory": "render",
                "series_uid": uid,
                "plane": "axial",
                "index": 0,
                "window": "huge"
            }
        }),
    );
    assert_rpc_error(&bad_window, -32602);
    let bad_index = session.call_tool(
        "render_slice",
        json!({
            "directory": "render",
            "series_uid": uid,
            "plane": "axial",
            "index": 99
        }),
    );
    assert_tool_error(&bad_index);
    let ping = session.request("ping", json!({}));
    assert_eq!(ping["result"], json!({}));
    session.finish();
}

#[test]
fn mcp_non_ct_auto_window_ignores_outliers_and_rejects_ct_presets() {
    let root = TempDir::new("mcp_auto_window");
    let uid = "1.2.3.935.1";
    let rows = 8u16;
    let cols = 8u16;
    let slices = 4usize;
    write_series(
        &root,
        "mr/a",
        uid,
        "MR",
        rows,
        cols,
        slices,
        [1.0, 1.0],
        1.0,
        |x, y, k| {
            if x == 0 && y == 0 && k < 2 {
                60_000
            } else {
                (((x + y * 8 + k * 64) * 7) % 1854) as i32
            }
        },
    );
    let mut values: Vec<f64> = Vec::new();
    for k in 1..2 {
        for y in 0..usize::from(rows) {
            for x in 0..usize::from(cols) {
                let value = if x == 0 && y == 0 && k < 2 {
                    60_000.0
                } else {
                    (((x + y * 8 + k * 64) * 7) % 1854) as f64
                };
                values.push(value);
            }
        }
    }
    values.sort_by(f64::total_cmp);
    let low = percentile(&values, 0.02);
    let high = percentile(&values, 0.98);
    let expected_center = (low + high) * 0.5;
    let expected_width = high - low;
    assert!(
        expected_center > 400.0 && expected_center < 1400.0,
        "test fixture center {expected_center}"
    );
    assert!(
        expected_width > 200.0 && expected_width < 3000.0,
        "test fixture width {expected_width}"
    );

    let mut session = Session::start(root.path());
    session.initialize();

    // A non-CT volume with no window gets a data-derived auto window.
    let result = session.call_tool(
        "render_slice",
        json!({
            "directory": "mr",
            "series_uid": uid,
            "plane": "axial",
            "index": 1
        }),
    );
    assert!(
        result.get("isError").is_none(),
        "auto render error: {result:?}"
    );
    let (meta, png_bytes) = content_png(&result);
    assert_eq!(meta["window"]["source"], json!("auto"));
    assert_eq!(meta["window"]["name"], json!("auto"));
    assert_eq!(meta["window"]["preset"], json!("auto"));
    assert_eq!(meta["window"]["modality"], json!("MR"));
    let center = meta["window"]["center"].as_f64().unwrap();
    let width = meta["window"]["width"].as_f64().unwrap();
    assert!(
        (center - expected_center).abs() < 1e-9,
        "auto center {center}, expected {expected_center}"
    );
    assert!(
        (width - expected_width).abs() < 1e-9,
        "auto width {width}, expected {expected_width}"
    );
    assert!(width < 3000.0, "outliers polluted auto width {width}");
    let (_, _, pixels) = decode_png(&png_bytes);
    assert!(
        pixels.iter().any(|&pixel| pixel < 64) && pixels.iter().any(|&pixel| pixel > 192),
        "auto window produced a flat/saturated MR image: min={} max={}",
        pixels.iter().min().unwrap(),
        pixels.iter().max().unwrap()
    );

    // Auto window is cached/deterministic on repeat.
    let repeat = session.call_tool(
        "render_slice",
        json!({
            "directory": "mr",
            "series_uid": uid,
            "plane": "axial",
            "index": 1
        }),
    );
    let (repeat_meta, repeat_png) = content_png(&repeat);
    assert_eq!(repeat_meta["window"], meta["window"]);
    assert_eq!(repeat_png, png_bytes);

    // CT Hounsfield presets are rejected for non-CT series with a clear message.
    for preset in ["lung", "soft-tissue", "bone", "brain"] {
        let response = session.request(
            "tools/call",
            json!({
                "name": "render_slice",
                "arguments": {
                    "directory": "mr",
                    "series_uid": uid,
                    "plane": "axial",
                    "index": 1,
                    "window": preset
                }
            }),
        );
        assert_rpc_error(&response, -32602);
        let message = response["error"]["message"]
            .as_str()
            .unwrap()
            .to_lowercase();
        assert!(
            message.contains("ct") && message.contains("preset") && message.contains("mr"),
            "preset {preset} rejection message unclear: {message}"
        );
    }
    let named = session.request(
        "tools/call",
        json!({
            "name": "render_mip",
            "arguments": {
                "directory": "mr",
                "series_uid": uid,
                "plane": "axial",
                "window_preset": "brain"
            }
        }),
    );
    assert_rpc_error(&named, -32602);

    // Explicit windows still work for non-CT data.
    let explicit = session.call_tool(
        "render_slice",
        json!({
            "directory": "mr",
            "series_uid": uid,
            "plane": "axial",
            "index": 1,
            "window": "300,1200"
        }),
    );
    assert!(explicit.get("isError").is_none());
    let (meta, _) = content_png(&explicit);
    assert_eq!(meta["window"]["source"], json!("explicit"));
    assert_eq!(meta["window"]["center"], json!(300.0));
    assert_eq!(meta["window"]["width"], json!(1200.0));
    session.finish();
}

#[test]
fn mcp_render_metadata_reports_volume_warnings() {
    let root = TempDir::new("mcp_warnings");
    let uid = "1.2.3.963.1";
    for (k, z) in [(0usize, 0.0), (1, 1.0), (2, 3.0)] {
        let mut spec = explicit_spec(
            uid,
            1,
            1,
            vec![10 + k as i32 * 10],
            [1.0, 1.0],
            [0.0, 0.0, z],
        );
        spec.slice_spacing_hint = Some(1.0);
        root.write(&format!("warn/{k}.dcm"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path());
    session.initialize();
    for (tool, arguments) in [
        (
            "render_slice",
            json!({
                "directory": "warn",
                "series_uid": uid,
                "plane": "axial",
                "index": 0,
                "window": "127.5,255"
            }),
        ),
        (
            "render_mip",
            json!({
                "directory": "warn",
                "series_uid": uid,
                "plane": "axial",
                "window": "127.5,255"
            }),
        ),
    ] {
        let result = session.call_tool(tool, arguments);
        assert!(result.get("isError").is_none(), "{tool}: {result:?}");
        let (meta, _) = content_png(&result);
        let warnings = meta["warnings"].as_array().expect("warnings array");
        assert!(
            !warnings.is_empty(),
            "{tool} metadata lacks warnings: {meta}"
        );
        assert!(
            warnings.iter().any(|warning| warning
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("missing")),
            "{tool} warnings should mention missing slices: {warnings:?}"
        );
    }
    session.finish();
}

#[test]
fn mcp_render_metadata_and_list_series_warn_for_lossy_compression() {
    let root = TempDir::new("mcp_lossy");
    let uid = "1.2.3.981.1";
    for (k, z) in (0..2).map(|k| (k, k as f64)) {
        let mut spec = ImageSpec::new(uid, 8, 8, Vec::new());
        spec.modality = "CT".to_string();
        spec.bits_allocated = 8;
        spec.bits_stored = Some(8);
        spec.high_bit = Some(7);
        spec.ipp = [0.0, 0.0, z];
        let samples = vec![100 + k as u16 * 10; 64];
        let encoded = encode_dct_jpeg(&DctJpegSpec {
            width: 8,
            height: 8,
            precision: 8,
            restart_interval: 0,
            samples: &samples,
            quant: &flat_quant_table(),
        });
        root.write(
            &format!("lossy/{k}.dcm"),
            &jpeg_dicom_file(&spec, TS_JPEG_BASELINE, &[], &[encoded.stream]),
        );
    }
    let mut session = Session::start(root.path());
    session.initialize();
    let listed = session.call_tool("list_series", json!({"directory": "lossy"}));
    assert!(listed.get("isError").is_none(), "list error: {listed:?}");
    let list_json = content_json(&listed);
    let warnings = list_json["series"][0]["warnings"]
        .as_array()
        .expect("list warnings");
    assert!(
        warnings.iter().any(|warning| warning
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("lossy compressed")),
        "list warnings: {warnings:?}"
    );
    for (tool, arguments) in [
        (
            "render_slice",
            json!({
                "directory": "lossy",
                "series_uid": uid,
                "plane": "axial",
                "index": 0,
                "window": "127.5,255"
            }),
        ),
        (
            "render_mip",
            json!({
                "directory": "lossy",
                "series_uid": uid,
                "plane": "axial",
                "window": "127.5,255"
            }),
        ),
    ] {
        let result = session.call_tool(tool, arguments);
        assert!(result.get("isError").is_none(), "{tool}: {result:?}");
        let (meta, _) = content_png(&result);
        let warnings = meta["warnings"].as_array().expect("warnings array");
        assert!(
            warnings.iter().any(|warning| warning
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("lossy compressed")),
            "{tool} metadata warnings: {warnings:?}"
        );
    }
    session.finish();
}
