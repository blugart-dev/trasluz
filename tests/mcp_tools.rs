mod common;

use common::mcp::*;
use common::*;
use serde_json::json;
#[test]
fn mcp_image_coordinates_probe_and_region_return_native_voxel() {
    let root = TempDir::new("imgcoords");
    let uid = "1.2.3.990.1";
    write_series(
        &root,
        "pet/p",
        uid,
        "PT",
        4,
        5,
        2,
        [4.0, 4.0],
        3.0,
        |x, y, k| (k * 100 + y * 10 + x) as i32,
    );
    let mut session = Session::start(root.path());
    session.initialize();
    let rendered = session.call_tool(
        "render_slice",
        json!({
            "directory": "pet",
            "series_uid": uid,
            "plane": "axial",
            "index": 0,
            "window": "50,100"
        }),
    );
    assert!(rendered.get("isError").is_none(), "{rendered:?}");
    let (meta, _) = content_png(&rendered);
    let width = meta["width"].as_u64().unwrap() as usize;
    let height = meta["height"].as_u64().unwrap() as usize;
    assert!(
        width > 5 && height > 4,
        "PET render should be resampled larger than native: {width}x{height}"
    );
    let mapping = &meta["image_mapping"];
    let origin = mapping["origin_voxel"].as_array().unwrap();
    let col_step = mapping["column_step_voxel"].as_array().unwrap();
    let row_step = mapping["row_step_voxel"].as_array().unwrap();
    let mut chosen = None;
    for row in 0..height {
        for col in 0..width {
            let x = origin[0].as_f64().unwrap()
                + col as f64 * col_step[0].as_f64().unwrap()
                + row as f64 * row_step[0].as_f64().unwrap();
            let y = origin[1].as_f64().unwrap()
                + col as f64 * col_step[1].as_f64().unwrap()
                + row as f64 * row_step[1].as_f64().unwrap();
            if x.round() as i64 == 2 && y.round() as i64 == 1 {
                chosen = Some((col, row));
                break;
            }
        }
        if chosen.is_some() {
            break;
        }
    }
    let (col, row) = chosen.expect("image pixel mapping to native voxel (2,1)");
    let probe = session.call_tool(
        "probe_voxel",
        json!({
            "directory": "pet",
            "series_uid": uid,
            "plane": "axial",
            "index": 0,
            "size": {"width": width, "height": height},
            "x": col,
            "y": row
        }),
    );
    assert!(probe.get("isError").is_none(), "probe error: {probe:?}");
    let payload = content_json(&probe);
    assert_eq!(payload["value"], json!(12.0), "{payload:?}");
    assert_eq!(payload["voxel"]["x"], json!(2), "{payload:?}");
    assert_eq!(payload["voxel"]["y"], json!(1), "{payload:?}");
    assert_eq!(payload["voxel"]["z"], json!(0), "{payload:?}");

    // A flipped native slice: rendered image columns run right-to-left.
    let flip_uid = "1.2.3.990.2";
    for k in 0..1 {
        let samples: Vec<i32> = (0..20).map(|i| i + k * 100).collect();
        let mut spec = explicit_spec(flip_uid, 4, 5, samples, [1.0, 1.0], [0.0, 0.0, k as f64]);
        spec.iop = [-1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        root.write(&format!("flip/f_{k}.dcm"), &image_bytes(&spec));
    }
    let region = session.call_tool(
        "region_statistics",
        json!({
            "directory": "flip",
            "series_uid": flip_uid,
            "plane": "axial",
            "index": 0,
            "size": {"width": 5, "height": 4},
            "shape": "rectangle",
            "x": 0,
            "y": 0,
            "width": 2,
            "height": 1
        }),
    );
    assert!(region.get("isError").is_none(), "region error: {region:?}");
    let stats = content_json(&region);
    assert_eq!(stats["count"], json!(2), "{stats:?}");
    assert_eq!(stats["min"], json!(3.0), "{stats:?}");
    assert_eq!(stats["max"], json!(4.0), "{stats:?}");
    assert_eq!(stats["voxel"]["x"], json!(3), "{stats:?}");
    assert_eq!(stats["voxel"]["y"], json!(0), "{stats:?}");
    assert_eq!(stats["voxel"]["width"], json!(2), "{stats:?}");
    assert_eq!(stats["voxel"]["height"], json!(1), "{stats:?}");
    session.finish();
}

#[test]
fn mcp_auto_window_uses_displayed_data_and_ignores_background() {
    let root = TempDir::new("auto");
    let uid = "1.2.3.991.1";
    for k in 0..2usize {
        let foreground = if k == 0 { 10 } else { 200 };
        let mut samples = vec![0; 16];
        for y in 0..4usize {
            for x in 0..4usize {
                if x < 2 && y < 2 {
                    samples[y * 4 + x] = foreground;
                }
            }
        }
        let mut spec = explicit_spec(uid, 4, 4, samples, [1.0, 1.0], [0.0, 0.0, k as f64]);
        spec.modality = "MR".to_string();
        spec.slice_spacing_hint = Some(1.0);
        root.write(&format!("mr/a_{k}.dcm"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path());
    session.initialize();
    let slice0 = session.call_tool(
        "render_slice",
        json!({
            "directory": "mr",
            "series_uid": uid,
            "plane": "axial",
            "index": 0
        }),
    );
    assert!(slice0.get("isError").is_none(), "{slice0:?}");
    let (meta, _) = content_png(&slice0);
    assert_eq!(meta["window"]["source"], json!("auto"));
    assert_eq!(meta["window"]["center"], json!(10.0), "{meta:?}");
    assert_eq!(meta["window"]["width"], json!(1.0), "{meta:?}");

    let slice1 = session.call_tool(
        "render_slice",
        json!({
            "directory": "mr",
            "series_uid": uid,
            "plane": "axial",
            "index": 1
        }),
    );
    let (meta1, _) = content_png(&slice1);
    assert_eq!(meta1["window"]["center"], json!(200.0), "{meta1:?}");
    assert_eq!(meta1["window"]["width"], json!(1.0), "{meta1:?}");

    let mip = session.call_tool(
        "render_mip",
        json!({
            "directory": "mr",
            "series_uid": uid,
            "plane": "axial"
        }),
    );
    assert!(mip.get("isError").is_none(), "{mip:?}");
    let (meta_mip, mip_png) = content_png(&mip);
    assert_eq!(meta_mip["window"]["center"], json!(200.0), "{meta_mip:?}");
    assert_eq!(meta_mip["window"]["width"], json!(1.0), "{meta_mip:?}");
    let (_, _, pixels) = decode_png(&mip_png);
    assert!(
        pixels.iter().any(|&pixel| pixel < 200) && pixels.iter().any(|&pixel| pixel > 50),
        "MIP should preserve contrast without clipping: {pixels:?}"
    );
    session.finish();
}

#[test]
fn mcp_volume_extrema_and_line_profile_report_voxel_and_mm() {
    let root = TempDir::new("extrema");
    let uid = "1.2.3.992.1";
    for k in 0..2usize {
        let mut samples = Vec::new();
        for y in 0..3usize {
            for x in 0..4usize {
                samples.push((x + y * 10 + k * 100) as i32);
            }
        }
        let mut spec = explicit_spec(
            uid,
            3,
            4,
            samples,
            [1.5, 2.5],
            [10.0, 20.0, 30.0 + k as f64 * 2.0],
        );
        spec.slice_spacing_hint = Some(2.0);
        root.write(&format!("ext/e_{k}.dcm"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path());
    session.initialize();
    let extrema = session.call_tool(
        "volume_extrema",
        json!({"directory": "ext", "series_uid": uid}),
    );
    assert!(extrema.get("isError").is_none(), "{extrema:?}");
    let data = content_json(&extrema);
    assert_eq!(data["max"]["value"], json!(123.0), "{data:?}");
    assert_eq!(data["max"]["voxel"], json!({"x": 3, "y": 2, "z": 1}));
    assert_eq!(data["max"]["patient_mm"], json!([17.5, 23.0, 32.0]));
    assert_eq!(data["min"]["value"], json!(0.0), "{data:?}");
    assert_eq!(data["min"]["voxel"], json!({"x": 0, "y": 0, "z": 0}));
    assert_eq!(data["min"]["patient_mm"], json!([10.0, 20.0, 30.0]));

    let boxed = session.call_tool(
        "volume_extrema",
        json!({
            "directory": "ext",
            "series_uid": uid,
            "box": {"x0": 1, "y0": 0, "z0": 0, "x1": 3, "y1": 2, "z1": 2}
        }),
    );
    assert!(boxed.get("isError").is_none(), "{boxed:?}");
    let box_data = content_json(&boxed);
    assert_eq!(box_data["max"]["value"], json!(112.0), "{box_data:?}");
    assert_eq!(box_data["max"]["voxel"], json!({"x": 2, "y": 1, "z": 1}));
    assert_eq!(box_data["min"]["value"], json!(1.0), "{box_data:?}");
    assert_eq!(box_data["min"]["voxel"], json!({"x": 1, "y": 0, "z": 0}));

    let line = session.call_tool(
        "line_profile",
        json!({
            "directory": "ext",
            "series_uid": uid,
            "start": {"x": 0, "y": 0, "z": 0},
            "end": {"x": 3, "y": 0, "z": 0}
        }),
    );
    assert!(line.get("isError").is_none(), "{line:?}");
    let profile = content_json(&line);
    assert!((profile["length_mm"].as_f64().unwrap() - 7.5).abs() < 1e-9);
    assert_eq!(profile["samples"][0]["value"], json!(0.0));
    assert_eq!(profile["samples"][0]["distance_mm"], json!(0.0));
    let last = profile["samples"].as_array().unwrap().last().unwrap();
    assert!((last["value"].as_f64().unwrap() - 3.0).abs() < 1e-9);
    assert!((last["distance_mm"].as_f64().unwrap() - 7.5).abs() < 1e-9);
    assert_eq!(last["patient_mm"], json!([17.5, 20.0, 30.0]));
    session.finish();
}

#[test]
fn mcp_list_studies_is_recursive_paginated_compact_and_date_free() {
    let root = TempDir::new("discovery");
    write_tagged_series(
        &root,
        "site/a/study1/s1",
        "1.2.3.900.1.1",
        "MR",
        "1.2.3.900.1",
        "Brain Study",
        "T1",
        "BRAIN",
        2,
    );
    write_tagged_series(
        &root,
        "site/a/study1/s2",
        "1.2.3.900.1.2",
        "MR",
        "1.2.3.900.1",
        "Brain Study",
        "FLAIR",
        "BRAIN",
        1,
    );
    write_tagged_series(
        &root,
        "site/b/study2/s1",
        "1.2.3.900.2.1",
        "CT",
        "1.2.3.900.2",
        "Chest Study",
        "Lung",
        "CHEST",
        1,
    );
    write_tagged_series(
        &root,
        "site/b/study2/s2",
        "1.2.3.900.2.2",
        "CT",
        "1.2.3.900.2",
        "Chest Study",
        "Mediastinum",
        "CHEST",
        1,
    );
    let mut session = Session::start_with_args(root.path(), &["--show-free-text"]);
    session.initialize();
    let page1 = session.call_tool("list_studies", json!({"limit": 1}));
    assert!(page1.get("isError").is_none(), "{page1:?}");
    let first = content_json(&page1);
    assert_eq!(first["total"], json!(2), "{first:?}");
    assert_eq!(first["offset"], json!(0));
    assert_eq!(first["has_more"], json!(true));
    assert_eq!(first["next_offset"], json!(1));
    assert_eq!(first["studies"].as_array().unwrap().len(), 1);
    let study = &first["studies"][0];
    assert_eq!(study["study_uid"], json!("1.2.3.900.1"));
    assert_eq!(study["description"], json!("Brain Study"));
    assert_eq!(study["body_part"], json!("BRAIN"));
    let series = study["series"].as_array().unwrap();
    assert_eq!(series.len(), 2, "{study:?}");
    let descriptions: Vec<&str> = series
        .iter()
        .map(|entry| entry["description"].as_str().unwrap())
        .collect();
    assert!(descriptions.contains(&"T1") && descriptions.contains(&"FLAIR"));
    assert!(
        series
            .iter()
            .all(|entry| entry["body_part"] == json!("BRAIN"))
    );

    let page2 = session.call_tool("list_studies", json!({"limit": 1, "offset": 1}));
    let second = content_json(&page2);
    assert_eq!(second["studies"].as_array().unwrap().len(), 1);
    assert_eq!(second["has_more"], json!(false));
    assert_eq!(second["studies"][0]["study_uid"], json!("1.2.3.900.2"));
    assert_eq!(second["studies"][0]["body_part"], json!("CHEST"));

    let raw = page1.to_string() + &page2.to_string() + &session.last_raw;
    for secret in [
        "DOE^JOHN",
        "PATIENT-SECRET-123",
        "19700101",
        "20240101",
        "20240102",
    ] {
        assert!(
            !raw.contains(secret),
            "discovery leaked identity/date {secret}: {raw}"
        );
    }
    session.finish();
}

#[test]
fn mcp_compact_by_default_and_detail_on_request() {
    let root = TempDir::new("compact");
    let uid = "1.2.3.994.1";
    write_series(
        &root,
        "c/v",
        uid,
        "CT",
        4,
        4,
        12,
        [1.0, 1.0],
        1.5,
        |x, y, k| (x + y * 4 + k * 16) as i32,
    );
    let mut session = Session::start(root.path());
    session.initialize();
    let compact = session.call_tool(
        "render_slice",
        json!({
            "directory": "c",
            "series_uid": uid,
            "plane": "axial",
            "index": 0,
            "window": "10,200"
        }),
    );
    assert!(compact.get("isError").is_none(), "{compact:?}");
    let compact_raw = session.last_raw.clone();
    let (compact_meta, _) = content_png(&compact);
    assert!(
        compact_meta["image_mapping"]
            .get("slice_positions_mm")
            .is_none(),
        "compact render should not repeat every slice position: {compact_meta}"
    );

    let detailed = session.call_tool(
        "render_slice",
        json!({
            "directory": "c",
            "series_uid": uid,
            "plane": "axial",
            "index": 0,
            "window": "10,200",
            "detail": true
        }),
    );
    assert!(detailed.get("isError").is_none(), "{detailed:?}");
    let detailed_meta = content_json(&detailed);
    assert_eq!(
        detailed_meta["image_mapping"]["slice_positions_mm"]
            .as_array()
            .expect("detailed slice positions")
            .len(),
        12
    );
    let detailed_raw = session.last_raw.clone();
    assert!(
        detailed_raw.len() > compact_raw.len(),
        "detail response should be larger than compact"
    );

    let compact_list = session.call_tool("list_series", json!({"directory": "c"}));
    assert!(compact_list.get("isError").is_none(), "{compact_list:?}");
    let compact_list_json = content_json(&compact_list);
    assert!(
        compact_list_json.get("skipped").is_none(),
        "compact list_series should not include full skipped entries: {compact_list_json}"
    );
    assert!(compact_list_json.get("skipped_count").is_some());
    let detailed_list = session.call_tool("list_series", json!({"directory": "c", "detail": true}));
    let detailed_list_json = content_json(&detailed_list);
    assert!(detailed_list_json["skipped"].is_array());
    session.finish();
}

#[test]
fn mcp_index_error_range_circle_rejection_and_crop_zoom() {
    let root = TempDir::new("crop");
    let uid = "1.2.3.995.1";
    write_series(
        &root,
        "g/v",
        uid,
        "CT",
        6,
        8,
        4,
        [1.0, 1.0],
        1.0,
        |x, y, k| (k * 100 + y * 10 + x) as i32,
    );
    let mut session = Session::start(root.path());
    session.initialize();
    let bad_index = session.call_tool(
        "render_slice",
        json!({
            "directory": "g",
            "series_uid": uid,
            "plane": "axial",
            "index": 4,
            "window": "0,1000"
        }),
    );
    assert_tool_error(&bad_index);
    let message = content_text(&bad_index);
    assert!(message.contains("0..3"), "index error range: {message}");
    assert!(
        !message.contains("0..4"),
        "index error range off by one: {message}"
    );

    let clipped_circle = session.call_tool(
        "region_statistics",
        json!({
            "directory": "g",
            "series_uid": uid,
            "slice": 0,
            "shape": "circle",
            "center_x": 0,
            "center_y": 0,
            "radius": 2
        }),
    );
    assert_tool_error(&clipped_circle);

    let full = session.call_tool(
        "render_slice",
        json!({
            "directory": "g",
            "series_uid": uid,
            "plane": "axial",
            "index": 0,
            "window": "0,1000"
        }),
    );
    let (full_meta, full_png) = content_png(&full);
    assert_eq!(full_meta["width"], json!(8));
    assert_eq!(full_meta["height"], json!(6));
    let (_, _, full_pixels) = decode_png(&full_png);

    let cropped = session.call_tool(
        "render_slice",
        json!({
            "directory": "g",
            "series_uid": uid,
            "plane": "axial",
            "index": 0,
            "window": "0,1000",
            "crop": {"x": 2, "y": 1, "width": 4, "height": 3}
        }),
    );
    assert!(cropped.get("isError").is_none(), "{cropped:?}");
    let (crop_meta, crop_png) = content_png(&cropped);
    assert_eq!(crop_meta["width"], json!(4));
    assert_eq!(crop_meta["height"], json!(3));
    let (width, height, crop_pixels) = decode_png(&crop_png);
    assert_eq!((width, height), (4, 3));
    let mut expected = Vec::new();
    for row in 1..4 {
        expected.extend_from_slice(&full_pixels[row * 8 + 2..row * 8 + 6]);
    }
    assert_eq!(crop_pixels, expected);
    assert_eq!(crop_meta["mm_per_pixel"], full_meta["mm_per_pixel"]);

    let zoomed = session.call_tool(
        "render_slice",
        json!({
            "directory": "g",
            "series_uid": uid,
            "plane": "axial",
            "index": 0,
            "window": "0,1000",
            "crop": {"x": 2, "y": 1, "width": 4, "height": 3},
            "zoom": 2
        }),
    );
    assert!(zoomed.get("isError").is_none(), "{zoomed:?}");
    let (zoom_meta, zoom_png) = content_png(&zoomed);
    assert_eq!(zoom_meta["width"], json!(8));
    assert_eq!(zoom_meta["height"], json!(6));
    let (zw, zh, _) = decode_png(&zoom_png);
    assert_eq!((zw, zh), (8, 6));
    assert!((zoom_meta["mm_per_pixel"].as_f64().unwrap() - 0.5).abs() < 1e-9);

    let mip_crop = session.call_tool(
        "render_mip",
        json!({
            "directory": "g",
            "series_uid": uid,
            "plane": "axial",
            "window": "0,1000",
            "crop": {"x": 1, "y": 1, "width": 3, "height": 2}
        }),
    );
    assert!(mip_crop.get("isError").is_none(), "{mip_crop:?}");
    let (mip_meta, _) = content_png(&mip_crop);
    assert_eq!(mip_meta["width"], json!(3));
    assert_eq!(mip_meta["height"], json!(2));
    session.finish();
}

#[test]
fn line_profile_rejects_points_outside_volume_along_slice_axis() {
    let root = TempDir::new("line_z");
    let uid = "1.2.3.9901.1";
    for k in 0..2usize {
        let mut spec = ImageSpec::new(uid, 2, 2, vec![k as i32 * 10 + 1; 4]);
        spec.ipp = [0.0, 0.0, k as f64 * 2.0];
        spec.slice_spacing_hint = Some(2.0);
        root.write(&format!("line/l_{k}.dcm"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path());
    session.initialize();
    for (start, end) in [
        ([0.0, 0.0, -5.0], [0.0, 0.0, 2.0]),
        ([0.0, 0.0, 0.0], [0.0, 0.0, 10.0]),
    ] {
        let result = session.call_tool(
            "line_profile",
            json!({
                "directory": "line",
                "series_uid": uid,
                "start_mm": start,
                "end_mm": end
            }),
        );
        assert_tool_error(&result);
    }
    let result = session.call_tool(
        "line_profile",
        json!({
            "directory": "line",
            "series_uid": uid,
            "start": {"x": 0, "y": 0, "z": -1},
            "end": {"x": 0, "y": 0, "z": 0}
        }),
    );
    assert_tool_error(&result);
    session.finish();
}

#[test]
fn mcp_doctor_checks_a_folder_and_says_why_a_zip_cannot_be_checked() {
    let root = TempDir::new("mcpdoctor");
    write_series(
        &root,
        "ct/i",
        "1.2.3.991.1",
        "CT",
        16,
        16,
        5,
        [1.0, 1.0],
        1.0,
        |x, y, k| (k * 100 + y * 10 + x) as i32,
    );
    root.write("SECRETNAME.zip", b"this is not an archive at all");
    let mut session = Session::start(root.path());
    session.initialize();

    let healthy = session.call_tool(
        "doctor",
        json!({ "directory": "ct", "lang": "en", "include_html": true }),
    );
    assert_ok(&healthy, "doctor");
    let report = content_json(&healthy);
    assert_eq!(report["schema_version"], 2);
    assert_eq!(report["request_text"], "");
    let html = report["html_report"].as_str().unwrap();
    assert!(html.contains("<html lang=\"en\""), "{html}");

    let broken = session.call_tool("doctor", json!({ "directory": "SECRETNAME.zip" }));
    assert_eq!(broken["isError"], true);
    let said = content_text(&broken);
    assert!(said.contains("Download it again"), "{said}");
    assert!(!said.contains("SECRETNAME"), "{said}");
}
