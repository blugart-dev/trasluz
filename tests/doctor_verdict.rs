mod common;

use std::path::Path;

use common::cli::{dir_arg, voxel};
use common::doctor::*;
use common::*;
use serde_json::Value;

fn s(value: &str) -> String {
    value.to_string()
}

fn ct_chest_spec(uid: &str, study: &str, z: f64) -> ImageSpec {
    let mut spec = ImageSpec::new(uid, 4, 4, vec![10; 16]);
    spec.modality = "CT".to_string();
    spec.ipp = [0.0, 0.0, z];
    tag_study_and_identity(
        &mut spec,
        study,
        "ORIGINAL\\PRIMARY\\AXIAL",
        "DOE^JOHN",
        "SECRET-ID",
    );
    add_text(&mut spec, (0x0018, 0x0015), "CS", "CHEST");
    spec
}

fn run_doctor(path: &Path, extra: &[&str]) -> (Value, String, String) {
    let report = path.with_extension("report.html");
    let mut args = vec![s("doctor"), dir_arg(path)];
    args.extend(extra.iter().map(|arg| s(arg)));
    args.push(s("--out"));
    args.push(dir_arg(&report));
    let output = voxel(&args);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let json: Value = serde_json::from_str(&stdout).expect("doctor JSON");
    let html = std::fs::read_to_string(&report).unwrap_or_default();
    (json, html, stdout)
}

