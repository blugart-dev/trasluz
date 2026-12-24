mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};

use common::*;
use serde_json::{Value, json};
use voxel::volume::scan_directory;

const TAG_PATIENT_NAME: Tag = (0x0010, 0x0010);
const TAG_PATIENT_ID: Tag = (0x0010, 0x0020);
const TAG_PATIENT_BIRTH_DATE: Tag = (0x0010, 0x0030);
const TAG_ACCESSION_NUMBER: Tag = (0x0008, 0x0050);
const TAG_STUDY_UID: Tag = (0x0020, 0x000D);
const TAG_STUDY_DESCRIPTION: Tag = (0x0008, 0x1030);
const TAG_SERIES_DESCRIPTION: Tag = (0x0008, 0x103E);
const TAG_BODY_PART: Tag = (0x0018, 0x0015);
const TAG_DIFFUSION_B_VALUE: Tag = (0x0018, 0x9087);
const TAG_CSA_IMAGE_HEADER: Tag = (0x0029, 0x1010);

struct Session {
    child: Child,
    stdin: Option<ChildStdin>,
    reader: BufReader<ChildStdout>,
    next_id: u64,
    last_raw: String,
}

impl Session {
    fn start(root: &Path, extra_args: &[&str]) -> Self {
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
                "clientInfo": {"name": "voxel-review3", "version": "1.0.0"}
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

fn assert_tool_error(result: &Value) {
    assert_eq!(
        result["isError"],
        json!(true),
        "expected tool error: {result:?}"
    );
}

#[test]
fn line_profile_rejects_points_outside_volume_along_slice_axis() {
    let root = TempDir::new("review3_line_z");
    let uid = "1.2.3.9901.1";
    for k in 0..2usize {
        let mut spec = ImageSpec::new(uid, 2, 2, vec![k as i32 * 10 + 1; 4]);
        spec.ipp = [0.0, 0.0, k as f64 * 2.0];
        spec.slice_spacing_hint = Some(2.0);
        root.write(&format!("line/l_{k}.dcm"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path(), &[]);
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

fn privacy_spec(uid: &str, z: f64, value: i32) -> ImageSpec {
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

#[test]
fn listings_hide_free_text_by_default_and_redact_identifiers_when_enabled() {
    let root = TempDir::new("review3_privacy");
    let uid = "1.2.3.9902.1";
    for k in 0..2usize {
        root.write(
            &format!("privacy/cases/DOE_JOHN_case_{k}.dcm"),
            &image_bytes(&privacy_spec(uid, k as f64, k as i32 + 1)),
        );
    }
    root.write("privacy/cases/DOE_JOHN_bad.txt", b"not a dicom file\n");
    let secrets = [
        "DOE",
        "JOHN",
        "PATID-98765",
        "ACC-554433",
        "19881231",
        "Brain Study",
        "T1 Sequence",
    ];

    let mut off = Session::start(root.path(), &[]);
    off.initialize();
    let listed = off.call_tool(
        "list_series",
        json!({"directory": "privacy", "recursive": true, "detail": true}),
    );
    assert!(listed.get("isError").is_none(), "{listed:?}");
    let raw_off = listed.to_string() + &off.last_raw;
    for secret in secrets {
        assert!(
            !raw_off.contains(secret),
            "default server leaked {secret:?}: {raw_off}"
        );
    }
    let list_json = content_json(&listed);
    assert_eq!(list_json["series"][0]["modality"], json!("MR"));
    assert_eq!(list_json["series"][0]["b_value"], json!(1000.0));
    let studies_off = off.call_tool(
        "list_studies",
        json!({"directory": "privacy", "detail": true}),
    );
    let raw_studies_off = studies_off.to_string() + &off.last_raw;
    for secret in secrets {
        assert!(
            !raw_studies_off.contains(secret),
            "default studies leaked {secret:?}: {raw_studies_off}"
        );
    }
    off.finish();

    let mut on = Session::start(root.path(), &["--show-free-text"]);
    on.initialize();
    let listed_on = on.call_tool(
        "list_series",
        json!({"directory": "privacy", "recursive": true, "detail": true}),
    );
    let raw_on = listed_on.to_string() + &on.last_raw;
    for secret in ["DOE", "JOHN", "PATID-98765", "ACC-554433", "19881231"] {
        assert!(
            !raw_on.contains(secret),
            "show-free-text leaked identifier {secret:?}: {raw_on}"
        );
    }
    assert!(
        raw_on.contains("Brain Study") && raw_on.contains("T1 Sequence"),
        "show-free-text should expose sanitized descriptions: {raw_on}"
    );
    let studies_on = on.call_tool(
        "list_studies",
        json!({"directory": "privacy", "detail": true}),
    );
    let raw_studies_on = studies_on.to_string() + &on.last_raw;
    for secret in ["DOE", "JOHN", "PATID-98765", "ACC-554433", "19881231"] {
        assert!(
            !raw_studies_on.contains(secret),
            "studies show-free-text leaked identifier {secret:?}: {raw_studies_on}"
        );
    }
    let studies_json = content_json(&studies_on);
    let study_description = studies_json["studies"][0]["description"]
        .as_str()
        .expect("study description with show-free-text");
    assert!(
        study_description.contains("Brain Study")
            && !study_description.contains("19881231")
            && !study_description.contains("DOE")
            && !study_description.contains("JOHN"),
        "unexpected sanitized description: {study_description}"
    );
    on.finish();
}

#[test]
fn recursive_listings_report_usable_series_directories() {
    let root = TempDir::new("review3_recursive_dir");
    let uid = "1.2.3.9903.1";
    for k in 0..2usize {
        let mut spec = ImageSpec::new(uid, 2, 2, vec![10 + k as i32; 4]);
        spec.ipp = [0.0, 0.0, k as f64];
        spec.slice_spacing_hint = Some(1.0);
        root.write(&format!("cases/nested/scan_{k}.dcm"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path(), &[]);
    session.initialize();
    let listed = session.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert!(listed.get("isError").is_none(), "{listed:?}");
    let payload = content_json(&listed);
    let directory = payload["series"][0]["directory"]
        .as_str()
        .expect("recursive list_series must report the series directory")
        .to_string();
    let probe = session.call_tool(
        "probe_voxel",
        json!({
            "directory": directory,
            "series_uid": uid,
            "x": 0,
            "y": 0,
            "z": 1
        }),
    );
    assert!(
        probe.get("isError").is_none(),
        "probe using listed directory failed: {probe:?}"
    );
    assert_eq!(content_json(&probe)["value"], json!(11.0));

    let studies = session.call_tool("list_studies", json!({"directory": "."}));
    let studies_json = content_json(&studies);
    let directory = studies_json["studies"][0]["series"][0]["directory"]
        .as_str()
        .expect("list_studies must report the series directory")
        .to_string();
    let probe = session.call_tool(
        "probe_voxel",
        json!({
            "directory": directory,
            "series_uid": uid,
            "x": 0,
            "y": 0,
            "z": 0
        }),
    );
    assert!(probe.get("isError").is_none(), "probe failed: {probe:?}");
    session.finish();
}

#[test]
fn blank_slices_at_different_time_points_are_not_dropped_as_duplicates() {
    let dir = TempDir::new("review3_blank_timepoints");
    let uid = "1.2.3.9904.1";
    for phase in 0..3usize {
        for slice in 0..4usize {
            let value = if slice == 0 {
                0
            } else {
                (phase * 10 + slice) as i32
            };
            let mut spec = ImageSpec::new(uid, 1, 1, vec![value]);
            spec.ipp = [0.0, 0.0, slice as f64 * 2.0];
            spec.slice_spacing_hint = Some(2.0);
            spec.instance_number = (phase * 100 + slice + 1) as i32;
            dir.write(&format!("blank/p{phase}_s{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let scan = scan_directory(&dir.path().join("blank")).expect("scan time points");
    assert_eq!(scan.volumes.len(), 3, "skipped: {:?}", scan.skipped);
    assert!(
        scan.volumes.iter().all(|volume| volume.slices == 4),
        "blank slices must stay in every time point: {:?}",
        scan.volumes.iter().map(|v| v.slices).collect::<Vec<_>>()
    );
}

#[test]
fn duplicate_filter_requires_identical_full_position() {
    let dir = TempDir::new("review3_full_position_duplicate");
    let uid = "1.2.3.9904.2";
    for (name, x) in [("a", 0.0), ("b", 200.0)] {
        let mut spec = ImageSpec::new(uid, 1, 1, vec![7]);
        spec.ipp = [x, 0.0, 0.0];
        dir.write(&format!("far/{name}.dcm"), &image_bytes(&spec));
    }
    let scan = scan_directory(&dir.path().join("far")).expect("scan in-plane-separated slices");
    assert!(
        scan.volumes.is_empty(),
        "slices 200 mm apart in-plane must not be dropped as one duplicate: {:?}",
        scan.volumes
    );
    assert!(
        !scan.skipped.is_empty(),
        "the inconsistent series must be reported skipped"
    );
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

#[test]
fn siemens_mosaic_warns_when_spacing_or_slice_order_is_assumed() {
    let root = TempDir::new("review3_mosaic_assumed");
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

#[test]
fn scanning_checks_preamble_before_reading_and_bounds_file_size() {
    let root = TempDir::new("review3_huge_files");
    let uid = "1.2.3.9906.1";
    for k in 0..2usize {
        let mut spec = ImageSpec::new(uid, 2, 2, vec![5 + k as i32; 4]);
        spec.ipp = [0.0, 0.0, k as f64];
        spec.slice_spacing_hint = Some(1.0);
        root.write(&format!("huge/good_{k}.dcm"), &image_bytes(&spec));
    }
    let stray_path = root.path().join("huge/stray_1_5gb.bin");
    let stray = std::fs::File::create(&stray_path).expect("create stray huge file");
    stray
        .set_len(1_500_000_000)
        .expect("sparse stray huge file size");
    drop(stray);
    let fake_path = root.path().join("huge/fake_1_5gb.dcm");
    let mut fake = std::fs::File::create(&fake_path).expect("create fake huge DICOM");
    fake.write_all(&preamble_dicm())
        .expect("write preamble/magic");
    fake.set_len(1_500_000_000)
        .expect("sparse fake huge DICOM size");
    drop(fake);

    let scan = scan_directory(&root.path().join("huge")).expect("scan directory with huge files");
    assert_eq!(
        scan.volumes.len(),
        1,
        "good series must survive huge skipped files: {:?}",
        scan.skipped
    );
    let stray_entry = scan
        .skipped
        .iter()
        .find(|entry| entry.file.as_deref() == Some("stray_1_5gb.bin"))
        .expect("stray file should be reported skipped");
    let stray_reason = stray_entry.reason.to_lowercase();
    assert!(
        stray_reason.contains("dicom"),
        "stray non-DICOM file should be rejected by preamble: {stray_reason}"
    );
    let fake_entry = scan
        .skipped
        .iter()
        .find(|entry| entry.file.as_deref() == Some("fake_1_5gb.dcm"))
        .expect("oversized DICOM-like file should be reported skipped");
    let fake_reason = fake_entry.reason.to_lowercase();
    assert!(
        fake_reason.contains("large")
            || fake_reason.contains("size")
            || fake_reason.contains("limit"),
        "oversized file should be rejected before reading: {fake_reason}"
    );
    drop(std::fs::remove_file(stray_path));
    drop(std::fs::remove_file(fake_path));
}
