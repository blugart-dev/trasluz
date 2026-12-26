//! A folder without studies: said simply, with what to give instead, and
//! without a report that has nobody's images. And a report that does not offer
//! the same button twice.

mod common;

use common::cli::was_done;
use std::path::Path;
use std::process::{Command, Stdio};

use common::doctor::*;
use common::viewer::*;
use common::*;
use trasluz::doctor::Language;

/// What the program says and what it leaves in the folder of the user.
fn run(folder: &Path, args: &[&str]) -> (String, String, usize) {
    let home = TempDir::new("nothing-home");
    let output = Command::new(env!("CARGO_BIN_EXE_trasluz"))
        .args(args)
        .arg(folder)
        .env("TRASLUZ_NO_BROWSER", "address")
        .env("LOCALAPPDATA", home.path())
        .env("XDG_DATA_HOME", home.path())
        .env("HOME", home.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(was_done(&output));
    let files = std::fs::read_dir(home.path()).unwrap().count();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (text(output.stderr), text(output.stdout), files)
}

fn photos() -> TempDir {
    let dir = TempDir::new("nothing-photos");
    dir.write("playa.jpg", b"\xFF\xD8\xFF\xE0photo");
    dir.write("lista.txt", b"pan, leche");
    dir
}

#[test]
fn a_folder_without_studies_says_what_to_give_instead() {
    let dir = photos();
    for (lang, nothing, instead) in [
        ("en", "No studies here", "ZIP"),
        (
            "es",
            "No hay estudios aquí",
            "el disco o el ZIP que le dieron",
        ),
        ("fr", "Aucun examen ici", "ZIP"),
        ("de", "Hier sind keine", "ZIP"),
        ("pt", "Não há exames aqui", "ZIP"),
        ("it", "Qui non ci sono", "ZIP"),
    ] {
        let lang_arg = format!("--lang={lang}");
        let (said, _, files) = run(dir.path(), &[&lang_arg]);
        assert!(said.contains(nothing), "{lang}: {said}");
        let after = said.split_once(nothing).unwrap().1;
        assert!(after.contains(instead), "{lang}: {said}");
        assert!(after.contains("DICOMDIR"), "{lang}: {said}");
        // Nothing was saved, and there is no patient.
        assert_eq!(files, 0, "{lang}: {said}");
        assert!(!said.contains(".html"), "{lang}: {said}");
        assert!(!said.contains("http"), "{lang}: {said}");
        assert!(after.trim().lines().count() <= 3, "{lang}: {said}");
    }
}

#[test]
fn the_command_does_not_save_it_either_unless_asked() {
    let dir = photos();
    let (said, data, files) = run(dir.path(), &["--lang=es", "doctor"]);
    assert!(!said.contains("Informe guardado"), "{said}");
    assert!(!said.contains("Contiene imágenes"), "{said}");
    assert_eq!(files, 0);
    let json: serde_json::Value = serde_json::from_str(&data).unwrap();
    assert_eq!(json["verdict_code"], "no_studies");
    let advice = json["what_to_do"].as_array().unwrap();
    assert_eq!(advice.len(), 1, "{advice:?}");
    assert!(advice[0].as_str().unwrap().contains("DICOMDIR"));

    let out = TempDir::new("nothing-out");
    let path = out.path().join("informe.html");
    let options = trasluz::doctor::DoctorOptions::new(Language::Es, false);
    let report = trasluz::doctor::diagnose_path(dir.path(), &options).unwrap();
    let html = trasluz::doctor::render_html_report(&report);
    assert!(html.contains("DICOMDIR"), "{html}");
    let command = format!("--out={}", path.display());
    let home = Command::new(env!("CARGO_BIN_EXE_trasluz"))
        .args(["--lang=es", "doctor"])
        .arg(dir.path())
        .arg(command)
        .output()
        .unwrap();
    assert_eq!(home.status.code(), Some(5));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), html);
}

/// What is inside already says what to give.
#[test]
fn a_zip_inside_is_the_only_advice() {
    let dir = photos();
    let inside = image_bytes(&image("1", 0));
    let zip = zip_bytes(&[("IM0", &inside, ZipMethod::Stored)]);
    dir.write("estudio.zip", &zip);
    let (said, _, files) = run(dir.path(), &["--lang=es"]);
    assert!(said.contains("Arrastre ese ZIP"), "{said}");
    assert!(!said.contains("DICOMDIR"), "{said}");
    assert_eq!(files, 0);
}

#[test]
fn the_report_offers_the_images_once() {
    for (slices, sections) in [(1, 0), (3, 1)] {
        let dir = TempDir::new("nothing-button");
        for slice in 0..slices {
            dir.write(&format!("IM{slice}"), &image_bytes(&image("1", slice)));
        }
        let open = Open::new(dir.path(), Language::Es);
        let live = open.get("report").text();
        assert_eq!(live.matches("class=\"button\"").count(), 1, "{live}");
        // How to work in 3D is still there; an empty section is not.
        let found = live.matches("Cómo ver las imágenes").count();
        assert_eq!(found, sections, "{slices}");
    }
}
