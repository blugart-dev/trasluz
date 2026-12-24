mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};

use common::*;
use serde_json::{Value, json};
use voxel::volume::{load_volume, scan_directory};

const TAG_PATIENT_NAME: Tag = (0x0010, 0x0010);
const TAG_PATIENT_ID: Tag = (0x0010, 0x0020);
const TAG_PATIENT_BIRTH_DATE: Tag = (0x0010, 0x0030);
const TAG_ACCESSION_NUMBER: Tag = (0x0008, 0x0050);
const TAG_ACQUISITION_TIME: Tag = (0x0008, 0x0032);
const TAG_CONTENT_TIME: Tag = (0x0008, 0x0033);
const TAG_STUDY_UID: Tag = (0x0020, 0x000D);
const TAG_STUDY_DESCRIPTION: Tag = (0x0008, 0x1030);
const TAG_SERIES_DESCRIPTION: Tag = (0x0008, 0x103E);
const TAG_BODY_PART: Tag = (0x0018, 0x0015);
const TAG_WINDOW_CENTER: Tag = (0x0028, 0x1050);
const TAG_WINDOW_WIDTH: Tag = (0x0028, 0x1051);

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
                "clientInfo": {"name": "voxel-review4", "version": "1.0.0"}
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

fn assert_ok(result: &Value, what: &str) {
    assert!(result.get("isError").is_none(), "{what} failed: {result:?}");
}

fn dynamic_spec(uid: &str, phase: usize, slice: usize, tag: Tag, time: &str) -> ImageSpec {
    let mut spec = ImageSpec::new(uid, 1, 1, vec![(phase * 100 + slice * 10) as i32]);
    spec.ipp = [0.0, 0.0, slice as f64 * 2.0];
    spec.slice_spacing_hint = Some(2.0);
    spec.instance_number = (phase * 10 + slice + 1) as i32;
    spec.extra_elements = vec![explicit_elem(tag, "TM", time.as_bytes())];
    spec
}

