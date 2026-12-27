//! The same check told in every language: nothing missing, nothing leaked,
//! nothing left in English.

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use common::cli::{dir_arg, was_done};
use common::doctor::*;
use common::*;
use serde_json::Value;

const LANGUAGES: [&str; 6] = ["en", "es", "fr", "de", "pt", "it"];
const SECRETS: [&str; 5] = [
    "SECRET^NAME",
    "SECRET-ID",
    "ACC-SECRET",
    "alert(1)",
    "SECRET-FILE",
];

fn trasluz(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_trasluz"))
        .args(args)
        .env("TRASLUZ_NO_BROWSER", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("messages are UTF-8")
}

/// A copy with as many different findings as possible.
fn bad_copy() -> TempDir {
    let dir = TempDir::new("languages");
    let image = |uid: &str, study: &str, slice: usize, number: usize| {
        let pixels = (0..16).map(|p| p * 10 + slice as i32).collect();
        let mut spec = ImageSpec::new(uid, 4, 4, pixels);
        spec.ipp = [0.0, 0.0, slice as f64];
        spec.instance_number = number as i32;
        tag_study_and_identity(
            &mut spec,
            study,
            "ORIGINAL\\PRIMARY",
            "SECRET^NAME",
            "SECRET-ID",
        );
        add_text(
            &mut spec,
            TAG_SERIES_DESCRIPTION,
            "LO",
            "<script>alert(1)</script>",
        );
        spec
    };
    // A series with a hole, a truncated image and a blank one.
    for slice in [0usize, 1, 2, 5, 6, 7] {
        let mut spec = image("1.2.3.900.1", "1.2.3.900", slice, slice + 1);
        if slice == 6 {
            spec.samples = vec![7; 16];
        }
        let mut bytes = image_bytes(&spec);
        if slice == 7 {
            bytes.truncate(bytes.len() - 9);
        }
        dir.write(&format!("A/SECRET-FILE{slice}"), &bytes);
    }
    // A single image of someone else, in another study.
    let mut other = image("1.2.3.901.1", "1.2.3.901", 0, 1);
    other
        .extra_elements
        .retain(|element| element[..4] != [0x10, 0, 0x10, 0] && element[..4] != [0x10, 0, 0x20, 0]);
    add_text(&mut other, TAG_PATIENT_NAME, "PN", "OTHER^PERSON");
    add_text(&mut other, TAG_PATIENT_ID, "LO", "77");
    dir.write("B/SECRET-FILE9", &image_bytes(&other));
    dir.write("A/SECRET-FILE8", b"");
    dir.write("manual.pdf", b"%PDF-1.4");
    dir.write(
        "DICOMDIR",
        &dicomdir_bytes(&[("A\\SECRET-FILE0", "IMAGE"), ("A\\GONE", "IMAGE")]),
    );
    dir
}

fn check(path: &Path, lang: &str) -> (Value, String) {
    let out = TempDir::new("languages-out");
    let html = out.path().join("report.html");
    let (path, report) = (dir_arg(path), dir_arg(&html));
    let output = trasluz(&["doctor", &path, "--lang", lang, "--out", &report]);
    assert!(was_done(&output), "{lang}: {}", stderr(&output));
    (
        serde_json::from_slice(&output.stdout).unwrap(),
        std::fs::read_to_string(html).unwrap(),
    )
}

/// Tags in order, without attributes or text.
fn structure(html: &str) -> Vec<&str> {
    html.split('<')
        .skip(1)
        .map(|part| part.split([' ', '>']).next().unwrap_or(""))
        .collect()
}

/// Message by code, for every finding of the report.
fn messages(json: &Value) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let mut add = |list: &Value| {
        for issue in list.as_array().into_iter().flatten() {
            let text = |key: &str| issue[key].as_str().unwrap().to_string();
            found.insert(text("code"), text("message"));
        }
    };
    add(&json["issues"]);
    for study in json["studies"].as_array().into_iter().flatten() {
        add(&study["issues"]);
        for series in study["series"].as_array().into_iter().flatten() {
            add(&series["issues"]);
        }
    }
    found
}

/// The JSON with every text for people replaced: codes, numbers and keys.
fn skeleton(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(skeleton).collect()),
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| {
                let is_code = key == "code"
                    || key == "severity"
                    || key.ends_with("_code")
                    || matches!(key.as_str(), "tool" | "series_id" | "study_id");
                let value = match value {
                    Value::String(_) if !is_code => Value::Null,
                    other => skeleton(other),
                };
                (key.clone(), value)
            })
            .collect(),
        Value::String(_) => Value::Null,
        other => other.clone(),
    }
}

