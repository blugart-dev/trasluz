//! Reports that said something false about blank images, and two labels that
//! could be misread.

mod common;

use common::cli::{dir_arg, was_done};
use common::doctor::*;
use common::*;
use serde_json::Value;

const LANGUAGES: [&str; 6] = ["en", "es", "fr", "de", "pt", "it"];

fn slice(series: &str, z: usize, pixels: Vec<i32>) -> Vec<u8> {
    let mut spec = ImageSpec::new(series, 4, 4, pixels);
    spec.ipp = [0.0, 0.0, z as f64];
    spec.instance_number = z as i32 + 1;
    tag_study_and_identity(&mut spec, "1.2.3.950", "ORIGINAL\\PRIMARY", "A^B", "ID");
    image_bytes(&spec)
}

/// `blank` flat slices, and `cut` truncated ones in a series of their own.
fn copy(blank: usize, cut: usize) -> TempDir {
    let dir = TempDir::new("doctor-review9");
    for z in 0..blank {
        dir.write(&format!("IM{z:03}"), &slice("1.2.3.950.1", z, vec![7; 16]));
    }
    for z in 0..cut {
        let bytes = slice("1.2.3.950.2", z, (0..16).collect());
        dir.write(&format!("X{z:03}"), &bytes[..bytes.len() - 12]);
    }
    dir
}

fn report(dir: &TempDir, lang: &str) -> (Value, String) {
    let out = TempDir::new("doctor-review9-out");
    let page = out.path().join("r.html");
    let args = ["doctor", &dir_arg(dir.path()), "--lang", lang, "--out"];
    let mut args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    args.push(dir_arg(&page));
    let output = common::cli::trasluz(&args);
    assert!(was_done(&output), "{output:?}");
    (
        serde_json::from_slice(&output.stdout).unwrap(),
        std::fs::read_to_string(page).unwrap(),
    )
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

#[test]
fn blank_images_that_open_are_not_said_not_to_open() {
    let blank = copy(30, 0);
    let cut = copy(0, 3);
    for lang in LANGUAGES {
        let (json, html) = report(&blank, lang);
        let (closed, _) = report(&cut, lang);
        let study = &json["studies"][0];
        let series = &study["series"][0];
        let nothing = &closed["studies"][0];
        let html = html.replace("&#39;", "'");
        assert_eq!(json["verdict_code"], "unusable", "{lang}");
        assert_eq!(series["role_code"], "blank", "{lang}");
        assert_eq!(series["usable"], false, "{lang}");
        assert!(text(&json["verdict"]).contains("30"), "{lang}: {json}");
        // Nothing of what is said when no image opens.
        for (said, not_true) in [
            (&json["verdict"], &closed["verdict"]),
            (&study["usable_reason"], &nothing["usable_reason"]),
            (&series["role"], &nothing["series"][0]["role"]),
        ] {
            assert_ne!(said, not_true, "{lang}");
            assert!(!html.contains(text(not_true)), "{lang}: {not_true}");
        }
        // Neither how to see images with nothing in them, nor whether they
        // are intact.
        assert_eq!(json["how_to_view"].as_array().unwrap().len(), 0, "{lang}");
        let integrity = text(&json["disclaimers"]["integrity"]);
        assert!(!html.contains(integrity), "{lang}");
        assert!(asks_for_another_copy(&json), "{lang}");
    }
}

#[test]
fn the_verdict_on_blank_images_says_how_many_open() {
    for (blank, cut, lang, verdict, study) in [
        (
            30,
            0,
            "es",
            "Se abren las 30 imágenes del estudio, pero están vacías.",
            "Las imágenes de este estudio que se abren están vacías.",
        ),
        (
            1,
            0,
            "es",
            "Se abre la única imagen del estudio, pero está vacía.",
            "La única imagen de este estudio que se abre está vacía.",
        ),
        (
            30,
            3,
            "en",
            "30 of 33 images of the study open, but are blank.",
            "The images of this study that open are blank.",
        ),
        (
            1,
            3,
            "en",
            "1 of 4 images of the study opens, but is blank.",
            "The only image of this study that opens is blank.",
        ),
        (
            0,
            3,
            "en",
            "No image of the study can be opened.",
            "No image of this study can be opened.",
        ),
    ] {
        let (json, _) = report(&copy(blank, cut), lang);
        assert_eq!(json["verdict"], verdict);
        assert_eq!(json["studies"][0]["usable_reason"], study);
        assert_eq!(json["verdict_code"], "unusable");
    }
}

#[test]
fn a_blank_series_next_to_a_good_one_is_called_blank() {
    let dir = copy(4, 0);
    for z in 0..4 {
        let pixels = (0..16).map(|p| p * 9 + z as i32).collect();
        dir.write(&format!("G{z}"), &slice("1.2.3.950.3", z, pixels));
    }
    let (json, _) = report(&dir, "en");
    assert_eq!(json["verdict_code"], "problem");
    let series = json["studies"][0]["series"].as_array().unwrap();
    let roles: Vec<&str> = series.iter().map(|s| text(&s["role"])).collect();
    assert_eq!(roles, ["3D volume", "Blank"]);
    assert!(!json["how_to_view"].as_array().unwrap().is_empty());
}

#[test]
fn a_file_of_zeros_is_not_called_deleted() {
    let dir = copy(1, 0);
    dir.write("IM001", &[0; 700]);
    for (lang, name) in [
        ("en", "blank file"),
        ("es", "archivo en blanco"),
        ("fr", "fichier vierge"),
        ("de", "mit Nullen gefüllte Datei"),
        ("pt", "arquivo em branco"),
        ("it", "file azzerato"),
    ] {
        let (json, _) = report(&dir, lang);
        assert_eq!(json["non_dicom"][0]["category"], name);
    }
}

#[test]
fn files_inside_a_zip_are_not_called_zip_files() {
    let bytes = slice("1.2.3.950.1", 0, (0..16).collect());
    let dir = TempDir::new("doctor-review9-zip");
    let zip = zip_bytes(&[
        ("IM000", &bytes, ZipMethod::Stored),
        ("../outside", &bytes, ZipMethod::Stored),
    ]);
    dir.write("copy.zip", &zip);
    let out = dir.path().join("r.html");
    let args = ["doctor", &dir_arg(&dir.path().join("copy.zip"))].map(str::to_string);
    let args: Vec<String> = args
        .into_iter()
        .chain(["--lang", "en", "--out"].map(str::to_string))
        .chain([dir_arg(&out)])
        .collect();
    assert!(common::cli::trasluz(&args).status.success());
    let html = std::fs::read_to_string(out).unwrap();
    assert!(html.contains("Files in the ZIP not opened:"));
    assert!(!html.contains("ZIP files not opened"));
}
