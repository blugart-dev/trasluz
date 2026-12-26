//! Findings of the tenth review: who is who, and telling the doubt wherever the
//! copy is told about. When in doubt, nobody is put together in silence.

mod common;

use std::path::Path;
use std::process::{Command, Stdio};

use common::cli::dir_arg;
use common::doctor::*;
use common::viewer::Open;
use common::*;
use serde_json::Value;
use trasluz::doctor::Language;

/// Name, number and birth date; empty if the file does not have it.
type Who = (&'static str, &'static str, &'static str);

const LONG: Who = ("Garcia Lopez^Ana", "1", "19800101");
const SHORT: Who = ("Garcia^Ana", "", "");
const LUIS: Who = ("Perez^Luis", "2", "19500505");

fn image(study: &str, series: usize, slice: usize, who: Who) -> Vec<u8> {
    let pixels = (0..64).map(|p| p * 10 + slice as i32).collect();
    let mut spec = ImageSpec::new(&format!("{study}.{series}"), 8, 8, pixels);
    spec.ipp = [0.0, 0.0, slice as f64];
    spec.instance_number = slice as i32 + 1;
    add_text(&mut spec, (0x0008, 0x0005), "CS", "ISO_IR 192");
    add_text(&mut spec, TAG_STUDY_UID, "UI", study);
    let (name, number, birth) = who;
    for (tag, vr, text) in [
        (TAG_PATIENT_NAME, "PN", name),
        (TAG_PATIENT_ID, "LO", number),
        (TAG_PATIENT_BIRTH_DATE, "DA", birth),
    ] {
        if !text.is_empty() {
            add_text(&mut spec, tag, vr, text);
        }
    }
    image_bytes(&spec)
}

/// Series of three images: the number of the study, and whose it is.
fn copy(series: &[(usize, Who)]) -> TempDir {
    let dir = TempDir::new("doctor-review10");
    for (at, (study, who)) in series.iter().enumerate() {
        for slice in 0..3 {
            let study = format!("1.2.3.1{study:03}");
            let bytes = image(&study, at, slice, *who);
            dir.write(&format!("S{at:03}/IM{slice}"), &bytes);
        }
    }
    dir
}

fn cut(dir: &TempDir, file: &str) {
    let bytes = std::fs::read(dir.path().join(file)).unwrap();
    dir.write(file, &bytes[..bytes.len() - 20]);
}

fn labels(json: &Value) -> Vec<&str> {
    let patients = json["patients"].as_array().into_iter().flatten();
    patients.map(|one| one["label"].as_str().unwrap()).collect()
}

fn english(path: &Path) -> Value {
    doctor_with(path, &["--lang", "en"])
}

/// What the window says of something dropped on the program.
fn console(path: &Path, args: &[&str]) -> String {
    let home = TempDir::new("doctor-review10-home");
    let output = Command::new(env!("CARGO_BIN_EXE_trasluz"))
        .arg(path)
        .args(args)
        .env("TRASLUZ_NO_BROWSER", "1")
        .env("LOCALAPPDATA", home.path())
        .env("XDG_DATA_HOME", home.path())
        .env("HOME", home.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    String::from_utf8(output.stderr).unwrap()
}

/// The page without what is one click away, and without the list of series.
fn in_sight(page: &str) -> String {
    let (_, verdict) = page.split_once("<section id=\"verdict\"").unwrap();
    let (verdict, _) = verdict.split_once("</section>").unwrap();
    verdict.split("<details>").next().unwrap().to_string()
}

// M1: two people are not one without a word.

#[test]
fn a_doubt_between_studies_is_always_told() {
    for (what, first, second) in [
        (
            "anonymous with two numbers",
            ("Anonymous", "P001", "19000101"),
            ("Anonymous", "P002", "19000101"),
        ),
        (
            "one name and birth date, two numbers",
            ("Garcia^Ana", "111", "19800101"),
            ("Garcia^Ana", "222", "19800101"),
        ),
        (
            "only the birth date in common",
            ("Garcia^Ana", "", "19800101"),
            ("", "7", "19800101"),
        ),
        (
            "only a birth date",
            ("", "", "19800101"),
            ("", "", "19800101"),
        ),
        (
            "anonymous, one without a number",
            ("Anonymous", "P001", ""),
            ("ANON", "", "19000101"),
        ),
        ("nothing at all", ("", "", ""), ("", "", "")),
        (
            "names of filling",
            ("Anonymous", "", ""),
            ("Anonymous", "0", ""),
        ),
        (
            "one romanisation, two names",
            ("Wang^Xiao=王^小", "", ""),
            ("Wang^Xiao=王^晓", "", ""),
        ),
    ] {
        let dir = copy(&[(1, first), (2, second)]);
        let json = english(dir.path());
        assert_eq!(json["verdict_code"], "notice", "{what}: {json}");
        assert_eq!(problems(&json), ["notice identity_unclear"], "{what}");
        let labels = labels(&json).join(", ");
        let doubt = labels.contains("may be the same person") || labels.contains("not stated");
        assert!(doubt, "{what}: {labels}");
        assert!(!asks_for_another_copy(&json), "{what}");
        // Wherever the copy is told about.
        let page = Open::new(dir.path(), Language::En).page();
        let said = console(dir.path(), &["--lang", "en"]);
        for text in [&in_sight(&page), &said] {
            assert!(text.contains("the same person") || text.contains("one person"));
        }
    }
}

#[test]
fn names_only_in_other_characters_are_read() {
    let dir = copy(&[(1, ("=王^小", "", "")), (2, ("=李^大", "", ""))]);
    let json = english(dir.path());
    assert_defect(&json, "multiple_patients");
    assert_eq!(labels(&json), ["Patient 1", "Patient 2"]);
    // The same person, with the name also in letters.
    let dir = copy(&[(1, ("Wang^Xiao=王^小", "", "")), (2, ("=王^小", "", ""))]);
    assert_healthy(&english(dir.path()));
}

/// What is not a doubt is not told as one.
#[test]
fn one_person_is_still_one() {
    for (first, second) in [
        (LONG, LONG),
        (LONG, ("GARCÍA LÓPEZ^ANA", "", "19800101")),
        (LONG, ("", "1", "")),
        (LONG, ("Anonymous", "1", "19000101")),
        (("Garcia^Ana", "111", ""), SHORT),
        (("Anonymous", "P001", ""), ("Anonymous", "P001", "19000101")),
    ] {
        let dir = copy(&[(1, first), (2, second)]);
        let json = english(dir.path());
        assert_healthy(&json);
        assert!(json.get("patients").is_none(), "{first:?} {second:?}");
    }
    // One study is of one person: what it does not say is not a doubt.
    let dir = copy(&[
        (1, ("Garcia^Ana", "", "")),
        (1, ("", "7", "")),
        (1, ("", "", "")),
    ]);
    assert_healthy(&english(dir.path()));
}

// M2 and L3: whose the images are goes before anything else.

#[test]
fn a_doubt_is_told_also_next_to_something_worse() {
    let doubt = "may be one person written in two ways";
    let dir = copy(&[(1, LONG), (1, SHORT)]);
    cut(&dir, "S000/IM1");
    let json = english(dir.path());
    assert_eq!(json["verdict_code"], "problem");
    assert!(json.get("patients").is_none(), "{json}");
    let page = Open::new(dir.path(), Language::En).page();
    assert!(in_sight(&page).contains(doubt), "{page}");
    // It is not a defect: it has the colour of a notice.
    let at = page.find(doubt).unwrap();
    let item = page[..at].rfind("<li class=\"").unwrap();
    assert!(page[item..].starts_with("<li class=\"note\""), "{page}");
    // In full screen there is only what is next to each series.
    let (_, notes) = page.split_once("<div id=\"notes\">").unwrap();
    let (notes, _) = notes.split_once("<div id=\"screen\">").unwrap();
    assert_eq!(notes.matches(doubt).count(), 2, "{notes}");
    let said = console(dir.path(), &["--lang", "en"]);
    assert!(said.contains(doubt), "{said}");
    assert!(said.contains("is truncated"), "{said}");
}

/// The other notices are one click away, and counted in the console.
#[test]
fn other_notices_are_not_lost_behind_a_defect() {
    let dir = copy(&[(1, LONG), (1, LONG)]);
    cut(&dir, "S000/IM1");
    let mut odd = file_meta("1.2.840.10008.1.2.4.94");
    let known = std::fs::read(dir.path().join("S001/IM1")).unwrap();
    odd.extend_from_slice(&known[file_meta(TS_EXPLICIT_LE).len()..]);
    dir.write("S001/IM1", &odd);
    let page = Open::new(dir.path(), Language::En).page();
    let (_, verdict) = page.split_once("<section id=\"verdict\"").unwrap();
    let (verdict, _) = verdict.split_once("</section>").unwrap();
    assert!(verdict.contains("it may be fine"), "{verdict}");
    assert!(!in_sight(&page).contains("it may be fine"), "{verdict}");
    let said = console(dir.path(), &["--lang", "en"]);
    assert!(said.contains("more."), "{said}");
    assert!(!said.contains("it may be fine"), "{said}");
}

#[test]
fn images_of_another_person_are_the_first_thing_told() {
    let dir = copy(&[(1, LONG), (1, LUIS)]);
    dir.write("IM900", &[0; 9000]);
    cut(&dir, "S000/IM1");
    let whole = image("1.2.3.1001", 7, 0, LONG);
    dir.write("IM901", &whole[..200]);
    dir.write("IM902", b"");
    let first = "There are images of more than one patient";
    let json = english(dir.path());
    assert_defect(&json, "multiple_patients");
    let page = Open::new(dir.path(), Language::En).page();
    let (_, list) = in_sight(&page)
        .split_once("<li")
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .unwrap();
    assert!(list.split("<li").next().unwrap().contains(first), "{list}");
    let said = console(dir.path(), &["--lang", "en"]);
    let line = said.lines().find(|line| line.starts_with("  - ")).unwrap();
    assert!(line.contains(first), "{said}");
}

// L1 and L2: a doubt is not settled through a third one, and names everybody.

#[test]
fn a_series_without_a_number_does_not_join_two_people() {
    let other: Who = ("Garcia^Ana", "2", "");
    let maybe = "Patient 2 (may be the same person as patient 1)";
    let alone = english(copy(&[(1, LONG), (2, other)]).path());
    assert_eq!(labels(&alone), ["Patient 1", maybe]);
    let json = english(copy(&[(1, LONG), (1, SHORT), (2, other)]).path());
    assert_eq!(labels(&json), ["Patient 1", maybe], "{json}");
    let whose: Vec<_> = json["studies"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|study| study["series"].as_array().unwrap())
        .map(|series| series["patient"].as_u64().unwrap())
        .collect();
    assert_eq!(whose, [1, 1, 2]);
}

#[test]
fn a_doubt_names_everybody_it_may_be() {
    let copy = copy(&[
        (1, ("Garcia^Ana", "1", "")),
        (2, ("Garcia^Ana", "2", "")),
        (3, SHORT),
    ]);
    for (lang, expected) in [
        ("en", "Patient 3 (may be the same person as patient 1 or 2)"),
        (
            "es",
            "Paciente 3 (puede ser la misma persona que el paciente 1 o 2)",
        ),
        (
            "fr",
            "Patient 3 (peut-être la même personne que le patient 1 ou 2)",
        ),
        (
            "de",
            "Patient 3 (vielleicht dieselbe Person wie Patient 1 oder 2)",
        ),
        (
            "pt",
            "Paciente 3 (pode ser a mesma pessoa que o paciente 1 ou 2)",
        ),
        (
            "it",
            "Paziente 3 (forse la stessa persona del paziente 1 o 2)",
        ),
    ] {
        let json = doctor_with(copy.path(), &["--lang", lang]);
        assert_eq!(labels(&json)[2], expected);
    }
}

// L4: with too many people to compare, nobody is said to be another one.

#[test]
fn a_crowd_is_not_told_apart_for_sure() {
    let dir = TempDir::new("doctor-review10-crowd");
    let write = |at: usize, name: &str, number: &str, birth: &str| {
        let study = format!("1.2.3.1{at:03}");
        let mut spec = ImageSpec::new(&format!("{study}.1"), 2, 2, vec![1, 2, 3, 4]);
        add_text(&mut spec, TAG_STUDY_UID, "UI", &study);
        add_text(&mut spec, TAG_PATIENT_NAME, "PN", name);
        add_text(&mut spec, TAG_PATIENT_ID, "LO", number);
        add_text(&mut spec, TAG_PATIENT_BIRTH_DATE, "DA", birth);
        dir.write(&format!("IM{at:03}"), &image_bytes(&spec));
    };
    for at in 0..200 {
        write(at, &format!("Name{at}^X"), &format!("N{at}"), "19700101");
    }
    write(200, LONG.0, LONG.1, LONG.2);
    write(201, LONG.0, LONG.1, "");
    write(202, LONG.0, LONG.1, "");
    let json = english(dir.path());
    let labels = labels(&json);
    // The equal ones are one.
    assert_eq!(labels.len(), 202);
    let doubt = "Patient 202 (may be the same person as another one)";
    assert_eq!(labels[201], doubt);
}

// L5: no command writes the orders of a copy to the console.

const ORDERS: [&str; 2] = [
    "1.2.840\x1b]0;own\x07\x1b[2J.9",
    "1.2.840\u{9b}2J\u{202e}.9",
];

fn order_in(text: &str) -> Option<char> {
    text.chars().find(|c| {
        c.is_control() && !"\r\n".contains(*c)
            || ('\u{202a}'..='\u{202e}').contains(c)
            || ('\u{2066}'..='\u{2069}').contains(c)
    })
}

#[test]
fn no_command_gives_the_orders_of_a_copy_to_the_console() {
    for order in ORDERS {
        let dir = copy(&[(1, LONG)]);
        let known = std::fs::read(dir.path().join("S000/IM1")).unwrap();
        let mut odd = file_meta(order);
        odd.extend_from_slice(&known[file_meta(TS_EXPLICIT_LE).len()..]);
        dir.write("S000/IM1", &odd);
        let flat = dir_arg(&dir.path().join("S000"));
        let out = dir_arg(&dir.path().join("out.png"));
        let series = ["--series", "1.2.3.1001.0"];
        let place = ["--plane", "axial", "--index", "0"];
        let image = ["--window", "1,2", "--out", &out];
        for args in [
            vec!["series", &flat],
            [&["slice", &flat][..], &series, &place, &image].concat(),
            [&["mip", &flat][..], &series, &place[..2], &image].concat(),
            [&["probe", &flat][..], &series, &["--voxel", "0,0,0"]].concat(),
            vec!["doctor", &flat, "--show-free-text", "--out", &out],
        ] {
            let args: Vec<String> = args.into_iter().map(String::from).collect();
            let output = common::cli::trasluz(&args);
            let said = String::from_utf8(output.stderr).unwrap();
            assert_eq!(order_in(&said), None, "{args:?}: {said:?}");
            let data = String::from_utf8(output.stdout).unwrap();
            assert_eq!(order_in(&data), None, "{args:?}: {data:?}");
            // For a program, the data are what they were.
            if args[0] == "series" {
                let json: Value = serde_json::from_str(&data).unwrap();
                let reason = json["skipped"][0]["reason"].as_str().unwrap();
                assert!(reason.contains(order), "{reason:?}");
            }
        }
        let said = console(dir.path(), &["--lang", "en", "--show-free-text"]);
        assert!(said.contains("1.2.840"), "{said}");
        assert_eq!(order_in(&said), None, "{said:?}");
    }
}