#[test]
fn every_language_tells_the_same_and_leaks_nothing() {
    let copy = bad_copy();
    let (english, english_html) = check(copy.path(), "en");
    let found = messages(&english);
    assert!(found.len() >= 6, "a poor example: {found:?}");
    let mut requests = Vec::new();
    for lang in LANGUAGES {
        let (json, html) = check(copy.path(), lang);
        assert_eq!(json["language"], lang);
        assert!(
            html.contains(&format!("<html lang=\"{lang}\">")),
            "{lang}: {html}"
        );
        assert_eq!(structure(&html), structure(&english_html), "{lang}");
        assert_eq!(skeleton(&json), skeleton(&english), "{lang}");
        let text = json.to_string();
        for secret in SECRETS {
            assert!(!text.contains(secret), "{lang}: {secret} in the JSON");
            assert!(!html.contains(secret), "{lang}: {secret} in the page");
        }
        for page in [&text, &html] {
            assert!(!page.contains("http://") && !page.contains("https://"));
            // Nothing left to fill in.
            assert!(!page.contains("{n}"), "{lang}");
        }
        let (body, _script) = html.split_once("<script").expect("the copy button works");
        assert!(!body.contains("{}"), "{lang}");
        assert!(html.contains("default-src 'none'"), "{lang}");
        if lang != "en" {
            for (code, message) in messages(&json) {
                assert_ne!(message, found[&code], "{lang}: {code} is in English");
            }
        }
        requests.push(json["request_text"].as_str().unwrap().to_string());
    }
    requests.sort();
    requests.dedup();
    assert_eq!(requests.len(), LANGUAGES.len());
}

#[test]
fn free_text_is_escaped_in_every_language() {
    let copy = bad_copy();
    let out = TempDir::new("languages-free");
    for lang in LANGUAGES {
        let html = out.path().join(format!("{lang}.html"));
        let output = trasluz(&[
            "doctor",
            &dir_arg(copy.path()),
            "--lang",
            lang,
            "--show-free-text",
            "--out",
            &dir_arg(&html),
        ]);
        assert!(was_done(&output), "{}", stderr(&output));
        let html = std::fs::read_to_string(html).unwrap();
        assert!(!html.contains("<script>alert"), "{lang}");
        assert!(html.contains("&lt;script&gt;alert(1)"), "{lang}");
        // The patient is not shown even so.
        assert!(!html.contains("SECRET^NAME"), "{lang}");
    }
}

#[test]
fn the_name_and_the_caveat_are_always_in_sight() {
    let copy = bad_copy();
    for (lang, tagline, caveat) in [
        ("en", "check your medical images", "Not a medical device"),
        (
            "es",
            "compruebe sus imágenes médicas",
            "No es un dispositivo médico",
        ),
        (
            "fr",
            "vérifiez vos images médicales",
            "Ce n'est pas un dispositif médical",
        ),
        (
            "de",
            "prüfen Sie Ihre medizinischen Bilder",
            "Kein Medizinprodukt",
        ),
        (
            "pt",
            "confira suas imagens médicas",
            "Não é um dispositivo médico",
        ),
        (
            "it",
            "controlli le sue immagini mediche",
            "Non è un dispositivo medico",
        ),
    ] {
        let help = trasluz(&["help", "--lang", lang]);
        let help = String::from_utf8(help.stdout).unwrap();
        let first = help.lines().next().unwrap();
        let hand = stderr(&trasluz(&["--lang", lang]));
        for text in [first, &hand] {
            assert!(text.contains(tagline), "{lang}: {text}");
            assert!(text.contains(caveat), "{lang}: {text}");
        }
        for command in [
            "series",
            "slice",
            "mip",
            "probe",
            "pet-volume",
            "nifti",
            "tags",
            "doctor",
            "mcp",
            "--window",
            "--voxel",
            "--lang",
        ] {
            assert!(help.contains(command), "{lang}: {command} in {help}");
        }
        let (_, html) = check(copy.path(), lang);
        let html = html.replace("&#39;", "'");
        assert!(html.contains(tagline), "{lang}");
        assert_eq!(html.matches(caveat).count(), 1, "{lang}");
    }
}

#[test]
fn numbers_follow_the_language() {
    let dir = TempDir::new("languages-numbers");
    for slice in 0..3usize {
        let pixels = (0..16).map(|p| p * 10 + slice as i32).collect();
        let mut spec = ImageSpec::new("1.2.3.910.1", 4, 4, pixels);
        spec.ipp = [0.0, 0.0, slice as f64 * 3.5];
        tag_study_and_identity(&mut spec, "1.2.3.910", "ORIGINAL\\PRIMARY", "A^B", "ID");
        dir.write(&format!("IM{slice}"), &image_bytes(&spec));
    }
    for (lang, spacing, all) in [
        ("en", "every 3.5 mm", "100%"),
        ("es", "cada 3,5 mm", "100\u{a0}%"),
        ("fr", "tous les 3,5 mm", "100\u{a0}%"),
        ("de", "alle 3,5 mm", "100\u{a0}%"),
        ("pt", "a cada 3,5 mm", "100%"),
        ("it", "ogni 3,5 mm", "100%"),
    ] {
        let (json, _) = check(dir.path(), lang);
        let impact = json["studies"][0]["series"][0]["three_d_impact"]
            .as_str()
            .unwrap();
        assert!(impact.contains(spacing), "{lang}: {impact}");
        let out = TempDir::new("languages-progress");
        let said = stderr(&trasluz(&[
            "doctor",
            &dir_arg(dir.path()),
            "--lang",
            lang,
            "--out",
            &dir_arg(&out.path().join("r.html")),
        ]));
        assert!(said.contains(all), "{lang}: {said}");
    }
}

