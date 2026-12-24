mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};

use common::*;
use serde_json::{Value, json};
use voxel::dicom::parse_dicom;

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

    fn send_value(&mut self, value: &Value) {
        let stdin = self.stdin.as_mut().expect("session stdin open");
        stdin
            .write_all(serde_json::to_string(value).expect("serialize").as_bytes())
            .expect("write request");
        stdin.write_all(b"\n").expect("write newline");
        stdin.flush().expect("flush request");
    }

    fn read_response(&mut self) -> Value {
        let mut line = String::new();
        let read = self
            .reader
            .read_line(&mut line)
            .expect("read response line");
        assert!(read > 0, "server closed stdout before a response");
        self.last_raw = line.clone();
        serde_json::from_str(line.trim_end()).expect("valid response JSON")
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
        assert_eq!(response["id"], json!(id));
        response
    }

    fn initialize(&mut self) {
        let response = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "voxel-mcp-fixes", "version": "1.0.0"}
            }),
        );
        assert!(response.get("error").is_none(), "{response:?}");
        self.send_value(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }));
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
    result["content"]
        .as_array()
        .expect("content array")
        .iter()
        .find(|item| item["type"] == json!("text"))
        .and_then(|item| item["text"].as_str())
        .expect("text content")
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
    assert!(!content_text(result).is_empty());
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
) {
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
        dir.write(&format!("{prefix}_{k}.dcm"), &image_bytes(&spec));
    }
}

#[allow(clippy::too_many_arguments)]
fn write_tagged_series(
    dir: &TempDir,
    path: &str,
    uid: &str,
    modality: &str,
    study_uid: &str,
    study_description: &str,
    series_description: &str,
    body_part: &str,
    slices: usize,
) {
    for k in 0..slices {
        let samples: Vec<i32> = (0..16).map(|i| (i + k * 100) as i32).collect();
        let mut spec = explicit_spec(uid, 4, 4, samples, [1.0, 1.0], [0.0, 0.0, k as f64]);
        spec.modality = modality.to_string();
        spec.slice_spacing_hint = Some(1.0);
        spec.extra_elements = vec![
            explicit_elem((0x0020, 0x000D), "UI", study_uid.as_bytes()),
            explicit_elem((0x0008, 0x1030), "LO", study_description.as_bytes()),
            explicit_elem((0x0008, 0x103E), "LO", series_description.as_bytes()),
            explicit_elem((0x0018, 0x0015), "CS", body_part.as_bytes()),
            explicit_elem((0x0008, 0x0020), "DA", b"20240101"),
            explicit_elem((0x0008, 0x0021), "DA", b"20240102"),
            explicit_elem((0x0010, 0x0010), "PN", b"DOE^JOHN"),
            explicit_elem((0x0010, 0x0020), "LO", b"PATIENT-SECRET-123"),
            explicit_elem((0x0010, 0x0030), "DA", b"19700101"),
        ];
        dir.write(&format!("{path}_{k}.dcm"), &image_bytes(&spec));
    }
}

#[test]
fn mcp_image_coordinates_probe_and_region_return_native_voxel() {
    let root = TempDir::new("fix_imgcoords");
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
    let root = TempDir::new("fix_auto");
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
    let root = TempDir::new("fix_extrema");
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
    let root = TempDir::new("fix_discovery");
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

    let root = TempDir::new("fix_dti");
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

#[test]
fn mcp_compact_by_default_and_detail_on_request() {
    let root = TempDir::new("fix_compact");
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
    let root = TempDir::new("fix_crop");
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
