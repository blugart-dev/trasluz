//! What who runs the program from another one needs: a JSON without pictures,
//! several copies in one go, and one number for a series in every command.

mod common;

use std::fs;
use std::process::Output;

use common::cli::{dir_arg, series_json, trasluz};
use common::doctor::*;
use common::*;
use serde_json::Value;

const STUDY: &str = "1.2.826.0.1.3680043.10.1400.1";

fn slice(series: &str, z: usize) -> ImageSpec {
    let samples = (0..24 * 20)
        .map(|at| ((at * 37 + z * 101) % 900 + 100) as i32)
        .collect();
    let mut spec = slice_spec(series, 24, 20, samples, [-10.0, -12.0, 2.0 * z as f64]);
    spec.instance_number = z as i32 + 1;
    spec.intercept = -1024.0;
    spec.extra_elements = vec![explicit_elem(TAG_STUDY_UID, "UI", STUDY.as_bytes())];
    spec
}

fn write_slices(dir: &TempDir, folder: &str, series: &str, slices: impl Iterator<Item = usize>) {
    for z in slices {
        dir.write(&format!("{folder}IM{z}"), &image_bytes(&slice(series, z)));
    }
}

fn run(args: &[&str]) -> Output {
    let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    trasluz(&args)
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The records of a CSV as RFC 4180 has them.
fn records(text: &str) -> Vec<Vec<String>> {
    let mut records = vec![vec![String::new()]];
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        let record = records.last_mut().unwrap();
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                record.last_mut().unwrap().push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => record.push(String::new()),
            '\r' if !quoted => assert_eq!(chars.peek(), Some(&'\n')),
            '\n' if !quoted => records.push(vec![String::new()]),
            other => record.last_mut().unwrap().push(other),
        }
    }
    assert!(!quoted);
    assert_eq!(records.pop(), Some(vec![String::new()]), "ends a line");
    records
}

#[test]
fn a_report_without_pictures_says_the_same() {
    let dir = TempDir::new("no-thumbnails");
    write_slices(&dir, "", "1.2.3.1", 0..12);
    let html = dir.path().join("report.html");
    let (path, out) = (dir_arg(dir.path()), dir_arg(&html));
    let whole = run(&["doctor", &path, "--out", &out]);
    let whole: Value = serde_json::from_slice(&whole.stdout).unwrap();
    assert!(
        fs::read_to_string(&html)
            .unwrap()
            .contains("data:image/png")
    );

    fs::remove_file(&html).unwrap();
    let without = run(&["doctor", &path, "--no-thumbnails", "--out", &out]);
    assert_eq!(without.status.code(), Some(0), "{}", said(&without));
    let text = String::from_utf8(without.stdout).unwrap();
    assert!(!text.contains("data:image"), "{text}");
    let page = fs::read_to_string(&html).unwrap();
    assert!(!page.contains("data:image/png"), "{page}");

    // Nothing else changes. The UIDs have a different salt in every run.
    let plain = |mut json: Value| {
        for study in json["studies"].as_array_mut().unwrap() {
            study.as_object_mut().unwrap().remove("uid");
            for series in study["series"].as_array_mut().unwrap() {
                let series = series.as_object_mut().unwrap();
                series.remove("uid");
                series.remove("thumbnail_data_uri");
            }
        }
        json
    };
    assert_eq!(plain(whole), plain(serde_json::from_str(&text).unwrap()));
}

/// `--json` alone is what a program wants: the JSON, and nothing left behind.
#[test]
fn json_alone_goes_to_stdout_and_saves_nothing() {
    let dir = TempDir::new("json-alone");
    write_slices(&dir, "copy/", "1.2.3.1", 0..3);
    let home = dir.path().join("home");
    fs::create_dir(&home).unwrap();
    let copy = dir_arg(&dir.path().join("copy"));
    for args in [
        &["doctor", &copy, "--json", "--no-thumbnails"][..],
        &["doctor", &copy, "--no-thumbnails", "--json"],
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_trasluz"))
            .args(args)
            .env("LOCALAPPDATA", &home)
            .env("HOME", &home)
            .env("XDG_DATA_HOME", &home)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        let json: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(json["verdict_code"], "ok");
        assert_eq!(fs::read_dir(&home).unwrap().count(), 0, "{args:?}");
    }
    // With a value it is a file, as before.
    let file = dir.path().join("report.json");
    let (out, page) = (dir_arg(&file), dir_arg(&dir.path().join("r.html")));
    let output = run(&["doctor", &copy, "--json", &out, "--out", &page]);
    assert!(output.stdout.is_empty());
    let json: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(json["verdict_code"], "ok");
}

