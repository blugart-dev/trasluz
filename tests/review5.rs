mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};

use common::*;
use serde_json::{Value, json};

const TAG_STUDY_UID: Tag = (0x0020, 0x000D);
const TAG_BODY_PART: Tag = (0x0018, 0x0015);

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
                "clientInfo": {"name": "voxel-review5", "version": "1.0.0"}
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

fn assert_tool_error(result: &Value, what: &str) {
    assert_eq!(
        result["isError"],
        json!(true),
        "{what} should fail: {result:?}"
    );
}

fn is_valid_dicom_uid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && !value.starts_with('.')
        && !value.ends_with('.')
        && value
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
}

fn simple_series(root: &TempDir, folder: &str, uid: &str, z_start: f64, count: usize) {
    for slice in 0..count {
        let mut spec = ImageSpec::new(uid, 1, 1, vec![(slice + 1) as i32]);
        spec.modality = "MR".to_string();
        spec.ipp = [0.0, 0.0, z_start + slice as f64];
        spec.slice_spacing_hint = Some(1.0);
        root.write(&format!("{folder}/s{slice}.dcm"), &image_bytes(&spec));
    }
}

#[test]
fn invalid_uid_and_modality_are_replaced_by_stable_tool_usable_tokens() {
    let root = TempDir::new("review5_invalid_ids");
    let bad_uid = "SECRET_UID_FREE_TEXT";
    let bad_study = "SECRET_STUDY_UID";
    for k in 0..2usize {
        let mut spec = ImageSpec::new(bad_uid, 2, 2, vec![(k + 1) as i32; 4]);
        spec.modality = "SECRETMODALITY".to_string();
        spec.ipp = [0.0, 0.0, k as f64];
        spec.slice_spacing_hint = Some(1.0);
        spec.extra_elements = vec![explicit_elem(TAG_STUDY_UID, "UI", bad_study.as_bytes())];
        root.write(&format!("case/a{k}.dcm"), &image_bytes(&spec));
    }
    let skip_uid = "SECRET_SKIP_UID";
    let mut good_bad_series = ImageSpec::new(skip_uid, 1, 1, vec![9]);
    good_bad_series.ipp = [0.0, 0.0, 0.0];
    root.write("badseries/good.dcm", &image_bytes(&good_bad_series));
    let mut truncated = image_bytes(&good_bad_series);
    truncated.truncate(truncated.len() - 3);
    root.write("badseries/truncated.dcm", &truncated);

    let mut session = Session::start(root.path(), &[]);
    session.initialize();
    let listed = session.call_tool(
        "list_series",
        json!({"directory": ".", "recursive": true, "detail": true}),
    );
    assert_ok(&listed, "list_series");
    let raw = listed.to_string() + &session.last_raw;
    for secret in [bad_uid, bad_study, "SECRETMODALITY", skip_uid] {
        assert!(
            !raw.contains(secret),
            "default leaked invalid identifier {secret:?}: {raw}"
        );
    }
    let payload = content_json(&listed);
    let series = payload["series"].as_array().expect("series");
    assert_eq!(series.len(), 1, "{payload}");
    let uid = series[0]["uid"]
        .as_str()
        .expect("replacement uid")
        .to_string();
    let modality = series[0]["modality"]
        .as_str()
        .expect("replacement modality")
        .to_string();
    let study_uid = series[0]["study_uid"]
        .as_str()
        .expect("replacement study uid")
        .to_string();
    assert!(is_valid_dicom_uid(&uid), "replacement UID: {uid}");
    assert!(
        is_valid_dicom_uid(&study_uid),
        "replacement study UID: {study_uid}"
    );
    assert_ne!(uid, bad_uid);
    assert_ne!(study_uid, bad_study);
    assert_ne!(modality, "SECRETMODALITY");
    assert!(
        !modality.is_empty()
            && modality.len() <= 16
            && modality
                .chars()
                .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit()),
        "replacement modality form: {modality:?}"
    );
    let skipped = payload["skipped"].as_array().expect("skipped");
    let skipped_uid = skipped
        .iter()
        .find_map(|entry| entry["uid"].as_str())
        .expect("skipped series uid");
    assert!(
        is_valid_dicom_uid(skipped_uid),
        "skipped UID: {skipped_uid}"
    );
    assert_ne!(skipped_uid, skip_uid);

    let repeat = session.call_tool(
        "list_series",
        json!({"directory": ".", "recursive": true, "detail": true}),
    );
    assert_ok(&repeat, "repeat list");
    let repeat_json = content_json(&repeat);
    assert_eq!(repeat_json["series"][0]["uid"], json!(uid));
    assert_eq!(repeat_json["series"][0]["modality"], json!(modality));
    assert_eq!(repeat_json["series"][0]["study_uid"], json!(study_uid));

    let directory = series[0]["directory"]
        .as_str()
        .expect("series directory id");
    let probe = session.call_tool(
        "probe_voxel",
        json!({"directory": directory, "series_uid": uid, "x": 1, "y": 1, "z": 1}),
    );
    assert_ok(&probe, "probe with replacement uid");
    assert_eq!(content_json(&probe)["value"], json!(2.0));
    let render = session.call_tool(
        "render_slice",
        json!({
            "directory": directory, "series_uid": uid, "plane": "axial",
            "index": 0, "window": "0,10"
        }),
    );
    assert_ok(&render, "render with replacement uid");
    let skipped_select = session.call_tool(
        "probe_voxel",
        json!({"directory": directory, "series_uid": skipped_uid, "x": 0, "y": 0, "z": 0}),
    );
    assert_tool_error(&skipped_select, "select skipped replacement uid");
    assert!(!skipped_select.to_string().contains(skip_uid));
    session.finish();

    let mut shown = Session::start(root.path(), &["--show-free-text"]);
    shown.initialize();
    let shown_list = shown.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&shown_list, "show-free-text list");
    let shown_raw = shown_list.to_string() + &shown.last_raw;
    assert!(
        shown_raw.contains(bad_uid),
        "flag should expose real UID text: {shown_raw}"
    );
    assert!(
        shown_raw.contains("SECRETMODALITY"),
        "flag should expose real modality text: {shown_raw}"
    );
    shown.finish();
}

