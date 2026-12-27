use super::*;

#[test]
fn mcp_protocol_initialize_ping_errors_and_tools_list() {
    let root = TempDir::new("mcp_protocol");
    let mut session = Session::start(root.path());
    let initialized = session.initialize();
    assert_eq!(initialized["protocolVersion"], json!("2025-06-18"));
    assert!(initialized["capabilities"]["tools"].is_object());
    assert_eq!(initialized["serverInfo"]["name"], json!("trasluz"));
    assert_eq!(initialized["serverInfo"]["title"], json!("Trasluz"));
    assert!(initialized["serverInfo"]["version"].as_str().is_some());

    // Unsupported requested version negotiates down to a supported version.
    let response = session.request(
        "initialize",
        json!({
            "protocolVersion": "2099-01-01",
            "capabilities": {},
            "clientInfo": {"name": "future", "version": "1"}
        }),
    );
    assert!(response.get("error").is_none());
    let negotiated = response["result"]["protocolVersion"]
        .as_str()
        .expect("protocol version");
    assert_ne!(negotiated, "2099-01-01");

    // Notifications must never produce output; ping answers directly.
    session.send_value(&json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    }));
    session.send_value(&json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": {"requestId": 123}
    }));
    let ping_id = session.next_id;
    session.next_id += 1;
    session.send_value(&json!({"jsonrpc": "2.0", "id": ping_id, "method": "ping"}));
    let ping = session.read_response();
    assert_eq!(ping["id"], json!(ping_id));
    assert_eq!(ping["result"], json!({}));

    // Unknown method.
    let unknown = session.request("no/such/method", json!({}));
    assert_rpc_error(&unknown, -32601);

    // Parse error followed by a working ping proves the server survives.
    session.send_raw("{not valid json");
    let parse_error = session.read_response();
    assert_eq!(parse_error["id"], Value::Null);
    assert_rpc_error(&parse_error, -32700);
    let ping = session.request("ping", json!({}));
    assert_eq!(ping["result"], json!({}));

    // Invalid request shape.
    session.send_raw("[1,2,3]");
    let invalid = session.read_response();
    assert_rpc_error(&invalid, -32600);
    let ping = session.request("ping", json!({}));
    assert_eq!(ping["result"], json!({}));

    // tools/list exposes all required tools with object input schemas.
    let list = session.request("tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().expect("tools array");
    for required in [
        "list_series",
        "render_slice",
        "render_mip",
        "probe_voxel",
        "region_statistics",
        "pet_volume",
    ] {
        let tool = tools
            .iter()
            .find(|tool| tool["name"] == json!(required))
            .unwrap_or_else(|| panic!("missing tool {required}: {tools:?}"));
        assert_eq!(tool["inputSchema"]["type"], json!("object"));
        assert!(
            tool["description"]
                .as_str()
                .is_some_and(|text| !text.is_empty()),
            "tool {required} needs a description"
        );
        assert_eq!(tool["annotations"]["readOnlyHint"], json!(true));
    }

    // Unknown tool and malformed tool arguments are JSON-RPC protocol errors.
    let unknown_tool = session.request(
        "tools/call",
        json!({"name": "does_not_exist", "arguments": {}}),
    );
    assert_rpc_error(&unknown_tool, -32602);
    let missing_args = session.request(
        "tools/call",
        json!({"name": "render_slice", "arguments": {"series_uid": "1.2.3"}}),
    );
    assert_rpc_error(&missing_args, -32602);

    // Invalid JSON-RPC envelope.
    session.send_value(&json!({"id": 77, "method": "ping"}));
    let invalid_envelope = session.read_response();
    assert_rpc_error(&invalid_envelope, -32600);

    let status = session.finish();
    assert!(status.success(), "server exit status: {status}");
}

