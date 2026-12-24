mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};

use common::jpeg::jpeg_dicom_file;
use common::jpeg_dct::*;
use common::*;
use serde_json::{Value, json};

struct Session {
    child: Child,
    stdin: Option<ChildStdin>,
    reader: BufReader<ChildStdout>,
    next_id: u64,
    last_raw: String,
}

impl Session {
    fn start(root: &Path) -> Self {
        Self::start_with_args(root, &[])
    }

    fn start_with_args(root: &Path, extra_args: &[&str]) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_voxel"));
        command
            .arg("mcp")
            .arg(root)
            .args(extra_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().expect("spawn voxel mcp");
        let stdin = child.stdin.take().expect("child stdin");
        let stdout = child.stdout.take().expect("child stdout");
        Self {
            child,
            stdin: Some(stdin),
            reader: BufReader::new(stdout),
            next_id: 1,
            last_raw: String::new(),
        }
    }

    fn send_raw(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().expect("session stdin open");
        stdin
            .write_all(line.as_bytes())
            .expect("write request line");
        stdin.write_all(b"\n").expect("write newline");
        stdin.flush().expect("flush request");
    }

    fn send_value(&mut self, value: &Value) {
        self.send_raw(&serde_json::to_string(value).expect("serialize request"));
    }

    fn read_response(&mut self) -> Value {
        let mut line = String::new();
        let read = self
            .reader
            .read_line(&mut line)
            .expect("read response line");
        assert!(read > 0, "server closed stdout before a response");
        assert!(line.ends_with('\n'), "response must be newline-delimited");
        self.last_raw = line.clone();
        serde_json::from_str(line.trim_end()).unwrap_or_else(|err| {
            panic!("response is not valid JSON ({err}): {line:?}");
        })
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send_value(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }));
        let response = self.read_response();
        assert_eq!(response["jsonrpc"], json!("2.0"));
        assert_eq!(response["id"], json!(id));
        response
    }

    fn initialize(&mut self) -> Value {
        let response = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "voxel-mcp-tests", "version": "1.0.0"}
            }),
        );
        assert!(
            response.get("error").is_none(),
            "initialize error: {response:?}"
        );
        assert!(
            response.get("result").is_some(),
            "initialize result: {response:?}"
        );
        self.send_value(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }));
        response["result"].clone()
    }

    fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let response = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        assert!(
            response.get("error").is_none(),
            "tools/call {name} protocol error: {response:?}"
        );
        response["result"].clone()
    }

    fn finish(mut self) -> ExitStatus {
        drop(self.stdin.take());
        self.child.wait().expect("wait for voxel mcp")
    }
}

fn content_text(result: &Value) -> String {
    let content = result["content"].as_array().expect("content array");
    content
        .iter()
        .find(|item| item["type"] == json!("text"))
        .and_then(|item| item["text"].as_str())
        .unwrap_or_else(|| panic!("missing text content: {result:?}"))
        .to_string()
}

fn content_json(result: &Value) -> Value {
    serde_json::from_str(&content_text(result)).expect("text content is JSON")
}

fn decode_base64(text: &str) -> Vec<u8> {
    let mut output = Vec::new();
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => continue,
            other => panic!("invalid base64 byte {other}"),
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            output.push(((buffer >> bits) & 0xFF) as u8);
            buffer &= (1u32 << bits) - 1;
        }
    }
    output
}

fn content_png(result: &Value) -> (Value, Vec<u8>) {
    let content = result["content"].as_array().expect("content array");
    let image = content
        .iter()
        .find(|item| item["type"] == json!("image"))
        .unwrap_or_else(|| panic!("missing image content: {result:?}"));
    assert_eq!(image["mimeType"], json!("image/png"));
    let data = image["data"].as_str().expect("image data string");
    (content_json(result), decode_base64(data))
}

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("PNG header");
    let size = reader.output_buffer_size().expect("PNG buffer");
    let mut buffer = vec![0u8; size];
    let info = reader.next_frame(&mut buffer).expect("PNG frame");
    assert_eq!(info.color_type, png::ColorType::Grayscale);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