#[test]
fn several_copies_are_checked_in_one_go() {
    let dir = TempDir::new("batch");
    write_slices(&dir, "Ana, la buena/", "1.2.3.1", 0..12);
    // One slice is missing here.
    write_slices(&dir, "hole/", "1.2.3.2", (0..12).filter(|z| *z != 5));
    dir.write("letters/letter.txt", b"hello");
    let place = |name: &str| dir_arg(&dir.path().join(name));
    let copies = [
        place("Ana, la buena"),
        place("hole"),
        place("not-there"),
        place("letters"),
    ];
    let csv = dir_arg(&dir.path().join("batch.csv"));
    let mut args = vec!["doctor"];
    args.extend(copies.iter().map(String::as_str));
    args.extend(["--csv", csv.as_str()]);
    let output = run(&args);
    // One of them could not be checked, which is worse than a hole.
    assert_eq!(output.status.code(), Some(1), "{}", said(&output));
    // And the code of one hides those of the rest: how many of each, at the end.
    let last: Vec<String> = said(&output)
        .trim_end()
        .rsplit("\n\n")
        .next()
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    let ends = |line: &String| {
        let words: Vec<&str> = line.split_whitespace().collect();
        format!("{}: {}", words[0], words[words.len() - 1])
    };
    let counted: Vec<String> = last[1..].iter().map(ends).collect();
    assert_eq!(counted, ["1: 1", "2: 1", "5: 1", "0: 1"], "{last:?}");

    let text = String::from_utf8(output.stdout).unwrap();
    assert!(!text.contains("data:image"));
    for copy in &copies {
        let name = copy.rsplit(['/', '\\']).next().unwrap();
        assert!(!text.contains(name), "{name} in {text}");
    }
    let lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 4);
    for (at, line) in lines.iter().enumerate() {
        assert_eq!(line["copy"], at + 1);
    }
    assert_eq!(lines[1]["verdict_code"], "problem");
    assert_eq!(lines[1]["schema_version"], 2);
    assert_eq!(lines[2]["error"]["code"], "not_found");
    assert!(lines[2]["error"]["message"].is_string());
    assert!(lines[2]["verdict_code"].is_null());
    assert_eq!(lines[3]["verdict_code"], "no_studies");

    let table = records(&fs::read_to_string(&csv).unwrap());
    let header = "copy,path,verdict,exit_code,studies,series,usable_series,images,open_images,defects,notices,error";
    assert_eq!(table[0].join(","), header);
    assert_eq!(table.len(), 5);
    for (row, copy) in table[1..].iter().zip(&copies) {
        assert_eq!(row.len(), table[0].len(), "{row:?}");
        assert_eq!(&row[1], copy);
    }
    assert_eq!(
        table[2][2..],
        ["problem", "2", "1", "1", "1", "11", "11", "1", "0", ""]
    );
    assert_eq!(
        table[3][2..],
        ["", "1", "", "", "", "", "", "", "", "not_found"]
    );
    assert_eq!(
        table[4][2..],
        ["no_studies", "5", "0", "0", "0", "0", "0", "0", "0", ""]
    );
    assert_eq!(
        table[1][2..],
        ["ok", "0", "1", "1", "1", "12", "12", "0", "0", ""]
    );
}

/// The worst is not the largest number. A copy that is known to be of no use goes
/// before all, also before a path with a mistake: it is what somebody has to do
/// something about.
#[test]
fn the_exit_code_of_several_copies_is_the_worst_one() {
    let dir = TempDir::new("batch-worst");
    write_slices(&dir, "good/", "1.2.3.1", 0..12);
    write_slices(&dir, "hole/", "1.2.3.2", (0..12).filter(|z| *z != 5));
    let whole = image_bytes(&slice("1.2.3.3", 0));
    dir.write("cut/IM0.dcm", &whole[..whole.len() / 2]);
    dir.write("letters/letter.txt", b"hello");
    for z in 0..6 {
        // It opens, and it is no volume.
        let mut spec = slice("1.2.3.4", z);
        spec.spacing = [1.0, if z < 3 { 1.0 } else { 2.0 }];
        dir.write(&format!("odd/IM{z}"), &image_bytes(&spec));
    }
    let code = |names: &[&str]| {
        let places: Vec<String> = names
            .iter()
            .map(|name| dir_arg(&dir.path().join(name)))
            .collect();
        let mut args = vec!["doctor"];
        args.extend(places.iter().map(String::as_str));
        run(&args).status.code()
    };
    assert_eq!(code(&["good", "good"]), Some(0));
    assert_eq!(code(&["good", "hole"]), Some(2));
    assert_eq!(code(&["letters", "hole"]), Some(2));
    assert_eq!(code(&["letters", "cut", "hole"]), Some(3));
    assert_eq!(code(&["gone", "cut"]), Some(3));
    assert_eq!(code(&["gone", "hole"]), Some(1));
    assert_eq!(code(&["odd", "good"]), Some(6));
    assert_eq!(code(&["odd", "letters"]), Some(5));
}