#[test]
fn mcp_list_series_reports_skipped_and_omits_patient_identity() {
    let root = TempDir::new("mcp_list");
    let uid = "1.2.3.930.1";
    for k in 0..2 {
        let mut spec = explicit_spec(
            uid,
            2,
            2,
            vec![10 + k * 20, 11 + k * 20, 20 + k * 20, 21 + k * 20],
            [1.0, 1.0],
            [0.0, 0.0, k as f64],
        );
        spec.extra_elements = vec![
            explicit_elem((0x0010, 0x0010), "PN", b"DOE^JOHN"),
            explicit_elem((0x0010, 0x0020), "LO", b"PATIENT-SECRET-123"),
            explicit_elem((0x0010, 0x0030), "DA", b"19700101"),
        ];
        root.write(&format!("study/good_{k}.dcm"), &image_bytes(&spec));
    }
    let mut color = explicit_spec("1.2.3.930.2", 1, 1, vec![7], [1.0, 1.0], [0.0, 0.0, 0.0]);
    color.samples_per_pixel = 3;
    color.modality = "OT".to_string();
    root.write("study/color.dcm", &image_bytes(&color));
    root.write("study/notes.txt", b"not a DICOM file\n");

    let mut session = Session::start(root.path());
    session.initialize();
    let result = session.call_tool("list_series", json!({"directory": "study", "detail": true}));
    assert!(
        result.get("isError").is_none(),
        "list_series error: {result:?}"
    );
    let raw = session.last_raw.clone();
    let payload = content_json(&result);
    assert_eq!(payload["series"].as_array().unwrap().len(), 1);
    let series = &payload["series"][0];
    assert_eq!(series["uid"], json!(uid));
    assert_eq!(series["rows"], json!(2));
    assert_eq!(series["cols"], json!(2));
    assert_eq!(series["slices"], json!(2));
    assert_eq!(series["modality"], json!("CT"));
    let skipped = payload["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 2, "skipped: {skipped:?}");
    let color_entry = skipped
        .iter()
        .find(|entry| {
            entry["reason"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("color")
        })
        .expect("color skipped entry");
    let color_reason = color_entry["reason"].as_str().unwrap().to_lowercase();
    assert!(
        color_reason.contains("samplesperpixel")
            || color_reason.contains("color")
            || color_reason.contains("multi-sample"),
        "color reason: {color_reason}"
    );
    let notes_entry = skipped
        .iter()
        .find(|entry| {
            entry["reason"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("dicom")
        })
        .expect("notes skipped entry");
    assert!(
        notes_entry["reason"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("dicom")
    );
    assert!(
        skipped.iter().all(|entry| entry.get("file").is_none()),
        "default responses must not expose file names: {skipped:?}"
    );
    assert!(
        !raw.contains("color.dcm") && !raw.contains("notes.txt"),
        "file names leaked: {raw}"
    );
    for secret in ["DOE^JOHN", "PATIENT-SECRET-123", "19700101"] {
        assert!(
            !raw.contains(secret),
            "patient field leaked in response: {raw}"
        );
    }
    session.finish();
}

#[test]
fn mcp_errors_and_results_never_leak_paths_above_root() {
    let root = TempDir::new("mcp_no_path_leak");
    let uid = "1.2.3.936.1";
    write_series(
        &root,
        "study/ct/a",
        uid,
        "CT",
        2,
        2,
        2,
        [1.0, 1.0],
        1.0,
        |x, y, k| (k * 10 + y * 2 + x) as i32,
    );
    let root_raw = root.path().to_string_lossy().into_owned();
    let root_canonical = std::fs::canonicalize(root.path())
        .expect("canonical root")
        .to_string_lossy()
        .into_owned();
    let parent = root
        .path()
        .parent()
        .expect("temp parent")
        .to_string_lossy()
        .into_owned();
    let needles = [root_raw, root_canonical, parent];
    let missing_uid = "1.2.3.936.999";

    let mut session = Session::start(root.path());
    session.initialize();

    let calls = [
        (
            "render_slice",
            json!({
                "directory": "study/ct",
                "series_uid": missing_uid,
                "plane": "axial",
                "index": 0
            }),
        ),
        (
            "render_mip",
            json!({
                "directory": "study/ct",
                "series_uid": missing_uid,
                "plane": "coronal"
            }),
        ),
        (
            "probe_voxel",
            json!({
                "directory": "study/ct",
                "series_uid": missing_uid,
                "x": 0, "y": 0, "z": 0
            }),
        ),
        (
            "region_statistics",
            json!({
                "directory": "study/ct",
                "series_uid": missing_uid,
                "slice": 0,
                "shape": "rectangle",
                "x": 0, "y": 0, "width": 1, "height": 1
            }),
        ),
        ("list_series", json!({"directory": "does-not-exist"})),
        (
            "render_slice",
            json!({
                "directory": "study/ct",
                "series_uid": uid,
                "plane": "axial",
                "index": 99
            }),
        ),
        (
            "render_slice",
            json!({
                "directory": "study/ct",
                "series_uid": uid,
                "plane": "axial",
                "index": 0,
                "window": "127.5,255"
            }),
        ),
        (
            "probe_voxel",
            json!({
                "directory": "study/ct",
                "series_uid": uid,
                "x": 1, "y": 1, "z": 1
            }),
        ),
        ("list_series", json!({"directory": "study/ct"})),
    ];
    for (index, (tool, arguments)) in calls.into_iter().enumerate() {
        let response = session.request("tools/call", json!({"name": tool, "arguments": arguments}));
        let mut strings = Vec::new();
        collect_json_strings(&response, &mut strings);
        if let Some(message) = response.pointer("/result/content") {
            for item in message.as_array().into_iter().flatten() {
                if let Some(text) = item["text"].as_str() {
                    strings.push(text);
                }
            }
        }
        assert!(!strings.is_empty(), "case {index} had no response strings");
        for text in strings {
            for needle in &needles {
                assert!(
                    !text.contains(needle),
                    "case {index} ({tool}) leaked host path {needle:?}: {text}"
                );
            }
            assert!(
                !text.contains(r"\\?\"),
                "case {index} ({tool}) leaked a verbatim path: {text}"
            );
        }
        if index == 0 {
            let result = &response["result"];
            assert_eq!(result["isError"], json!(true));
            let text = content_text(result);
            assert!(text.contains("not found") || text.contains("skipped"));
            assert!(text.contains(missing_uid));
        }
    }
    session.finish();
}