fn assert_tool_error(result: &Value) {
    assert_eq!(
        result["isError"],
        json!(true),
        "expected tool error: {result:?}"
    );
    assert!(
        !content_text(result).is_empty(),
        "tool error must carry text"
    );
    assert!(
        !result["content"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["type"] == json!("image")),
        "tool error must not return an image"
    );
}

fn assert_rpc_error(response: &Value, expected_code: i64) {
    let error = response
        .get("error")
        .unwrap_or_else(|| panic!("expected JSON-RPC error: {response:?}"));
    assert_eq!(error["code"], json!(expected_code), "error: {error:?}");
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|text| !text.is_empty()),
        "error message missing: {error:?}"
    );
}

fn explicit_spec(
    uid: &str,
    rows: u16,
    cols: u16,
    samples: Vec<i32>,
    spacing: [f64; 2],
    ipp: [f64; 3],
) -> ImageSpec {
    let mut spec = ImageSpec::new(uid, rows, cols, samples);
    spec.spacing = spacing;
    spec.ipp = ipp;
    spec
}

#[allow(clippy::too_many_arguments)]
fn write_series(
    dir: &TempDir,
    prefix: &str,
    uid: &str,
    modality: &str,
    rows: u16,
    cols: u16,
    slices: usize,
    spacing: [f64; 2],
    slice_step: f64,
    mut value: impl FnMut(usize, usize, usize) -> i32,
) -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    for k in 0..slices {
        let mut samples = Vec::with_capacity(usize::from(rows) * usize::from(cols));
        for y in 0..usize::from(rows) {
            for x in 0..usize::from(cols) {
                samples.push(value(x, y, k));
            }
        }
        let mut spec = explicit_spec(
            uid,
            rows,
            cols,
            samples,
            spacing,
            [0.0, 0.0, k as f64 * slice_step],
        );
        spec.modality = modality.to_string();
        spec.slice_spacing_hint = Some(slice_step);
        paths.push(dir.write(&format!("{prefix}_{k}.dcm"), &image_bytes(&spec)));
    }
    paths
}