#[test]
fn a_table_of_one_copy_and_mistakes_with_several() {
    let dir = TempDir::new("batch-one");
    write_slices(&dir, "copy/", "1.2.3.1", 0..12);
    let place = |name: &str| dir_arg(&dir.path().join(name));
    let (copy, csv) = (place("copy"), place("one.csv"));
    let output = run(&["doctor", &copy, "--csv", &csv]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let table = records(&fs::read_to_string(&csv).unwrap());
    assert_eq!(table.len(), 2);
    assert_eq!(table[1][2], "ok");
    let line: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(line["copy"], 1);

    // The page of each one is not made: it is said, and nothing is checked.
    let page = place("page.html");
    let output = run(&["doctor", &copy, &copy, "--out", &page]);
    assert_eq!(output.status.code(), Some(1));
    assert!(said(&output).contains("--out"), "{}", said(&output));
    assert!(output.stdout.is_empty());

    // The JSON of all of them, in a file.
    let file = place("all.jsonl");
    let output = run(&["doctor", &copy, &copy, "--json-out", &file]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(output.stdout.is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap().lines().count(), 2);

    // A path with spaces and without quotes looks like several copies.
    write_slices(&dir, "my copy/", "1.2.3.1", 0..2);
    let split = place("my copy");
    let parts: Vec<&str> = split.split(' ').collect();
    let mut args = vec!["doctor"];
    args.extend(parts);
    let output = run(&args);
    assert_eq!(output.status.code(), Some(1));
    assert!(said(&output).contains("comillas"), "{}", said(&output));
    assert!(output.stdout.is_empty());
}

/// A name that begins as a formula would be one in a spreadsheet.
#[test]
fn a_table_has_no_formulas() {
    let dir = TempDir::new("batch-formula");
    write_slices(&dir, "=1+1/", "1.2.3.1", 0..2);
    write_slices(&dir, "x;=1+1;y/", "1.2.3.1", 0..2);
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_trasluz"))
        .args(["doctor", "=1+1", "x;=1+1;y", "--csv", "t.csv"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let table = records(&fs::read_to_string(dir.path().join("t.csv")).unwrap());
    // The same place, written in another way.
    assert_eq!(table[1][1], "./=1+1");
    // In half of the world, spreadsheets split a table by its semicolons.
    let text = fs::read_to_string(dir.path().join("t.csv")).unwrap();
    for piece in text.split([',', ';', '\t', '\n', '\r']) {
        assert!(
            !piece.starts_with(['=', '+', '-', '@']),
            "{piece} in {text}"
        );
    }
    assert_eq!(table[2][1], "x;'=1+1;'y");
}

/// The report hides the UIDs, so the number is what says which series of the
/// other commands is each one.
#[test]
fn series_and_doctor_number_them_alike() {
    let dir = TempDir::new("numbers");
    // By UID they go in another order than by what they are useful for.
    write_slices(&dir, "a/", "1.2.3.9", 0..12);
    write_slices(&dir, "b/", "1.2.3.5", 0..5);
    let mut alone = slice("1.2.3.1", 0);
    alone.rows = 24;
    dir.write("c/IM0", &image_bytes(&alone));
    let report = doctor(dir.path());
    let listed = series_json(dir.path());
    let listed = listed["series"].as_array().unwrap();
    assert_eq!(listed.len(), 3);
    let reported: Vec<&Value> = report["studies"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|study| study["series"].as_array().unwrap())
        .collect();
    let slices_of = |id: &Value| {
        let found = reported.iter().find(|series| &series["series_id"] == id);
        found.unwrap()["image_count"].clone()
    };
    let mut ids = Vec::new();
    for series in listed {
        assert_eq!(slices_of(&series["series_id"]), series["slices"]);
        ids.push(series["series_id"].as_str().unwrap());
    }
    assert_eq!(ids, ["series-3", "series-2", "series-1"]);
}

/// Parts of one series have a number each, as in the report.
#[test]
fn the_parts_of_a_series_are_told_apart() {
    let dir = TempDir::new("numbers-parts");
    write_slices(&dir, "", "1.2.3.9", 0..12);
    for x in 0..5 {
        // From the side.
        let mut spec = slice("1.2.3.9", 0);
        spec.iop = [0.0, 1.0, 0.0, 0.0, 0.0, -1.0];
        spec.ipp = [3.0 * f64::from(x), 0.0, 0.0];
        spec.instance_number = 100 + x;
        dir.write(&format!("SAG{x}"), &image_bytes(&spec));
    }
    let report = doctor_with(dir.path(), &["--show-free-text"]);
    let reported = report["studies"][0]["series"].as_array().unwrap();
    let listed = series_json(dir.path());
    let listed = listed["series"].as_array().unwrap();
    assert_eq!(listed.len(), reported.len());
    for series in listed {
        let same = reported
            .iter()
            .find(|one| one["uid"] == series["uid"])
            .unwrap();
        assert_eq!(series["series_id"], same["series_id"]);
    }
}
