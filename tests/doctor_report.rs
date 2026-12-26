//! What the owner of a copy reads: a healthy one is left in peace, a bad one
//! says what is wrong, and anything else is refused with one clear sentence.

mod common;

use std::path::Path;

use common::cli::{dir_arg, trasluz, was_done};
use common::doctor::*;
use common::*;
use serde_json::Value;

struct Case<'a> {
    study: &'a str,
    series: &'a str,
    image_type: &'a str,
    patient: &'a str,
    id: &'a str,
}

const CASE: Case<'static> = Case {
    study: "1.2.3.500",
    series: "1.2.3.500.1",
    image_type: "ORIGINAL\\PRIMARY\\AXIAL",
    patient: "GARCIA^ANA",
    id: "ID-1",
};

fn spec(case: &Case<'_>, slice: usize) -> ImageSpec {
    let pixels = (0..64).map(|p| p * 10 + slice as i32).collect();
    let mut spec = ImageSpec::new(case.series, 8, 8, pixels);
    spec.modality = "CT".to_string();
    spec.ipp = [0.0, 0.0, slice as f64];
    spec.instance_number = slice as i32 + 1;
    tag_study_and_identity(
        &mut spec,
        case.study,
        case.image_type,
        case.patient,
        case.id,
    );
    spec
}

fn write_series(dir: &TempDir, folder: &str, case: &Case<'_>, slices: impl Iterator<Item = usize>) {
    for slice in slices {
        dir.write(
            &format!("{folder}/IM{slice:04}"),
            &image_bytes(&spec(case, slice)),
        );
    }
}