#[test]
fn split_folder_series_opens_with_partial_volume_warning() {
    let root = TempDir::new("review5_split_warning");
    let uid = "1.2.3.9952.1";
    simple_series(&root, "folderA", uid, 0.0, 2);
    simple_series(&root, "folderB", uid, 2.0, 2);
    let mut session = Session::start(root.path(), &[]);
    session.initialize();
    let listed = session.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&listed, "recursive list");
    let payload = content_json(&listed);
    let series = payload["series"].as_array().expect("series");
    assert_eq!(series.len(), 2, "{payload}");
    for entry in series {
        let warnings = entry["warnings"].as_array().expect("warnings");
        assert!(
            warnings.iter().any(|warning| {
                let text = warning.as_str().unwrap_or("").to_lowercase();
                text.contains("folder") && (text.contains("split") || text.contains("partial"))
            }),
            "split-folder listing must warn about partial volume: {warnings:?}"
        );
        let directory = entry["directory"].as_str().expect("directory id");
        let flat = session.call_tool("list_series", json!({"directory": directory}));
        assert_ok(&flat, "flat listing of split folder");
        let flat_json = content_json(&flat);
        let flat_warnings = flat_json["series"][0]["warnings"]
            .as_array()
            .expect("flat warnings");
        assert!(
            flat_warnings.iter().any(|w| w
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("folder")),
            "flat opening must also warn: {flat_warnings:?}"
        );
        let render = session.call_tool(
            "render_slice",
            json!({
                "directory": directory, "series_uid": uid, "plane": "axial",
                "index": 0, "window": "0,10"
            }),
        );
        assert_ok(&render, "render split folder");
        let render_text = render["content"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["type"] == json!("text"))
            .and_then(|item| item["text"].as_str())
            .expect("render text");
        let render_json: Value = serde_json::from_str(render_text).expect("render JSON");
        assert!(
            render_json["warnings"].as_array().unwrap().iter().any(|w| w
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("folder")),
            "render metadata must warn: {render_json}"
        );
        let probe = session.call_tool(
            "probe_voxel",
            json!({"directory": directory, "series_uid": uid, "x": 0, "y": 0, "z": 0}),
        );
        assert_ok(&probe, "probe split folder");
        let probe_json = content_json(&probe);
        assert!(
            probe_json["warnings"]
                .as_array()
                .is_some_and(|w| w.iter().any(|warning| warning
                    .as_str()
                    .unwrap_or("")
                    .to_lowercase()
                    .contains("folder"))),
            "probe must warn: {probe_json}"
        );
    }
    session.finish();
}

