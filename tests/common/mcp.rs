use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};

use serde_json::{Value, json};

use super::{ImageSpec, Tag, TempDir, explicit_elem, image_bytes};

const TAG_PATIENT_NAME: Tag = (0x0010, 0x0010);
const TAG_PATIENT_ID: Tag = (0x0010, 0x0020);
const TAG_PATIENT_BIRTH_DATE: Tag = (0x0010, 0x0030);
const TAG_ACCESSION_NUMBER: Tag = (0x0008, 0x0050);
const TAG_STUDY_UID: Tag = (0x0020, 0x000D);
const TAG_STUDY_DESCRIPTION: Tag = (0x0008, 0x1030);
const TAG_SERIES_DESCRIPTION: Tag = (0x0008, 0x103E);
const TAG_BODY_PART: Tag = (0x0018, 0x0015);
const TAG_DIFFUSION_B_VALUE: Tag = (0x0018, 0x9087);
const TAG_WINDOW_CENTER: Tag = (0x0028, 0x1050);
const TAG_WINDOW_WIDTH: Tag = (0x0028, 0x1051);

pub struct Session {
    child: Child,
    stdin: Option<ChildStdin>,
    reader: BufReader<ChildStdout>,
    pub next_id: u64,
    pub last_raw: String,
}

impl Session {
    pub fn start(root: &Path) -> Self {
        Self::start_with_args(root, &[])
    }

