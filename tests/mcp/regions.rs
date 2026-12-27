use super::*;

#[test]
fn mcp_region_statistics_rectangle_and_circle_rescaled() {
    let root = TempDir::new("mcp_region");
    let uid = "1.2.3.932.1";
    for k in 0..2 {
        let mut samples = Vec::new();
        for y in 0..4usize {
            for x in 0..5usize {
                samples.push((1 + y * 5 + x + k * 100) as i32);
            }
        }
        let mut spec = explicit_spec(uid, 4, 5, samples, [2.0, 3.0], [0.0, 0.0, k as f64 * 2.0]);
        spec.slice_spacing_hint = Some(2.0);
        spec.slope = 2.0;
        spec.intercept = -10.0;
        root.write(&format!("region/slice_{k}.dcm"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path());
    session.initialize();

    let rect = session.call_tool(
        "region_statistics",
        json!({
            "directory": "region",
            "series_uid": uid,
            "slice": 0,
            "shape": "rectangle",
            "x": 1,
            "y": 1,
            "width": 2,
            "height": 2
        }),
    );
    assert!(rect.get("isError").is_none(), "rect error: {rect:?}");
    let rect_json = content_json(&rect);
    assert_eq!(rect_json["slice"], json!(0));
    assert_eq!(rect_json["shape"], json!("rectangle"));
    assert_eq!(rect_json["count"], json!(4));
    assert_eq!(rect_json["min"], json!(4.0));
    assert_eq!(rect_json["max"], json!(16.0));
    assert_eq!(rect_json["mean"], json!(10.0));
    assert!((rect_json["standard_deviation"].as_f64().unwrap() - 26.0f64.sqrt()).abs() < 1e-9);
    assert!((rect_json["area_mm2"].as_f64().unwrap() - 24.0).abs() < 1e-9);

    let circle = session.call_tool(
        "region_statistics",
        json!({
            "directory": "region",
            "series_uid": uid,
            "slice": 0,
            "shape": "circle",
            "center_x": 2,
            "center_y": 2,
            "radius": 1
        }),
    );
    assert!(circle.get("isError").is_none(), "circle error: {circle:?}");
    let circle_json = content_json(&circle);
    assert_eq!(circle_json["shape"], json!("circle"));
    assert_eq!(circle_json["count"], json!(5));
    assert_eq!(circle_json["min"], json!(6.0));
    assert_eq!(circle_json["max"], json!(26.0));
    assert_eq!(circle_json["mean"], json!(16.0));
    assert!((circle_json["standard_deviation"].as_f64().unwrap() - 41.6f64.sqrt()).abs() < 1e-9);
    assert!((circle_json["area_mm2"].as_f64().unwrap() - 30.0).abs() < 1e-9);

    let mm_circle = session.call_tool(
        "region_statistics",
        json!({
            "directory": "region",
            "series_uid": uid,
            "slice": 0,
            "shape": "circle",
            "center_x": 2,
            "center_y": 2,
            "radius_mm": 2
        }),
    );
    assert!(
        mm_circle.get("isError").is_none(),
        "mm circle error: {mm_circle:?}"
    );
    let mm_circle_json = content_json(&mm_circle);
    assert_eq!(mm_circle_json["count"], json!(3));
    assert_eq!(mm_circle_json["min"], json!(6.0));
    assert_eq!(mm_circle_json["max"], json!(26.0));
    assert_eq!(mm_circle_json["mean"], json!(16.0));
    assert!(
        (mm_circle_json["standard_deviation"].as_f64().unwrap() - (200.0f64 / 3.0).sqrt()).abs()
            < 1e-9
    );
    assert!((mm_circle_json["area_mm2"].as_f64().unwrap() - 18.0).abs() < 1e-9);
    let clipped_circle = session.call_tool(
        "region_statistics",
        json!({
            "directory": "region",
            "series_uid": uid,
            "slice": 0,
            "shape": "circle",
            "center_x": 0,
            "center_y": 0,
            "radius": 2
        }),
    );
    assert_tool_error(&clipped_circle);

    let out_of_bounds = session.call_tool(
        "region_statistics",
        json!({
            "directory": "region",
            "series_uid": uid,
            "slice": 0,
            "shape": "rectangle",
            "x": 4,
            "y": 0,
            "width": 2,
            "height": 1
        }),
    );
    assert_tool_error(&out_of_bounds);
    let bad_shape = session.request(
        "tools/call",
        json!({
            "name": "region_statistics",
            "arguments": {
                "directory": "region",
                "series_uid": uid,
                "slice": 0,
                "shape": "triangle",
                "x": 0, "y": 0, "width": 1, "height": 1
            }
        }),
    );
    assert_rpc_error(&bad_shape, -32602);
    let bad_slice = session.call_tool(
        "region_statistics",
        json!({
            "directory": "region",
            "series_uid": uid,
            "slice": 9,
            "shape": "rectangle",
            "x": 0, "y": 0, "width": 1, "height": 1
        }),
    );
    assert_tool_error(&bad_slice);
    let ping = session.request("ping", json!({}));
    assert_eq!(ping["result"], json!({}));
    session.finish();
}