#[test]
fn truncated_file_in_one_folder_does_not_hide_same_series_in_another_folder() {
    let root = TempDir::new("review5_truncated_other_folder");
    let uid = "1.2.3.9953.1";
    simple_series(&root, "good", uid, 0.0, 2);
    let mut spec = ImageSpec::new(uid, 1, 1, vec![7]);
    spec.modality = "MR".to_string();
    spec.ipp = [0.0, 0.0, 2.0];
    root.write("good/extra.dcm", &image_bytes(&spec));
    let mut bad = image_bytes(&spec);
    bad.truncate(bad.len() - 3);
    root.write("truncated/broken.dcm", &bad);

    let mut session = Session::start(root.path(), &[]);
    session.initialize();
    let listed = session.call_tool(
        "list_series",
        json!({"directory": ".", "recursive": true, "detail": true}),
    );
    assert_ok(&listed, "recursive list");
    let payload = content_json(&listed);
    let series = payload["series"].as_array().expect("series");
    assert_eq!(
        series.len(),
        1,
        "truncated file in another folder must not hide this folder's series: {payload}"
    );
    assert_eq!(series[0]["slices"], json!(3));
    let directory = series[0]["directory"].as_str().expect("directory id");
    let probe = session.call_tool(
        "probe_voxel",
        json!({"directory": directory, "series_uid": uid, "x": 0, "y": 0, "z": 1}),
    );
    assert_ok(&probe, "open listed directory");
    assert_eq!(content_json(&probe)["value"], json!(2.0));
    let flat = session.call_tool("list_series", json!({"directory": directory}));
    assert_ok(&flat, "flat list");
    assert_eq!(
        content_json(&flat)["series"][0]["slices"],
        json!(3),
        "listing and opening must agree"
    );
    session.finish();
}

#[cfg(windows)]
fn replace_with_outside_link(folder: &Path, outside: &Path) -> bool {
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
fn replace_with_outside_link(folder: &Path, outside: &Path) -> bool {
    let _ = std::fs::remove_dir_all(folder);
    std::os::unix::fs::symlink(outside, folder).is_ok()
}

#[test]
fn cached_folder_id_rechecks_confinement_when_folder_becomes_a_junction() {
    let root = TempDir::new("review5_junction_root");
    let outside = TempDir::new("review5_junction_outside");
    let inside_uid = "1.2.3.9954.1";
    let outside_uid = "1.2.3.9954.2";
    simple_series(&root, "case", inside_uid, 0.0, 1);
    simple_series(&outside, "outside", outside_uid, 0.0, 1);
    let mut session = Session::start(root.path(), &[]);
    session.initialize();
    let listed = session.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&listed, "initial list");
    let payload = content_json(&listed);
    let directory = payload["series"][0]["directory"]
        .as_str()
        .expect("folder id")
        .to_string();
    let folder = root.path().join("case");
    let outside_dir = outside.path().join("outside");
    if !replace_with_outside_link(&folder, &outside_dir) {
        session.finish();
        return;
    }
    let listed_after = session.call_tool(
        "list_series",
        json!({"directory": directory, "detail": true}),
    );
    assert_tool_error(&listed_after, "list cached id after junction");
    let after_raw = listed_after.to_string();
    assert!(!after_raw.contains(outside_uid));
    let probe = session.call_tool(
        "probe_voxel",
        json!({"directory": directory, "series_uid": outside_uid, "x": 0, "y": 0, "z": 0}),
    );
    assert_tool_error(&probe, "probe cached id after junction");
    session.finish();
}

