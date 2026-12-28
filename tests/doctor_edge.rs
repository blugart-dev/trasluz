mod common;

use std::path::Path;

use common::cli::{dir_arg, trasluz, was_done};
use common::doctor::*;
use common::gunzip::crc32;
use common::*;
use serde_json::{Value, json};

fn s(value: &str) -> String {
    value.to_string()
}

fn run_doctor(path: &Path, extra: &[&str]) -> (Value, String) {
    let report = path.with_extension("doctor-report.html");
    let mut args = vec![s("doctor"), dir_arg(path)];
    args.extend(extra.iter().map(|arg| s(arg)));
    args.push(s("--out"));
    args.push(dir_arg(&report));
    let output = trasluz(&args);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).expect("doctor JSON");
    let html = std::fs::read_to_string(&report).unwrap_or_default();
    (json, html)
}

#[test]
fn doctor_reports_zip_method_and_short_truncated_dicom() {
    let dir = TempDir::new("doctor-edge");
    let mut spec = ImageSpec::new("1.2.3.80.1", 2, 2, vec![1, 2, 3, 4]);
    spec.ipp = [0.0, 0.0, 0.0];
    tag_study_and_identity(
        &mut spec,
        "1.2.3.80",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "A^B",
        "ID-A",
    );
    let dcm = image_bytes(&spec);
    let archive = zip_bytes(&[
        ("good.dcm", &dcm, ZipMethod::Deflate),
        ("unsupported.bin", b"abc", ZipMethod::Raw(12)),
    ]);
    let zip_path = dir.write("methods.zip", &archive);
    let (json, _) = run_doctor(&zip_path, &["--lang", "en"]);
    let problems = json["media"]["zip"]["problems"].as_array().unwrap();
    assert!(
        problems
            .iter()
            .any(|issue| issue["message"].as_str().unwrap_or("").contains("BZIP2")),
        "{problems:?}"
    );
    assert_eq!(json["studies"].as_array().unwrap().len(), 1);
    assert!(
        json["studies"][0]["series"][0]["thumbnail_data_uri"]
            .as_str()
            .unwrap_or("")
            .starts_with("data:image/png;base64,")
    );

    // A DICOM file cut before the 132-byte preamble is a truncated file, not
    // non-DICOM content.
    let dir = TempDir::new("doctor-edge-short");
    dir.write("good.dcm", &dcm);
    dir.write("short.dcm", &dcm[..50]);
    let (json, _) = run_doctor(dir.path(), &["--lang", "en"]);
    assert!(
        json["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["message"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("truncated")),
        "{}",
        json["issues"]
    );
    assert_eq!(json["non_dicom"].as_array().unwrap().len(), 0);
    assert!(
        json["request_text"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("truncated")
    );
}

/// Large ones say their sizes and places in 64 bits, and small ones may too.
#[test]
fn a_zip_with_wide_numbers_is_read_as_any_other() {
    let entry = |at: usize| {
        let place = [0.0, 0.0, at as f64];
        let mut spec = slice_spec("1.2.3.85.1", 2, 2, vec![1, 2, 3, 4], place);
        let image_type = "ORIGINAL\\PRIMARY\\AXIAL";
        tag_study_and_identity(&mut spec, "1.2.3.85", image_type, "A^B", "ID-A");
        let data = image_bytes(&spec);
        PackedEntry {
            name: format!("IMAGES/I{at}"),
            method: 8,
            payload: deflate_stored(&data),
            crc: crc32(&data),
            len: data.len(),
        }
    };
    let entries: Vec<PackedEntry> = (0..4).map(entry).collect();
    let [narrow, wide] = [zip_packed(&entries), zip_wide(&entries)].map(|archive| {
        let dir = TempDir::new("doctor-wide");
        let json = doctor_with(&dir.write("copy.zip", &archive), &["--show-free-text"]);
        assert_eq!(json["studies"].as_array().unwrap().len(), 1);
        let found = problems(&json);
        (json["studies"].clone(), json["summary"].clone(), found)
    });
    assert_eq!(narrow, wide);
}

#[test]
fn doctor_mcp_accepts_zip_under_root_without_leaking_name() {
    let root = TempDir::new("doctor-mcp-zip");
    let mut spec = ImageSpec::new("1.2.3.90.1", 2, 2, vec![4, 3, 2, 1]);
    spec.ipp = [0.0, 0.0, 0.0];
    tag_study_and_identity(
        &mut spec,
        "1.2.3.90",
        "ORIGINAL\\PRIMARY\\AXIAL",
        "SECRET^MCPZIP",
        "SECRET-MCPZIP-ID",
    );
    let archive = zip_bytes(&[
        ("case/one.dcm", &image_bytes(&spec), ZipMethod::Deflate),
        ("case/notes.pdf", b"%PDF-1.4", ZipMethod::Stored),
    ]);
    root.write("secret_download.zip", &archive);
    let mut session = common::mcp::Session::start(root.path());
    session.initialize();
    let result = session.call_tool(
        "doctor",
        json!({"directory": "secret_download.zip", "lang": "en"}),
    );
    assert!(result.get("isError").is_none(), "{result:?}");
    let raw = result.to_string() + &session.last_raw;
    for secret in [
        "SECRET^MCPZIP",
        "SECRET-MCPZIP-ID",
        "secret_download",
        "case/one",
    ] {
        assert!(!raw.contains(secret), "MCP doctor leaked {secret:?}: {raw}");
    }
    let payload = common::mcp::content_json(&result);
    assert_eq!(payload["input"]["kind"], "zip");
    assert_eq!(payload["studies"].as_array().unwrap().len(), 1);
    assert_eq!(payload["non_dicom"][0]["category"], "PDF document");
    session.finish();
}