#[test]
fn mistakes_are_explained_in_every_language() {
    let dir = bad_copy();
    let folder = dir_arg(&dir.path().join("A"));
    let series = ["--series", "1.2.3.900.1"];
    let slice = |extra: &[&'static str]| -> Vec<String> {
        ["slice", folder.as_str()]
            .into_iter()
            .chain(extra.iter().copied())
            .map(str::to_string)
            .collect()
    };
    let text = |args: &[&str]| -> Vec<String> { args.iter().map(|s| s.to_string()).collect() };
    let cases: Vec<Vec<String>> = vec![
        text(&["bogus"]),
        text(&["series"]),
        text(&["series", "C:\\no\\existe"]),
        text(&["doctor"]),
        text(&["doctor", ".", "--nada"]),
        text(&["doctor", ".", "--out"]),
        text(&["doctor", "C:\\no\\existe"]),
        slice(&[]),
        slice(&["--series"]),
        slice(&["--series", "1", "--series", "2"]),
        slice(&["--series", "1", "--plane", "x", "--index", "0"]),
        slice(&["--series", "1", "--plane", "axial", "--index", "x"]),
        slice(&[
            "--series", "9.9", "--plane", "axial", "--index", "0", "--window", "1,1", "--out", "x",
        ]),
        slice(&["--series", "1", "suelto"]),
        text(&["probe", &folder, series[0], series[1], "--voxel", "1,2"]),
        text(&["pet-volume", &folder, series[0], series[1]]),
        text(&[
            "pet-volume",
            &folder,
            series[0],
            series[1],
            "--point",
            "1,2",
            "--radius",
            "5",
        ]),
        text(&[
            "pet-volume",
            &folder,
            series[0],
            series[1],
            "--voxel",
            "0,0,0",
            "--radius",
            "0",
        ]),
        text(&[
            "pet-volume",
            &folder,
            series[0],
            series[1],
            "--voxel",
            "0,0,0",
            "--radius",
            "5",
            "--suv",
            "1",
            "--percent",
            "1",
        ]),
        text(&["mcp", &folder, "--max-size", "0"]),
        text(&["mcp", &folder, "--bogus"]),
    ];
    for args in &cases {
        let mut said = Vec::new();
        for lang in LANGUAGES {
            let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
            args.extend(["--lang", lang]);
            let output = trasluz(&args);
            assert!(!output.status.success(), "{args:?}");
            assert!(output.stdout.is_empty(), "{args:?}");
            let message = stderr(&output);
            assert!(!message.trim().is_empty(), "{args:?}");
            assert!(!message.contains("error:"), "{args:?}: {message}");
            said.push(message);
        }
        let all = said.len();
        said.sort();
        said.dedup();
        assert_eq!(said.len(), all, "{args:?}: {said:#?}");
    }
}

#[test]
fn the_language_may_be_given_anywhere_and_is_checked() {
    let folder = TempDir::new("languages-place");
    let folder = dir_arg(folder.path());
    for args in [
        &["--lang", "de", "series", &folder][..],
        &["series", &folder, "--lang=de"],
        &["series", "--language", "DE_at.UTF-8", &folder],
    ] {
        let output = trasluz(args);
        assert!(was_done(&output), "{args:?}: {}", stderr(&output));
        // Data for programs does not change with the language.
        let json: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(json["series"].is_array());
    }
    for args in [
        &["help", "--lang", "xx"][..],
        &["help", "--lang"],
        &["help", "--lang", "es", "--lang", "en"],
    ] {
        let output = trasluz(args);
        assert!(!output.status.success(), "{args:?}");
        assert!(stderr(&output).contains("--lang"), "{args:?}");
    }
    let output = trasluz(&["help", "--lang", "xx"]);
    for lang in LANGUAGES {
        assert!(stderr(&output).contains(lang), "{}", stderr(&output));
    }
}

#[cfg(not(windows))]
#[test]
fn the_language_of_the_system_is_used() {
    for (all, messages, lang, expected) in [
        ("fr_CA.UTF-8", "de_DE", "es_ES", "médicales"),
        ("", "de_DE.UTF-8", "es_ES", "medizinischen"),
        ("", "", "pt_BR.UTF-8", "suas imagens"),
        ("", "", "it", "immagini"),
        ("", "", "es_ES@euro", "imágenes"),
        ("", "", "ja_JP.UTF-8", "your medical images"),
        ("C", "", "es_ES", "your medical images"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_trasluz"))
            .arg("help")
            .env("LC_ALL", all)
            .env("LC_MESSAGES", messages)
            .env("LANG", lang)
            .output()
            .unwrap();
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(help.contains(expected), "{all} {messages} {lang}: {help}");
    }
}