#[test]
fn folder_ids_are_salted_per_server_run() {
    let root = TempDir::new("review5_salted_ids");
    let uid = "1.2.3.9955.1";
    simple_series(&root, "guessable_folder", uid, 0.0, 1);
    let mut first = Session::start(root.path(), &[]);
    first.initialize();
    let first_list = first.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&first_list, "first list");
    let first_json = content_json(&first_list);
    let first_dir = first_json["series"][0]["directory"]
        .as_str()
        .expect("directory id")
        .to_string();
    let first_root = first_json["directory"]
        .as_str()
        .expect("root id")
        .to_string();
    let repeated = first.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&repeated, "repeat list");
    let repeated_json = content_json(&repeated);
    assert_eq!(repeated_json["series"][0]["directory"], json!(first_dir));
    assert_eq!(repeated_json["directory"], json!(first_root));
    first.finish();

    let mut second = Session::start(root.path(), &[]);
    second.initialize();
    let second_list = second.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&second_list, "second list");
    let second_json = content_json(&second_list);
    let second_dir = second_json["series"][0]["directory"]
        .as_str()
        .expect("second directory id")
        .to_string();
    let second_root = second_json["directory"]
        .as_str()
        .expect("second root id")
        .to_string();
    assert_ne!(first_dir, second_dir, "folder id must be salted per run");
    assert_ne!(first_root, second_root, "root id must be salted per run");
    let old_id = second.call_tool("list_series", json!({"directory": first_dir}));
    assert_tool_error(&old_id, "old run folder id");
    let explicit = second.call_tool("list_series", json!({"directory": "guessable_folder"}));
    assert_ok(&explicit, "explicit path still accepted");
    assert_eq!(
        content_json(&explicit)["series"][0]["directory"],
        json!(second_dir)
    );
    second.finish();
}

#[test]
fn standard_body_part_terms_are_allow_listed() {
    let root = TempDir::new("review5_body_parts");
    let terms = [
        "ABDOMEN",
        "ABDOMENPELVIS",
        "ADRENAL",
        "ANKLE",
        "AORTA",
        "ARM",
        "AXILLA",
        "BLADDER",
        "BRAIN",
        "BREAST",
        "CALF",
        "CAROTID",
        "CHEST",
        "CLAVICLE",
        "COCHLEA",
        "COLON",
        "CORNEA",
        "CSPINE",
        "ELBOW",
        "EXTREMITY",
        "EYE",
        "FACE",
        "FEMUR",
        "FINGER",
        "FOOT",
        "FOREARM",
        "GALLBLADDER",
        "HAND",
        "HEAD",
        "HEADNECK",
        "HEART",
        "HIP",
        "ILIAC",
        "JAW",
        "KIDNEY",
        "KNEE",
        "LARYNX",
        "LEG",
        "LIVER",
        "LSPINE",
        "LUNG",
        "MANDIBLE",
        "MASTOID",
        "MAXILLA",
        "NECK",
        "NOSE",
        "ORBIT",
        "OVARY",
        "PANCREAS",
        "PAROTID",
        "PELVIS",
        "PENIS",
        "PITUITARY",
        "PROSTATE",
        "RADIUS",
        "RECTUM",
        "RIB",
        "SACRUM",
        "SCAPULA",
        "SHOULDER",
        "SKULL",
        "SPINE",
        "SPLEEN",
        "STERNUM",
        "THIGH",
        "THORAX",
        "THYROID",
        "TIBIA",
        "TOE",
        "TSPINE",
        "ULNA",
        "URETER",
        "URETHRA",
        "UTERUS",
        "VAGINA",
        "WHOLEBODY",
        "WRIST",
    ];
    for (index, term) in terms.iter().enumerate() {
        let uid = format!("1.2.3.9956.{}", index + 1);
        let mut spec = ImageSpec::new(&uid, 1, 1, vec![1]);
        spec.modality = "MR".to_string();
        spec.extra_elements = vec![explicit_elem(TAG_BODY_PART, "CS", term.as_bytes())];
        root.write(&format!("parts/{index}_{term}.dcm"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path(), &[]);
    session.initialize();
    let listed = session.call_tool("list_series", json!({"directory": "parts"}));
    assert_ok(&listed, "list body parts");
    let payload = content_json(&listed);
    let series = payload["series"].as_array().expect("series");
    assert_eq!(series.len(), terms.len(), "{payload}");
    let reported: Vec<&str> = series
        .iter()
        .filter_map(|entry| entry["body_part"].as_str())
        .collect();
    for term in terms {
        assert!(
            reported.contains(&term),
            "missing allow-listed body part {term}: {reported:?}"
        );
    }
    session.finish();
}