fn check_dynamic_times(tag: Tag, phase_times: [[&str; 3]; 2]) {
    let dir = TempDir::new("review4_dynamic_times");
    let uid = "1.2.3.9941.1";
    for (phase, times) in phase_times.iter().enumerate() {
        for (slice, time) in times.iter().enumerate() {
            let spec = dynamic_spec(uid, phase, slice, tag, time);
            dir.write(&format!("p{phase}_s{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let scan = scan_directory(dir.path()).expect("scan dynamic series");
    assert_eq!(
        scan.volumes.len(),
        2,
        "expected two phase volumes: {:?}",
        scan.skipped
    );
    for volume in &scan.volumes {
        assert_eq!(volume.slices, 3);
        let loaded = load_volume(dir.path(), &volume.series_uid).expect("load phase volume");
        let values: Vec<i32> = (0..3)
            .map(|z| loaded.probe(0, 0, z).unwrap().value as i32)
            .collect();
        assert!(
            values == vec![0, 10, 20] || values == vec![100, 110, 120],
            "slices were swapped between phases by time ordering: {values:?} (desc: {:?})",
            volume.description
        );
    }
}

#[test]
fn dynamic_series_ignores_unsorted_acquisition_and_content_times() {
    check_dynamic_times(
        TAG_ACQUISITION_TIME,
        [
            ["100000", "100400", "100200"],
            ["100100", "100300", "100500"],
        ],
    );
    check_dynamic_times(
        TAG_CONTENT_TIME,
        [
            ["235950", "000050", "235958"],
            ["235955", "000010", "000020"],
        ],
    );
}

#[test]
fn acquisition_and_content_time_still_distinguish_duplicates() {
    let dir = TempDir::new("review4_duplicate_time");
    let uid = "1.2.3.9941.2";
    for (index, time) in ["100000", "100001"].into_iter().enumerate() {
        let mut spec = ImageSpec::new(uid, 1, 1, vec![7]);
        spec.ipp = [0.0, 0.0, 0.0];
        spec.instance_number = 1;
        spec.extra_elements = vec![explicit_elem(TAG_CONTENT_TIME, "TM", time.as_bytes())];
        dir.write(&format!("d{index}.dcm"), &image_bytes(&spec));
    }
    let scan = scan_directory(dir.path()).expect("scan duplicate time");
    assert!(
        scan.volumes.iter().all(|volume| !volume
            .warnings
            .iter()
            .any(|w| w.contains("dropped duplicate"))),
        "time points must not be dropped as exact duplicates: {:?}",
        scan.volumes
    );
    assert!(
        !scan.skipped.is_empty() || scan.volumes.len() == 2,
        "different content times must not be silently collapsed: volumes={:?} skipped={:?}",
        scan.volumes.len(),
        scan.skipped
    );
}

fn privacy_spec(uid: &str, z: f64, value: i32) -> ImageSpec {
    let mut spec = ImageSpec::new(uid, 2, 2, vec![value; 4]);
    spec.modality = "MR".to_string();
    spec.ipp = [0.0, 0.0, z];
    spec.slice_spacing_hint = Some(1.0);
    spec.extra_elements = vec![
        explicit_elem(TAG_PATIENT_NAME, "PN", "MUÑOZ^DOE JOHN".as_bytes()),
        explicit_elem(TAG_PATIENT_ID, "LO", b"826"),
        explicit_elem(TAG_PATIENT_BIRTH_DATE, "DA", b"19881231"),
        explicit_elem(TAG_ACCESSION_NUMBER, "SH", b"ACC-554433"),
        explicit_elem(TAG_STUDY_UID, "UI", b"1.2.3.9902.100"),
        explicit_elem(
            TAG_STUDY_DESCRIPTION,
            "LO",
            "SECRET_STUDY_DESC MUÑOZ 826".as_bytes(),
        ),
        explicit_elem(
            TAG_SERIES_DESCRIPTION,
            "LO",
            "SECRET_SERIES_DESC MUÑOZ 826".as_bytes(),
        ),
        explicit_elem(TAG_BODY_PART, "CS", b"BRAIN"),
        explicit_elem(TAG_WINDOW_CENTER, "DS", b"HIDDEN_WARN_VALUE"),
        explicit_elem(TAG_WINDOW_WIDTH, "DS", b"400"),
    ];
    spec
}

#[test]
fn default_mcp_output_is_allow_listed_and_folder_ids_work_everywhere() {
    let root = TempDir::new("review4_privacy");
    let uid = "1.2.826.0.1.3680043.8.498.777.1";
    let folder = "MUÑOZ Clinic/SUBFOLDER";
    for k in 0..2usize {
        root.write(
            &format!("{folder}/MUÑOZ_secret_file_{k}.dcm"),
            &image_bytes(&privacy_spec(uid, k as f64, (k + 1) as i32)),
        );
    }
    root.write(
        &format!("{folder}/MUÑOZ_secret_skipped.txt"),
        b"not a dicom file\n",
    );
    let secrets = [
        "MUÑOZ",
        "Clinic",
        "SUBFOLDER",
        "secret_file",
        "secret_skipped",
        "HIDDEN_WARN_VALUE",
        "DOE",
        "JOHN",
        "19881231",
        "ACC-554433",
        "SECRET_STUDY_DESC",
        "SECRET_SERIES_DESC",
    ];
    let mut session = Session::start(root.path(), &[]);
    session.initialize();
    let listed = session.call_tool(
        "list_series",
        json!({"directory": ".", "recursive": true, "detail": true}),
    );
    assert_ok(&listed, "list_series");
    let raw = listed.to_string() + &session.last_raw;
    for secret in secrets {
        assert!(
            !raw.contains(secret),
            "default response leaked {secret:?}: {raw}"
        );
    }
    assert!(!raw.contains("[redacted]"), "no text rewriting: {raw}");
    let payload = content_json(&listed);
    let directory_id = payload["directory"]
        .as_str()
        .expect("opaque root directory id")
        .to_string();
    assert_ne!(
        directory_id, ".",
        "root must be referred to by an opaque id"
    );
    let series = payload["series"].as_array().expect("series array");
    assert_eq!(series.len(), 1, "{payload}");
    assert_eq!(series[0]["uid"], json!(uid), "UID must not be corrupted");
    assert_eq!(series[0]["modality"], json!("MR"));
    assert_eq!(series[0]["slices"], json!(2));
    assert_eq!(series[0]["body_part"], json!("BRAIN"));
    assert!(series[0].get("description").is_none(), "{payload}");
    assert!(series[0].get("series_description").is_none(), "{payload}");
    assert!(series[0].get("study_description").is_none(), "{payload}");
    let series_dir = series[0]["directory"]
        .as_str()
        .expect("opaque series directory id")
        .to_string();
    assert_ne!(series_dir, folder);
    assert_ne!(series_dir, directory_id);
    let skipped = payload["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    assert!(skipped[0].get("file").is_none(), "{skipped:?}");
    assert!(
        !skipped[0]["reason"].as_str().unwrap_or("").is_empty(),
        "{skipped:?}"
    );

    for (tool, args) in [
        ("list_series", json!({"directory": series_dir})),
        ("list_studies", json!({"directory": series_dir})),
        (
            "render_slice",
            json!({
                "directory": series_dir, "series_uid": uid, "plane": "axial",
                "index": 0, "window": "0,1000"
            }),
        ),
        (
            "render_mip",
            json!({
                "directory": series_dir, "series_uid": uid, "plane": "axial",
                "window": "0,1000"
            }),
        ),
        (
            "probe_voxel",
            json!({"directory": series_dir, "series_uid": uid, "x": 0, "y": 0, "z": 1}),
        ),
        (
            "region_statistics",
            json!({
                "directory": series_dir, "series_uid": uid, "slice": 0,
                "shape": "rectangle", "x": 0, "y": 0, "width": 1, "height": 1
            }),
        ),
        (
            "volume_extrema",
            json!({"directory": series_dir, "series_uid": uid}),
        ),
        (
            "line_profile",
            json!({
                "directory": series_dir, "series_uid": uid,
                "start": {"x": 0, "y": 0, "z": 0},
                "end": {"x": 0, "y": 0, "z": 1}
            }),
        ),
    ] {
        let result = session.call_tool(tool, args);
        assert_ok(&result, tool);
        if tool == "probe_voxel" {
            assert_eq!(content_json(&result)["value"], json!(2.0));
        }
    }
    let explicit = session.call_tool("list_series", json!({"directory": folder, "detail": true}));
    assert_ok(&explicit, "explicit caller path");
    let explicit_raw = explicit.to_string() + &session.last_raw;
    for secret in ["MUÑOZ", "Clinic", "SUBFOLDER"] {
        assert!(
            !explicit_raw.contains(secret),
            "explicit path echoes folder name {secret:?}: {explicit_raw}"
        );
    }
    session.finish();

    let mut again = Session::start(root.path(), &[]);
    again.initialize();
    let old_id = again.call_tool(
        "list_series",
        json!({"directory": directory_id, "recursive": true}),
    );
    assert_eq!(
        old_id["isError"],
        json!(true),
        "folder ids are salted per server run: {old_id:?}"
    );
    let reopened = again.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&reopened, "fresh opaque ids in new session");
    let reopened_payload = content_json(&reopened);
    assert_ne!(reopened_payload["directory"], json!(directory_id));
    assert_ne!(
        reopened_payload["series"][0]["directory"],
        json!(series_dir)
    );
    again.finish();

    let mut shown = Session::start(root.path(), &["--show-free-text"]);
    shown.initialize();
    let raw_list = shown.call_tool(
        "list_series",
        json!({"directory": ".", "recursive": true, "detail": true}),
    );
    assert_ok(&raw_list, "show-free-text list");
    let raw_show = raw_list.to_string() + &shown.last_raw;
    for expected in [
        "MUÑOZ Clinic/SUBFOLDER",
        "MUÑOZ_secret_skipped.txt",
        "SECRET_STUDY_DESC",
        "SECRET_SERIES_DESC",
        "HIDDEN_WARN_VALUE",
    ] {
        assert!(
            raw_show.contains(expected),
            "show-free-text should expose real text/path {expected:?}: {raw_show}"
        );
    }
    assert!(!raw_show.contains("[redacted]"), "no rewriting: {raw_show}");
    let show_json = content_json(&raw_list);
    assert_eq!(show_json["series"][0]["uid"], json!(uid));
    let real_dir = show_json["series"][0]["directory"]
        .as_str()
        .expect("real directory path with flag")
        .to_string();
    assert!(real_dir.contains("MUÑOZ Clinic"));
    let probe = shown.call_tool(
        "probe_voxel",
        json!({"directory": real_dir, "series_uid": uid, "x": 0, "y": 0, "z": 1}),
    );
    assert_ok(&probe, "open with 826 patient id");
    assert_eq!(content_json(&probe)["value"], json!(2.0));
    shown.finish();
}

#[test]
fn recursive_listing_entries_match_opening_for_series_split_across_folders() {
    let root = TempDir::new("review4_split_folders");
    let uid = "1.2.3.9942.1";
    for (folder, offset, base) in [("folderA", 0, 1), ("folderB", 4, 101)] {
        for slice in 0..4usize {
            let mut spec = ImageSpec::new(uid, 1, 1, vec![(base + slice) as i32]);
            spec.ipp = [0.0, 0.0, (offset + slice) as f64];
            spec.slice_spacing_hint = Some(1.0);
            root.write(&format!("{folder}/slice_{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let mut session = Session::start(root.path(), &[]);
    session.initialize();
    let listed = session.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&listed, "recursive list");
    let raw = listed.to_string() + &session.last_raw;
    for folder in ["folderA", "folderB"] {
        assert!(
            !raw.contains(folder),
            "default leaked folder {folder}: {raw}"
        );
    }
    let payload = content_json(&listed);
    let series = payload["series"].as_array().expect("series");
    assert_eq!(series.len(), 2, "{payload}");
    let mut opened = 0usize;
    for entry in series {
        let slices = entry["slices"].as_u64().expect("slices") as usize;
        let directory = entry["directory"].as_str().expect("directory id");
        let subset = session.call_tool("list_series", json!({"directory": directory}));
        assert_ok(&subset, "open listed directory");
        let subset_json = content_json(&subset);
        let subset_series = subset_json["series"].as_array().expect("subset series");
        assert_eq!(subset_series.len(), 1, "{subset_json}");
        assert_eq!(
            subset_series[0]["slices"].as_u64().unwrap() as usize,
            slices,
            "listing announced {slices} slices but opening the listed directory disagrees: {subset_json}"
        );
        let probe = session.call_tool(
            "probe_voxel",
            json!({"directory": directory, "series_uid": uid, "x": 0, "y": 0, "z": 0}),
        );
        assert_ok(&probe, "probe listed directory");
        opened += 1;
    }
    assert_eq!(opened, 2);
    session.finish();
}