    pub fn start_with_args(root: &Path, extra_args: &[&str]) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_trasluz"));
        command
            .arg("mcp")
            .arg(root)
            .args(extra_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().expect("spawn trasluz mcp");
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

    pub fn send_raw(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().expect("session stdin open");
        stdin
            .write_all(line.as_bytes())
            .expect("write request line");
        stdin.write_all(b"\n").expect("write newline");
        stdin.flush().expect("flush request");
    }

    pub fn send_value(&mut self, value: &Value) {
        self.send_raw(&serde_json::to_string(value).expect("serialize request"));
    }

    pub fn read_response(&mut self) -> Value {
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

    pub fn request(&mut self, method: &str, params: Value) -> Value {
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

    pub fn initialize(&mut self) -> Value {
        let response = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "trasluz-mcp-tests", "version": "1.0.0"}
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

    pub fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let response = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        assert!(
            response.get("error").is_none(),
            "tools/call {name} protocol error: {response:?}"
        );
        response["result"].clone()
    }

    pub fn finish(mut self) -> ExitStatus {
        drop(self.stdin.take());
        self.child.wait().expect("wait for trasluz mcp")
    }
}

pub fn content_text(result: &Value) -> String {
    let content = result["content"].as_array().expect("content array");
    content
        .iter()
        .find(|item| item["type"] == json!("text"))
        .and_then(|item| item["text"].as_str())
        .unwrap_or_else(|| panic!("missing text content: {result:?}"))
        .to_string()
}

pub fn content_json(result: &Value) -> Value {
    serde_json::from_str(&content_text(result)).expect("text content is JSON")
}

pub fn decode_base64(text: &str) -> Vec<u8> {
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

pub fn content_png(result: &Value) -> (Value, Vec<u8>) {
    let content = result["content"].as_array().expect("content array");
    let image = content
        .iter()
        .find(|item| item["type"] == json!("image"))
        .unwrap_or_else(|| panic!("missing image content: {result:?}"));
    assert_eq!(image["mimeType"], json!("image/png"));
    let data = image["data"].as_str().expect("image data string");
    (content_json(result), decode_base64(data))
}

pub fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    decode_png_as(bytes, png::ColorType::Grayscale)
}

pub fn decode_png_rgb(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    decode_png_as(bytes, png::ColorType::Rgb)
}

fn decode_png_as(bytes: &[u8], color: png::ColorType) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("PNG header");
    let size = reader.output_buffer_size().expect("PNG buffer");
    let mut buffer = vec![0u8; size];
    let info = reader.next_frame(&mut buffer).expect("PNG frame");
    assert_eq!(info.color_type, color);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

pub fn assert_tool_error(result: &Value) {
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

pub fn assert_tool_error_with(result: &Value, what: &str) {
    assert_eq!(
        result["isError"],
        json!(true),
        "{what} should fail: {result:?}"
    );
    assert!(
        !content_text(result).is_empty(),
        "{what} tool error must carry text"
    );
    assert!(
        !result["content"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["type"] == json!("image")),
        "{what} tool error must not return an image"
    );
}

pub fn assert_ok(result: &Value, what: &str) {
    assert!(result.get("isError").is_none(), "{what} failed: {result:?}");
}

pub fn assert_rpc_error(response: &Value, expected_code: i64) {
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

pub fn explicit_spec(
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
pub fn write_series(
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

#[allow(clippy::too_many_arguments)]
pub fn write_tagged_series(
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

pub fn privacy_spec(uid: &str, z: f64, value: i32) -> ImageSpec {
    let mut spec = ImageSpec::new(uid, 2, 2, vec![value; 4]);
    spec.modality = "MR".to_string();
    spec.ipp = [0.0, 0.0, z];
    spec.slice_spacing_hint = Some(1.0);
    spec.extra_elements = vec![
        explicit_elem(TAG_PATIENT_NAME, "PN", b"DOE^JOHN"),
        explicit_elem(TAG_PATIENT_ID, "LO", b"PATID-98765"),
        explicit_elem(TAG_PATIENT_BIRTH_DATE, "DA", b"19881231"),
        explicit_elem(TAG_ACCESSION_NUMBER, "SH", b"ACC-554433"),
        explicit_elem(TAG_STUDY_UID, "UI", b"1.2.3.9902.100"),
        explicit_elem(
            TAG_STUDY_DESCRIPTION,
            "LO",
            b"Brain Study DOE^JOHN PATID-98765 ACC-554433 19881231",
        ),
        explicit_elem(
            TAG_SERIES_DESCRIPTION,
            "LO",
            b"T1 Sequence DOE JOHN PATID-98765 ACC-554433 19881231",
        ),
        explicit_elem(TAG_BODY_PART, "CS", b"BRAIN"),
        explicit_elem(TAG_DIFFUSION_B_VALUE, "FD", &1000.0_f64.to_le_bytes()),
    ];
    spec
}

pub fn privacy_spec_unicode(uid: &str, z: f64, value: i32) -> ImageSpec {
    let mut spec = ImageSpec::new(uid, 2, 2, vec![value; 4]);
    spec.modality = "MR".to_string();
    spec.ipp = [0.0, 0.0, z];
    spec.slice_spacing_hint = Some(1.0);
    spec.extra_elements = vec![
        explicit_elem(TAG_PATIENT_NAME, "PN", "MUÃ‘OZ^DOE JOHN".as_bytes()),
        explicit_elem(TAG_PATIENT_ID, "LO", b"826"),
        explicit_elem(TAG_PATIENT_BIRTH_DATE, "DA", b"19881231"),
        explicit_elem(TAG_ACCESSION_NUMBER, "SH", b"ACC-554433"),
        explicit_elem(TAG_STUDY_UID, "UI", b"1.2.3.9902.100"),
        explicit_elem(
            TAG_STUDY_DESCRIPTION,
            "LO",
            "SECRET_STUDY_DESC MUÃ‘OZ 826".as_bytes(),
        ),
        explicit_elem(
            TAG_SERIES_DESCRIPTION,
            "LO",
            "SECRET_SERIES_DESC MUÃ‘OZ 826".as_bytes(),
        ),
        explicit_elem(TAG_BODY_PART, "CS", b"BRAIN"),
        explicit_elem(TAG_WINDOW_CENTER, "DS", b"HIDDEN_WARN_VALUE"),
        explicit_elem(TAG_WINDOW_WIDTH, "DS", b"400"),
    ];
    spec
}

pub fn simple_series(root: &TempDir, folder: &str, uid: &str, z_start: f64, count: usize) {
    for slice in 0..count {
        let mut spec = ImageSpec::new(uid, 1, 1, vec![(slice + 1) as i32]);
        spec.modality = "MR".to_string();
        spec.ipp = [0.0, 0.0, z_start + slice as f64];
        spec.slice_spacing_hint = Some(1.0);
        root.write(&format!("{folder}/s{slice}.dcm"), &image_bytes(&spec));
    }
}

#[cfg(windows)]
pub fn replace_with_outside_link(folder: &Path, outside: &Path) -> bool {
    let _ = std::fs::remove_dir_all(folder);
    let status = Command::new("cmd")
        .args([
            "/C",
            "mklink",
            "/J",
            &folder.to_string_lossy(),
            &outside.to_string_lossy(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    status.is_ok_and(|status| status.success())
}

#[cfg(unix)]
pub fn replace_with_outside_link(folder: &Path, outside: &Path) -> bool {
    let _ = std::fs::remove_dir_all(folder);
    std::os::unix::fs::symlink(outside, folder).is_ok()
}