#[test]
fn mcp_protocol_initialize_ping_errors_and_tools_list() {
    let root = TempDir::new("mcp_protocol");
    let mut session = Session::start(root.path());
    let initialized = session.initialize();
    assert_eq!(initialized["protocolVersion"], json!("2025-06-18"));
    assert!(initialized["capabilities"]["tools"].is_object());
    assert_eq!(initialized["serverInfo"]["name"], json!("voxel"));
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

#[test]
fn mcp_confines_paths_rejects_links_caches_volumes_and_writes_nothing() {
    let root = TempDir::new("mcp_root");
    let outside = TempDir::new("mcp_outside");
    let uid = "1.2.3.933.1";
    write_series(
        &root,
        "cache/a",
        uid,
        "CT",
        2,
        2,
        2,
        [1.0, 1.0],
        1.0,
        |x, y, k| (k * 10 + y * 2 + x) as i32,
    );
    let outside_uid = "1.2.3.933.2";
    write_series(
        &outside,
        "outside/a",
        outside_uid,
        "CT",
        1,
        1,
        1,
        [1.0, 1.0],
        1.0,
        |_, _, _| 7,
    );

    let mut session = Session::start(root.path());
    session.initialize();

    // Traversal and absolute paths are refused.
    let outside_name = outside
        .path()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let traversal_dir = format!("../{outside_name}");
    for directory in [
        traversal_dir.clone(),
        outside.path().to_string_lossy().into_owned(),
        "cache/../cache".to_string(),
        "C:\\Windows".to_string(),
        "/etc".to_string(),
    ] {
        let result = session.call_tool("list_series", json!({"directory": directory}));
        assert_tool_error(&result);
    }
    let traversal_render = session.call_tool(
        "render_slice",
        json!({
            "directory": traversal_dir,
            "series_uid": outside_uid,
            "plane": "axial",
            "index": 0
        }),
    );
    assert_tool_error(&traversal_render);

    // Symlink/junction traversal is refused when the OS lets the test make one.
    let link_path = root.path().join("link_outside");
    let link_made = {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.path(), &link_path).is_ok()
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_dir(outside.path(), &link_path).is_ok()
        }
    };
    if link_made {
        let result = session.call_tool("list_series", json!({"directory": "link_outside"}));
        assert_tool_error(&result);
        let result = session.call_tool(
            "render_slice",
            json!({
                "directory": "link_outside",
                "series_uid": outside_uid,
                "plane": "axial",
                "index": 0
            }),
        );
        assert_tool_error(&result);
    }
    let root_before: Vec<_> = std::fs::read_dir(root.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();

    // First call loads the whole volume into the cache.
    let first_probe = session.call_tool(
        "probe_voxel",
        json!({
            "directory": "cache",
            "series_uid": uid,
            "x": 1,
            "y": 0,
            "z": 1
        }),
    );
    assert!(
        first_probe.get("isError").is_none(),
        "probe error: {first_probe:?}"
    );
    let first_value = content_json(&first_probe)["value"].clone();
    assert_eq!(first_value, json!(11.0));
    let render_before = session.call_tool(
        "render_mip",
        json!({
            "directory": "cache",
            "series_uid": uid,
            "plane": "sagittal",
            "window": "127.5,255"
        }),
    );
    assert!(render_before.get("isError").is_none());

    // Removing a source slice must be noticed; cached results must not go stale.
    std::fs::remove_file(root.path().join("cache/a_1.dcm")).expect("remove cached source slice");
    let cached_probe = session.call_tool(
        "probe_voxel",
        json!({
            "directory": "cache",
            "series_uid": uid,
            "x": 1,
            "y": 0,
            "z": 1
        }),
    );
    assert_eq!(
        cached_probe.get("isError"),
        Some(&json!(true)),
        "stale cache served probe after slice removal: {cached_probe:?}"
    );
    let render_after = session.call_tool(
        "render_mip",
        json!({
            "directory": "cache",
            "series_uid": uid,
            "plane": "sagittal",
            "window": "127.5,255"
        }),
    );
    assert!(
        render_after.get("isError").is_none(),
        "cache render error: {render_after:?}"
    );
    assert_ne!(
        content_png(&render_after).1,
        content_png(&render_before).1,
        "stale cache served old MIP after slice removal"
    );

    // No files created beside the DICOM inputs.
    let root_after: Vec<_> = std::fs::read_dir(root.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(root_before, root_after);

    // Patient identity fields are absent from every result and error.
    let phi_root = TempDir::new("mcp_phi");
    let phi_uid = "1.2.3.934.1";
    for k in 0..2 {
        let mut spec = explicit_spec(
            phi_uid,
            2,
            2,
            vec![10 + k, 20 + k, 30 + k, 40 + k],
            [1.0, 1.0],
            [0.0, 0.0, k as f64],
        );
        spec.extra_elements = vec![
            explicit_elem((0x0010, 0x0010), "PN", b"DOE^JOHN"),
            explicit_elem((0x0010, 0x0020), "LO", b"PATIENT-SECRET-123"),
            explicit_elem((0x0010, 0x0030), "DA", b"19700101"),
        ];
        phi_root.write(&format!("phi/{k}.dcm"), &image_bytes(&spec));
    }
    session.finish();
    let mut phi_session = Session::start(phi_root.path());
    phi_session.initialize();
    let checks = [
        phi_session.call_tool("list_series", json!({"directory": "phi"})),
        phi_session.call_tool(
            "render_slice",
            json!({
                "directory": "phi", "series_uid": phi_uid,
                "plane": "axial", "index": 0, "window": "127.5,255"
            }),
        ),
        phi_session.call_tool(
            "render_mip",
            json!({
                "directory": "phi", "series_uid": phi_uid,
                "plane": "axial", "window": "127.5,255"
            }),
        ),
        phi_session.call_tool(
            "probe_voxel",
            json!({"directory": "phi", "series_uid": phi_uid, "x": 0, "y": 0, "z": 0}),
        ),
        phi_session.call_tool(
            "region_statistics",
            json!({
                "directory": "phi", "series_uid": phi_uid, "slice": 0,
                "shape": "rectangle", "x": 0, "y": 0, "width": 2, "height": 2
            }),
        ),
        phi_session.call_tool(
            "render_slice",
            json!({
                "directory": "phi", "series_uid": phi_uid,
                "plane": "axial", "index": 99
            }),
        ),
    ];
    for (index, result) in checks.iter().enumerate() {
        let serialized = serde_json::to_string(result).unwrap();
        for secret in ["DOE^JOHN", "PATIENT-SECRET-123", "19700101"] {
            assert!(
                !serialized.contains(secret),
                "check {index} leaked {secret}: {serialized}"
            );
        }
    }
    phi_session.finish();
}

fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    let position = fraction * (sorted.len() - 1) as f64;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    if lower == upper {
        sorted[lower]
    } else {
        sorted[lower] + (sorted[upper] - sorted[lower]) * (position - lower as f64)
    }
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

fn collect_json_strings<'a>(value: &'a Value, out: &mut Vec<&'a str>) {
    match value {
        Value::String(text) => out.push(text),
        Value::Array(items) => {
            for item in items {
                collect_json_strings(item, out);
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                collect_json_strings(item, out);
            }
        }
        _ => {}
    }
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
fn mcp_cache_revalidates_folder_changes_and_enforces_memory_budgets() {
    let root = TempDir::new("mcp_cache_budget");
    let reval_uid = "1.2.3.962.1";
    write_series(
        &root,
        "reval/a",
        reval_uid,
        "CT",
        2,
        2,
        2,
        [1.0, 1.0],
        1.0,
        |x, y, k| (k * 10 + y * 2 + x) as i32,
    );
    let v1_uid = "1.2.3.962.2";
    write_series(
        &root,
        "v1/a",
        v1_uid,
        "CT",
        384,
        384,
        1,
        [1.0, 1.0],
        1.0,
        |x, y, _| ((x + y) % 251) as i32,
    );
    let v2_uid = "1.2.3.962.3";
    write_series(
        &root,
        "v2/a",
        v2_uid,
        "CT",
        384,
        384,
        1,
        [1.0, 1.0],
        1.0,
        |x, y, _| ((x * 3 + y) % 251) as i32,
    );
    let vbig_uid = "1.2.3.962.4";
    write_series(
        &root,
        "vbig/a",
        vbig_uid,
        "CT",
        384,
        384,
        2,
        [1.0, 1.0],
        1.0,
        |x, y, k| ((x + y + k) % 251) as i32,
    );

    let mut session = Session::start(root.path());
    session.initialize();
    let first = session.call_tool(
        "probe_voxel",
        json!({
            "directory": "reval",
            "series_uid": reval_uid,
            "x": 1, "y": 0, "z": 1
        }),
    );
    assert_eq!(content_json(&first)["value"], json!(11.0));

    // Modify a source slice in place; cache must revalidate and see the new value.
    let mut changed = explicit_spec(
        reval_uid,
        2,
        2,
        vec![100, 101, 102, 111],
        [1.0, 1.0],
        [0.0, 0.0, 1.0],
    );
    changed.slice_spacing_hint = Some(1.0);
    changed.extra_elements = vec![explicit_elem((0x0008, 0x1030), "LO", b"changed")];
    std::fs::write(root.path().join("reval/a_1.dcm"), image_bytes(&changed))
        .expect("overwrite source slice");
    let updated = session.call_tool(
        "probe_voxel",
        json!({
            "directory": "reval",
            "series_uid": reval_uid,
            "x": 1, "y": 0, "z": 1
        }),
    );
    assert!(
        updated.get("isError").is_none(),
        "updated probe error: {updated:?}"
    );
    assert_eq!(content_json(&updated)["value"], json!(101.0));

    // Remove the slice; stale cache must not continue answering.
    std::fs::remove_file(root.path().join("reval/a_1.dcm")).expect("remove slice");
    let after_remove = session.call_tool(
        "probe_voxel",
        json!({
            "directory": "reval",
            "series_uid": reval_uid,
            "x": 1, "y": 0, "z": 1
        }),
    );
    assert_tool_error(&after_remove);
    session.finish();

    // Per-volume budget: 384x384x2 raw samples = 1.125 MiB > 1 MiB.
    let mut volume_limited = Session::start_with_args(
        root.path(),
        &["--max-volume-mb", "1", "--max-cache-mb", "8"],
    );
    volume_limited.initialize();
    let too_big = volume_limited.call_tool(
        "probe_voxel",
        json!({
            "directory": "vbig",
            "series_uid": vbig_uid,
            "x": 0, "y": 0, "z": 0
        }),
    );
    assert_tool_error(&too_big);
    let message = content_text(&too_big).to_lowercase();
    assert!(
        message.contains("volume")
            && (message.contains("budget") || message.contains("limit"))
            && message.contains("memory"),
        "per-volume budget message: {message}"
    );
    volume_limited.finish();

    // Cache budget: each 384x384x1 volume is 0.5625 MiB; a new volume must
    // evict the least recently used cached volume instead of failing.
    let mut cache_limited = Session::start_with_args(
        root.path(),
        &["--max-volume-mb", "2", "--max-cache-mb", "1"],
    );
    cache_limited.initialize();
    let one = cache_limited.call_tool(
        "probe_voxel",
        json!({
            "directory": "v1",
            "series_uid": v1_uid,
            "x": 0, "y": 0, "z": 0
        }),
    );
    assert!(one.get("isError").is_none(), "first volume failed: {one:?}");
    let two = cache_limited.call_tool(
        "probe_voxel",
        json!({
            "directory": "v2",
            "series_uid": v2_uid,
            "x": 0, "y": 0, "z": 0
        }),
    );
    assert!(
        two.get("isError").is_none(),
        "second volume should evict first instead of failing: {two:?}"
    );
    let still_one = cache_limited.call_tool(
        "probe_voxel",
        json!({
            "directory": "v1",
            "series_uid": v1_uid,
            "x": 0, "y": 0, "z": 0
        }),
    );
    assert!(still_one.get("isError").is_none());
    cache_limited.finish();
}

#[test]
fn review2_mcp_cache_evicts_least_recently_used_volume() {
    let root = TempDir::new("review2_mcp_lru");
    let mut uids = Vec::new();
    for (name, dir_name) in [("A", "a"), ("B", "b"), ("C", "c")] {
        let uid = format!("1.2.3.7001.lru.{name}");
        write_series(
            &root,
            &format!("{dir_name}/volume"),
            &uid,
            "CT",
            320,
            320,
            1,
            [1.0, 1.0],
            1.0,
            |x, y, _| ((x + y) % 101) as i32,
        );
        uids.push(uid);
    }
    let mut session = Session::start_with_args(
        root.path(),
        &["--max-volume-mb", "1", "--max-cache-mb", "1"],
    );
    session.initialize();
    let probe = |session: &mut Session, dir_name: &str, uid: &str| {
        session.call_tool(
            "probe_voxel",
            json!({
                "directory": dir_name,
                "series_uid": uid,
                "x": 0, "y": 0, "z": 0
            }),
        )
    };
    // A and B both fit (2 * 0.39 MiB < 1 MiB).
    for (dir_name, uid) in [("a", &uids[0]), ("b", &uids[1])] {
        let response = probe(&mut session, dir_name, uid);
        assert!(
            response.get("isError").is_none(),
            "{dir_name}: {response:?}"
        );
    }
    // Touch A so B is least recently used.
    let response = probe(&mut session, "a", &uids[0]);
    assert!(response.get("isError").is_none(), "touch A: {response:?}");
    // Loading C must evict B, not fail.
    let response = probe(&mut session, "c", &uids[2]);
    assert!(response.get("isError").is_none(), "load C: {response:?}");
    // A was the most recently used and must still load cleanly too.
    let response = probe(&mut session, "a", &uids[0]);
    assert!(
        response.get("isError").is_none(),
        "A after LRU: {response:?}"
    );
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

#[test]
fn review2_shear_corrected_mapping_documents_per_slice_drift_fallback() {
    let root = TempDir::new("review2_shear_mapping");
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