#[test]
fn doctor_one_bad_file_is_usable_with_problems_spanish_phone_report() {
    let dir = TempDir::new("doctor-verdict-es");
    for k in 0..2usize {
        dir.write(
            &format!("good_{k}.dcm"),
            &image_bytes(&ct_chest_spec("1.2.3.100.1", "1.2.3.100", k as f64)),
        );
    }
    let mut truncated = image_bytes(&ct_chest_spec("1.2.3.100.1", "1.2.3.100", 2.0));
    truncated.truncate(truncated.len() - 12);
    dir.write("bad.dcm", &truncated);
    dir.write("viewer.exe", b"MZ\x90\x00viewer");
    dir.write("manual.pdf", b"%PDF-1.4");
    dir.write("photo.jpg", b"\xFF\xD8\xFF\xE0jpeg");
    dir.write("notes.txt", b"ignored text");

    let (json, html, stdout) = run_doctor(dir.path(), &[]);
    let json_text = stdout.to_lowercase();
    let html_lower = html.to_lowercase();
    let verdict = json["verdict"].as_str().expect("verdict sentence");
    assert!(
        verdict.to_lowercase().contains("se puede usar"),
        "verdict: {verdict}"
    );
    assert!(
        json["summary"]["status"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("se puede usar"),
        "status: {}",
        json["summary"]["status"]
    );
    let series = json["studies"][0]["series"].as_array().unwrap();
    assert_eq!(series.len(), 1, "{series:?}");
    assert_eq!(series[0]["usable"], true, "{:?}", series[0]);
    assert_eq!(series[0]["image_count"], 3, "{:?}", series[0]);
    assert_eq!(series[0]["readable_image_count"], 2, "{:?}", series[0]);
    assert_eq!(series[0]["plain_name"], "TAC de tórax", "{:?}", series[0]);
    assert_eq!(series[0]["three_d_affected"], true, "{:?}", series[0]);
    assert!(
        series[0]["usable_reason"]
            .as_str()
            .unwrap_or("")
            .contains("2 de 3"),
        "usable_reason: {}",
        series[0]["usable_reason"]
    );
    assert!(
        series[0]["usable_reason"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("3d"),
        "usable_reason: {}",
        series[0]["usable_reason"]
    );
    for forbidden in [
        "viewer_executable",
        "\"pdf\"",
        "primary_volume",
        "\"kind\":\"folder\"",
        "\"status\":\"unusable\"",
        "\"role\":\"unusable\"",
    ] {
        assert!(
            !json_text.contains(forbidden),
            "Spanish JSON exposed internal/English value {forbidden}: {stdout}"
        );
    }
    for forbidden in [
        "viewer_executable",
        "primary_volume",
        "missing_slices",
        ">0<",
        "> 0 ",
    ] {
        assert!(
            !html_lower.contains(forbidden),
            "Spanish HTML exposed {forbidden}"
        );
    }
    assert!(html.contains("lang=\"es\""));
    let topline = html
        .find("No es un dispositivo médico")
        .expect("top line disclaimer");
    let verdict_at = html.find(verdict).expect("verdict in HTML");
    let wrong_at = html.find("Qué está mal").expect("what is wrong section");
    let todo_at = html.find("Qué hacer").expect("what to do section");
    let inside_at = html.find("Qué hay dentro").expect("what is inside section");
    let tech_at = html
        .find("Detalles técnicos")
        .expect("technical details section");
    let footer_at = html.rfind("No es un dispositivo médico").unwrap();
    assert!(topline < verdict_at, "top line must precede verdict");
    assert!(verdict_at < wrong_at, "verdict must precede what is wrong");
    assert!(wrong_at < todo_at, "what is wrong must precede what to do");
    assert!(
        todo_at < inside_at,
        "what to do must precede what is inside"
    );
    assert!(
        inside_at < tech_at,
        "series cards must precede technical details"
    );
    assert!(
        tech_at < footer_at,
        "disclaimers must follow technical details"
    );
    assert!(html.contains("TAC de tórax"), "plain series name missing");
    assert!(html.contains("data:image/png;base64,"), "thumbnail missing");
    assert!(
        html.contains("<details"),
        "technical details must be collapsed"
    );
    assert!(html.contains("Copiar solicitud"), "copy button missing");
    assert!(html.contains("<textarea"), "request textarea missing");
    assert!(html.contains("copy-request"), "copy button hook missing");
    assert!(
        html.contains("2 de 3"),
        "open image count missing from HTML"
    );
    assert!(
        html.contains("texto grabado"),
        "burned-in-text warning missing"
    );
    assert!(!html_lower.contains("viewer_executable"));
    assert!(!html_lower.contains("folder"));
}

#[test]
fn doctor_english_clean_series_has_plain_name_and_no_empty_sections() {
    let dir = TempDir::new("doctor-verdict-en");
    for k in 0..2usize {
        dir.write(
            &format!("good_{k}.dcm"),
            &image_bytes(&ct_chest_spec("1.2.3.110.1", "1.2.3.110", k as f64)),
        );
    }
    let (json, html, stdout) = run_doctor(dir.path(), &["--lang", "en"]);
    let text = stdout.to_lowercase();
    for forbidden in [
        "viewer_executable",
        "\"pdf\"",
        "primary_volume",
        "usable_with_problems",
        "archivo",
        "carpeta",
        "\"kind\":\"carpeta\"",
    ] {
        assert!(
            !text.contains(forbidden),
            "English JSON exposed {forbidden}: {stdout}"
        );
    }
    assert!(
        json["verdict"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("complete as far as can be known")
    );
    let series = &json["studies"][0]["series"][0];
    assert_eq!(series["plain_name"], "CT of the chest");
    assert_eq!(series["usable"], true);
    assert_eq!(series["three_d_affected"], false);
    assert!(!html.contains("Qué está mal"));
    assert!(!html.contains("Qué hacer"));
    assert!(html.contains("What is wrong") || html.contains("No problems were found"));
    assert!(html.contains("What to do"));
    assert!(html.contains("What is inside"));
    assert!(html.contains("Technical details"));
    assert!(!html.contains(">0<") && !html.contains("> 0 "));
    assert!(html.contains("Copy request"));
    assert!(html_lang_is(&html, "en"));
}

fn html_lang_is(html: &str, lang: &str) -> bool {
    html.contains(&format!("<html lang=\"{lang}\">"))
}

#[test]
fn doctor_all_bad_files_is_cannot_be_used_without_empty_sections() {
    let dir = TempDir::new("doctor-verdict-bad");
    let mut bad = image_bytes(&ct_chest_spec("1.2.3.120.1", "1.2.3.120", 0.0));
    bad.truncate(bad.len() - 20);
    dir.write("only.dcm", &bad);
    let (json, html, stdout) = run_doctor(dir.path(), &["--lang", "en"]);
    let verdict = json["verdict"].as_str().expect("verdict");
    assert!(
        verdict.to_lowercase().contains("cannot be used"),
        "{verdict}"
    );
    assert!(
        json["summary"]["status"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("cannot be used")
    );
    assert!(!stdout.to_lowercase().contains("usable_with_problems"));
    assert!(!html.contains(">0<") && !html.contains("> 0 "));
    assert!(html.contains("What is inside"));
    assert!(html.contains("<article class=\"series-card\""));
    // Only PDF/JPEG/viewer content: no series cards and no empty sections.
    let dir2 = TempDir::new("doctor-verdict-nodcm");
    dir2.write("readme.pdf", b"%PDF-1.4");
    let (json2, html2, _) = run_doctor(dir2.path(), &["--lang", "en"]);
    assert!(
        json2["verdict"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("cannot be used")
    );
    assert!(!html2.contains("What is inside"));
    assert!(!html2.contains(">0<") && !html2.contains("> 0 "));
}