fn check(path: &Path, lang: &str) -> (Value, String) {
    let out = TempDir::new("doctor-report-out");
    let html_path = out.path().join("report.html");
    let output = trasluz(&[
        "doctor".to_string(),
        dir_arg(path),
        "--lang".to_string(),
        lang.to_string(),
        "--out".to_string(),
        dir_arg(&html_path),
    ]);
    assert!(
        was_done(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json = serde_json::from_slice(&output.stdout).expect("doctor JSON");
    (json, std::fs::read_to_string(html_path).unwrap())
}

fn codes(json: &Value) -> Vec<String> {
    let mut found = Vec::new();
    let mut add = |issues: &Value| {
        for issue in issues.as_array().unwrap() {
            found.push(issue["code"].as_str().unwrap().to_string());
        }
    };
    add(&json["issues"]);
    for study in json["studies"].as_array().unwrap() {
        add(&study["issues"]);
        for series in study["series"].as_array().unwrap() {
            add(&series["issues"]);
        }
    }
    found
}

/// Runs a check that must fail and returns what it says.
fn refusal(path: &Path, lang: &str) -> String {
    let output = trasluz(&[
        "doctor".to_string(),
        dir_arg(path),
        "--lang".to_string(),
        lang.to_string(),
    ]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn a_healthy_disc_with_its_usual_company_asks_for_nothing() {
    let dir = TempDir::new("doctor-healthy");
    write_series(&dir, "DICOM/S1", &CASE, 0..6);
    dir.write("LICENSE", b"You may use this viewer freely.\n");
    dir.write("VIEWER/viewer.exe", b"MZ\x90\x00viewer");
    dir.write("VIEWER/lib/settings", &[0xC3, 0x28, 0xFF, 0x01].repeat(80));
    dir.write("VIEWER/empty.cfg", b"");
    dir.write("__MACOSX/._IM0000", &[0, 5, 0x16, 7, 0, 2, 0, 0]);
    let refs: Vec<String> = (0..6).map(|k| format!("DICOM\\S1\\IM{k:04}")).collect();
    let refs: Vec<(&str, &str)> = refs.iter().map(|r| (r.as_str(), "IMAGE")).collect();
    dir.write("DICOMDIR", &dicomdir_bytes(&refs));

    let (json, html) = check(dir.path(), "es");
    assert_eq!(json["verdict_code"], "ok", "{}", json["issues"]);
    assert_eq!(
        json["verdict"],
        "No he encontrado problemas. Se abren las 6 imágenes del estudio."
    );
    assert_eq!(json["request_text"], "");
    for absent in ["Qué está mal", "Qué hacer", "<textarea", "otra copia"] {
        assert!(!html.contains(absent), "healthy report contains {absent:?}");
    }
    // This program first; the others, for 3D.
    let mut rest = html.as_str();
    for present in [
        "Cómo ver las imágenes",
        "arrastre esta misma copia a Trasluz",
        "3D Slicer",
        "su propio visor",
    ] {
        let after = rest.split_once(present);
        rest = after.unwrap_or_else(|| panic!("missing {present:?}")).1;
    }
    assert!(!html.contains("MicroDicom"));
    // The disc's own index opens the disc.
    let (by_index, _) = check(&dir.path().join("DICOMDIR"), "es");
    assert_eq!(by_index["verdict"], json["verdict"]);
}

#[test]
fn a_folder_without_studies_says_only_that() {
    for (name, files) in [
        ("empty", vec![]),
        (
            "photos",
            vec![("a.jpg", &b"\xFF\xD8\xFF\xE0"[..]), ("b", b"")],
        ),
    ] {
        let dir = TempDir::new(&format!("doctor-none-{name}"));
        for (file, content) in files {
            dir.write(file, content);
        }
        let (json, html) = check(dir.path(), "es");
        assert_eq!(json["verdict_code"], "no_studies");
        assert_eq!(json["verdict"], "No hay estudios aquí.");
        assert_eq!(json["issues"].as_array().unwrap().len(), 0);
        assert_eq!(json["request_text"], "");
        let body = html.split("<body>").nth(1).unwrap();
        let text: String = body
            .split('<')
            .filter_map(|part| part.split('>').nth(1))
            .collect::<Vec<_>>()
            .join(" ");
        let words: Vec<&str> = text.split_whitespace().collect();
        assert_eq!(
            words.join(" "),
            "Trasluz: compruebe sus imágenes médicas No hay estudios aquí. \
             Arrastre la carpeta, el disco o el ZIP que le dieron en el hospital. \
             Suele llevar dentro una carpeta llamada DICOM o un archivo llamado DICOMDIR. \
             No es un dispositivo médico ni una opinión médica."
        );
    }
}

#[test]
fn a_zip_inside_the_copy_is_pointed_out() {
    let archive = zip_bytes(&[("IM0001", &image_bytes(&spec(&CASE, 0)), ZipMethod::Deflate)]);
    let dir = TempDir::new("doctor-nested");
    dir.write("download.zip", &archive);
    let (json, html) = check(dir.path(), "es");
    assert!(codes(&json).contains(&"nested_zip".to_string()), "{json}");
    assert!(html.contains("Arrastre ese ZIP"));
    assert_eq!(json["request_text"], "");
}

#[test]
fn radiographs_and_reports_are_not_problems() {
    let dir = TempDir::new("doctor-xray");
    let mut xray = spec(&CASE, 0);
    xray.modality = "DX".to_string();
    let removed: Vec<_> = [TAG_IPP, TAG_IOP, TAG_PIXEL_SPACING]
        .into_iter()
        .map(|tag| (tag, Vec::new()))
        .collect();
    dir.write("IM1", &image_bytes_with_tag_replacements(&xray, &removed));
    // A structured report: DICOM, but not an image.
    let picture = [TAG_ROWS, TAG_COLS, TAG_PIXEL_DATA].map(|tag| (tag, Vec::new()));
    let mut report = spec(&CASE, 0);
    report.series_uid = "1.2.3.500.9".to_string();
    report.modality = "SR".to_string();
    dir.write("SR1", &image_bytes_with_tag_replacements(&report, &picture));
    let (json, _) = check(dir.path(), "es");
    assert_eq!(json["verdict_code"], "ok", "{:?}", codes(&json));
    assert_eq!(
        json["verdict"],
        "No he encontrado problemas. Se abre la única imagen del estudio."
    );
    assert_eq!(json["summary"]["series_count"], 1);
    let series = &json["studies"][0]["series"][0];
    assert_eq!(series["usable"], true);
    assert!(series["thumbnail_data_uri"].is_string());
}

#[test]
fn several_studies_are_told_apart() {
    let dir = TempDir::new("doctor-studies");
    for study in 1..=5usize {
        let uid = format!("1.2.3.6{study}");
        let series = format!("{uid}.1");
        let case = Case {
            study: &uid,
            series: &series,
            // Every machine writes names its own way.
            patient: if study == 2 {
                "García^Ana"
            } else {
                "GARCIA^ANA"
            },
            ..CASE
        };
        write_series(&dir, &format!("S{study}"), &case, 0..3);
    }
    let (json, html) = check(dir.path(), "es");
    assert_eq!(json["verdict_code"], "ok", "{:?}", codes(&json));
    assert_eq!(
        json["verdict"],
        "No he encontrado problemas. Se abren las 15 imágenes de los 5 estudios."
    );
    assert!(!html.to_lowercase().contains("este estudio"));
    for study in 1..=5 {
        assert!(html.contains(&format!("Estudio {study}")));
    }
    // Only the first ones are shown open. The others are not empty headings.
    let (open, folded) = html.split_once("Estudio 4").unwrap();
    assert!(open.contains("Estudio 3") && !open.contains("<summary>Ver la serie"));
    assert_eq!(folded.matches("<summary>Ver la serie</summary>").count(), 2);
}

#[test]
fn many_series_stay_readable() {
    let dir = TempDir::new("doctor-many");
    for number in 0..30usize {
        let series = format!("1.2.3.700.{number}");
        let (image_type, slices) = match number {
            0..=4 => ("ORIGINAL\\PRIMARY\\LOCALIZER", 0..2),
            29 => ("ORIGINAL\\PRIMARY\\AXIAL", 0..25),
            _ => ("ORIGINAL\\PRIMARY\\AXIAL", 0..4),
        };
        let case = Case {
            study: "1.2.3.700",
            series: &series,
            image_type,
            ..CASE
        };
        // One slice is missing in most of them.
        let slices = slices.filter(|slice| number == 29 || number <= 4 || *slice != 1);
        write_series(&dir, &format!("S{number:02}"), &case, slices);
    }
    let (json, html) = check(dir.path(), "es");
    let series = json["studies"][0]["series"].as_array().unwrap();
    assert_eq!(series.len(), 30);
    assert_eq!(series[0]["image_count"], 25, "the useful one comes first");
    assert_eq!(series[0]["preferred_for_3d"], true);
    assert_eq!(series[29]["role_code"], "localizer");
    // All of them carry a preview, but only a few are open.
    assert!(series.iter().all(|s| s["thumbnail_data_uri"].is_string()));
    let (open, rest) = html.split_once("<details class=\"rest\">").unwrap();
    assert_eq!(open.matches("<article").count(), 4);
    assert_eq!(rest.matches("<article").count(), 26);
    // The request is one a person would send.
    let request = json["request_text"].as_str().unwrap();
    assert!(request.lines().count() < 25, "{request}");
    assert!(request.contains("24 series"), "{request}");
}

#[test]
fn other_people_in_the_copy_are_a_reason_to_complain() {
    let dir = TempDir::new("doctor-people");
    write_series(&dir, "A", &CASE, 0..3);
    let other = Case {
        study: "1.2.3.501",
        series: "1.2.3.501.1",
        patient: "PEREZ^LUIS",
        id: "ID-2",
        ..CASE
    };
    write_series(&dir, "B", &other, 0..3);
    let (json, html) = check(dir.path(), "es");
    assert_eq!(json["verdict_code"], "problem");
    assert!(codes(&json).contains(&"multiple_patients".to_string()));
    assert!(html.contains("no comparta esta copia"));
    assert!(
        json["request_text"]
            .as_str()
            .unwrap()
            .contains("más de un paciente")
    );
}

#[test]
fn readable_files_that_do_not_form_a_series_are_not_contradicted() {
    let dir = TempDir::new("doctor-unordered");
    for index in 0..4usize {
        let mut image = spec(&CASE, index);
        if index == 3 {
            // Pulled out of line, as in a series mixed by hand.
            image.ipp[0] = 40.0;
            image.spacing = [2.0, 2.0];
        }
        dir.write(&format!("IM{index}"), &image_bytes(&image));
    }
    let (json, html) = check(dir.path(), "es");
    let series = &json["studies"][0]["series"][0];
    assert_eq!(series["usable"], true, "{series}");
    assert_eq!(series["readable_image_count"], 4);
    assert!(html.contains("Los archivos se leen, pero no forman una serie ordenada"));
    assert_eq!(json["verdict_code"], "notice");
    assert_eq!(json["request_text"], "");
}

#[test]
fn a_preview_skips_blank_slices_and_uses_the_window() {
    let dir = TempDir::new("doctor-preview");
    for slice in 0..5usize {
        let mut image = spec(&CASE, slice);
        if slice == 2 {
            image.samples = vec![7; 64];
        }
        dir.write(&format!("IM{slice}"), &image_bytes(&image));
    }
    let (json, _) = check(dir.path(), "es");
    let series = &json["studies"][0]["series"][0];
    assert!(series["thumbnail_data_uri"].is_string(), "{series}");
    assert!(codes(&json).contains(&"blank_images".to_string()));

    // Nothing to show: no picture rather than a black square.
    let dir = TempDir::new("doctor-preview-blank");
    let mut image = spec(&CASE, 0);
    image.samples = vec![7; 64];
    dir.write("IM0", &image_bytes(&image));
    let (json, html) = check(dir.path(), "es");
    assert_eq!(json["verdict_code"], "unusable");
    assert!(json["studies"][0]["series"][0]["thumbnail_data_uri"].is_null());
    assert!(html.contains("Sin vista previa"));
}

#[test]
fn slices_with_rounded_positions_are_not_irregular() {
    let dir = TempDir::new("doctor-jitter");
    for (index, z) in [0.0, 3.27, 6.53, 9.82, 13.08].into_iter().enumerate() {
        let mut image = spec(&CASE, index);
        image.ipp = [0.0, 0.0, z];
        dir.write(&format!("IM{index}"), &image_bytes(&image));
    }
    let (json, _) = check(dir.path(), "es");
    assert_eq!(json["verdict_code"], "ok", "{:?}", codes(&json));
}

#[test]
fn a_zip_that_hides_entries_is_reported() {
    let mut archive = zip_bytes(&[
        ("IM0", &image_bytes(&spec(&CASE, 0)), ZipMethod::Deflate),
        ("IM1", &image_bytes(&spec(&CASE, 1)), ZipMethod::Deflate),
        ("IM2", &image_bytes(&spec(&CASE, 2)), ZipMethod::Deflate),
    ]);
    // The end record claims one entry; the directory holds three.
    let end = archive.len() - 22;
    assert_eq!(&archive[end..end + 4], b"PK\x05\x06");
    archive[end + 8..end + 12].copy_from_slice(&[1, 0, 1, 0]);
    let dir = TempDir::new("doctor-zip-count");
    let path = dir.write("copy.zip", &archive);
    let (json, _) = check(&path, "es");
    assert_eq!(json["summary"]["open_image_count"], 3);
    assert!(codes(&json).contains(&"zip_count_mismatch".to_string()));
}

#[test]
fn wrong_inputs_are_refused_in_plain_words() {
    let archive = zip_bytes(&[("IM0", &image_bytes(&spec(&CASE, 0)), ZipMethod::Deflate)]);
    let dir = TempDir::new("doctor-wrong");
    let image = image_bytes(&spec(&CASE, 0));
    for (name, content, spanish, english) in [
        (
            "cut.zip",
            &archive[..archive.len() / 2],
            "incompleto",
            "incomplete",
        ),
        ("fake.zip", b"<html>login</html>", "no lo es", "not one"),
        (
            "case.rar",
            b"Rar!\x1A\x07\x01\x00",
            "Descomprímalo",
            "Extract",
        ),
        ("one.dcm", &image, "carpeta entera", "whole folder"),
        ("disc.lnk", b"L\x00\x00\x00", "acceso directo", "shortcut"),
        (
            "letter.docx.txt",
            b"hello",
            "no es un estudio",
            "not a study",
        ),
    ] {
        let path = dir.write(name, content);
        for (lang, expected) in [("es", spanish), ("en", english)] {
            let said = refusal(&path, lang);
            assert!(said.contains(expected), "{name}: {said}");
            for jargon in ["Error", "error:", "EOCD", "os error", "I/O", "usage"] {
                assert!(!said.contains(jargon), "{name}: {said}");
            }
        }
    }
    let said = refusal(&dir.path().join("nothing-here"), "es");
    assert!(said.contains("No encuentro esa carpeta"), "{said}");
}
