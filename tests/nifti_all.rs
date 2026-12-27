//! `trasluz nifti --all`: every series of a folder at once, what could not be saved
//! and why, and nothing that says whose they are.

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Output;

use common::cli::{dir_arg, series_json, trasluz};
use common::color::{ColorSpec, picture};
use common::doctor::*;
use common::*;
use serde_json::Value;

const STUDY: &str = "1.2.3.970";
/// In the names of the folders and of the files, and in what they say.
const SECRETS: [&str; 4] = ["GARCIA", "JUANA", "HC-778899", "CRANEO"];

fn uid(series: usize) -> String {
    format!("{STUDY}.{series}")
}

fn slice(series: usize, at: usize) -> ImageSpec {
    let samples = (0..24)
        .map(|pixel| (series * 100 + at * 30 + pixel) as i32)
        .collect();
    let mut spec = ImageSpec::new(&uid(series), 4, 6, samples);
    spec.ipp = [0.0, 0.0, 3.0 * at as f64];
    spec.instance_number = at as i32 + 1;
    tag_study_and_identity(
        &mut spec,
        STUDY,
        "ORIGINAL\\PRIMARY",
        "GARCIA^JUANA",
        "HC-778899",
    );
    extra_text(&mut spec, TAG_SERIES_DESCRIPTION, "LO", "CRANEO GARCIA");
    spec
}

fn write(dir: &TempDir, series: usize, at: usize, bytes: &[u8]) {
    let folder = dir.path().join(format!("GARCIA JUANA {series}"));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(format!("GARCIA-{series}-{at}.dcm")), bytes).unwrap();
}

/// A bit of everything: two that can be saved, and one for each reason not to.
fn everything() -> TempDir {
    let dir = TempDir::new("nifti-all");
    for at in 0..5 {
        write(&dir, 1, at, &image_bytes(&slice(1, at)));
        write(&dir, 2, at, &image_bytes(&slice(2, at)));
        // With a slice missing.
        if at != 2 {
            write(&dir, 3, at, &image_bytes(&slice(3, at)));
        }
        let mut leaning = slice(4, at);
        leaning.ipp[1] = 0.8 * at as f64;
        write(&dir, 4, at, &image_bytes(&leaning));
        // Of two people.
        let mut mixed = slice(5, at);
        if at > 2 {
            mixed.extra_elements.clear();
            tag_study_and_identity(
                &mut mixed,
                STUDY,
                "ORIGINAL\\PRIMARY",
                "OTRA^PERSONA",
                "HC-1",
            );
        }
        write(&dir, 5, at, &image_bytes(&mixed));
        // One of its files is cut.
        let mut whole = image_bytes(&slice(6, at));
        if at == 3 {
            whole.truncate(whole.len() - 20);
        }
        write(&dir, 6, at, &whole);
    }
    write(&dir, 7, 0, &image_bytes(&slice(7, 0)));
    let mut painted = ColorSpec::new(4, 4, picture(4, 4, 1));
    painted.series = uid(8);
    write(&dir, 8, 0, &painted.bytes());
    write(&dir, 9, 0, b"GARCIA: not an image");
    dir
}

fn save_all(dir: &Path, out: &Path, more: &[&str]) -> Output {
    let mut args = vec!["nifti".to_string(), dir_arg(dir), "--all".to_string()];
    args.extend(["--out".to_string(), dir_arg(out)]);
    args.extend(more.iter().map(|one| one.to_string()));
    trasluz(&args)
}

fn said(output: &Output) -> Value {
    let errors = String::from_utf8_lossy(&output.stderr);
    serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{errors}"))
}

fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let entries = std::fs::read_dir(dir).unwrap().map(Result::unwrap);
    entries
        .map(|entry| {
            let name = entry.file_name().into_string().unwrap();
            (name, std::fs::read(entry.path()).unwrap())
        })
        .collect()
}

/// The number that `series` gives to each UID.
fn numbers(dir: &Path) -> BTreeMap<String, String> {
    let listed = series_json(dir);
    let series = listed["series"].as_array().unwrap().iter();
    series
        .map(|one| {
            let text = |key: &str| one[key].as_str().unwrap().to_string();
            (text("uid"), text("series_id"))
        })
        .collect()
}

/// What was refused: its number and why.
fn refused(said: &Value) -> BTreeMap<String, String> {
    let all = said["refused"].as_array().unwrap().iter();
    all.map(|one| {
        assert!(!one["message"].as_str().unwrap().is_empty());
        let text = |key: &str| one[key].as_str().unwrap_or("?").to_string();
        (text("series_id"), text("code"))
    })
    .collect()
}

#[test]
fn each_series_is_a_file_and_the_rest_say_why_not() {
    let dir = everything();
    let numbers = numbers(dir.path());
    let out = TempDir::new("nifti-all-out");
    let there = out.path().join("made");
    let output = save_all(dir.path(), &there, &[]);
    let said = said(&output);
    // Some have slices and could not be saved.
    assert_eq!(output.status.code(), Some(6), "{said}");
    let saved = files(&there);
    let names: Vec<_> = saved.keys().cloned().collect();
    let mut expected = [1, 2].map(|series| format!("{}.nii.gz", numbers[&uid(series)]));
    expected.sort();
    assert_eq!(names, expected);
    let listed = said["saved"].as_array().unwrap();
    let mut told: Vec<_> = listed
        .iter()
        .map(|one| {
            assert_eq!(
                format!("{}.nii.gz", one["series_id"].as_str().unwrap()),
                one["file"]
            );
            assert_eq!(one["size"], serde_json::json!([6, 4, 5]));
            one["file"].as_str().unwrap().to_string()
        })
        .collect();
    told.sort();
    assert_eq!(told, expected);
    // As if each one had been asked for alone.
    for series in [1, 2] {
        let alone = out.path().join("alone.nii.gz");
        let args = ["nifti", &dir_arg(dir.path()), "--series", &uid(series)];
        let mut args: Vec<String> = args.map(str::to_string).to_vec();
        args.extend(["--out".to_string(), dir_arg(&alone), "--force".to_string()]);
        assert!(trasluz(&args).status.success());
        let name = format!("{}.nii.gz", numbers[&uid(series)]);
        assert!(std::fs::read(&alone).unwrap() == saved[&name], "{series}");
    }
    let refused = refused(&said);
    assert_eq!(refused.len(), 6, "{said}");
    for (series, code) in [
        (3, "uneven"),
        (4, "tilted"),
        (7, "no_volume"),
        (8, "no_volume"),
    ] {
        assert_eq!(refused[&numbers[&uid(series)]], code, "{series}: {said}");
    }
    let codes: Vec<_> = refused.values().map(String::as_str).collect();
    assert_eq!(
        codes
            .iter()
            .filter(|code| **code == "several_people")
            .count(),
        1
    );
    assert_eq!(codes.iter().filter(|code| **code == "unusable").count(), 1);
    // The one that is cut, and the one that is no image.
    assert_eq!(said["skipped_files"], 2);
}

/// With each slice twice, and its place written with more digits in one of them, the
/// same one is kept as when the series is asked for alone.
#[test]
fn the_same_copy_is_kept_as_alone() {
    let dir = TempDir::new("nifti-all-copies");
    for at in 0..5 {
        for (folder, more) in [("one", 0.0), ("one-again", 0.000_04)] {
            let mut spec = slice(1, at);
            spec.ipp[0] += more;
            let folder = dir.path().join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(format!("{at}.dcm")), image_bytes(&spec)).unwrap();
        }
    }
    let out = TempDir::new("nifti-all-copies-out");
    let output = save_all(dir.path(), out.path(), &["--as", "nii"]);
    assert!(output.status.success());
    let together = files(out.path()).into_values().next().unwrap();
    let alone = out.path().join("alone.nii");
    let args = ["nifti", &dir_arg(dir.path()), "--series", &uid(1)];
    let mut args: Vec<String> = args.map(str::to_string).to_vec();
    args.extend(["--out".to_string(), dir_arg(&alone)]);
    assert!(trasluz(&args).status.success());
    assert!(std::fs::read(&alone).unwrap() == together);
}

/// Neither what is written nor its name says it, and nor does what is told.
#[test]
fn nothing_says_whose_they_are() {
    let dir = everything();
    let out = TempDir::new("nifti-all-whose");
    let output = save_all(dir.path(), out.path(), &["--as", "nii"]);
    let mut all = String::from_utf8_lossy(&output.stdout).into_owned();
    all.push_str(&String::from_utf8_lossy(&output.stderr));
    let saved = files(out.path());
    assert_eq!(saved.len(), 2);
    for (name, bytes) in &saved {
        assert!(name.ends_with(".nii"), "{name}");
        all.push_str(name);
        all.push_str(&String::from_utf8_lossy(bytes));
    }
    let numbers = (1..=8).map(uid);
    for secret in SECRETS.map(str::to_string).into_iter().chain(numbers) {
        assert!(!all.contains(&secret), "{secret}: {all}");
    }
}

#[test]
fn what_is_there_is_not_replaced() {
    let dir = everything();
    let numbers = numbers(dir.path());
    let out = TempDir::new("nifti-all-there");
    let [first, second] = [1, 2].map(|series| format!("{}.nii.gz", numbers[&uid(series)]));
    std::fs::write(out.path().join(&first), "mine").unwrap();
    let output = save_all(dir.path(), out.path(), &[]);
    // Something could not be done.
    assert_eq!(output.status.code(), Some(1));
    let there = files(out.path());
    assert_eq!(there[&first], b"mine");
    assert!(there[&second].len() > 100);
    let told = said(&output);
    assert_eq!(refused(&told)[&numbers[&uid(1)]], "already_there");
    assert_eq!(told["saved"].as_array().unwrap().len(), 1);
    // Again, nothing is saved.
    let output = save_all(dir.path(), out.path(), &[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(files(out.path()) == there);
    // Unless it is asked for.
    let output = save_all(dir.path(), out.path(), &["--force"]);
    assert_eq!(output.status.code(), Some(6));
    let replaced = files(out.path());
    assert!(replaced[&first].len() > 100 && replaced[&second] == there[&second]);
}

fn earlier(told: &Value) -> Vec<&str> {
    let all = told["earlier_files"].as_array().unwrap().iter();
    all.map(|one| one.as_str().unwrap()).collect()
}

/// A folder where something was saved before: what is left of it has names that say
/// nothing, and may be of another person.
#[test]
fn what_is_left_from_before_is_told() {
    let [three, one] = ["nifti-all-three", "nifti-all-one"].map(TempDir::new);
    for at in 0..4 {
        for series in 1..=3 {
            write(&three, series, at, &image_bytes(&slice(series, at)));
        }
        write(&one, 9, at, &image_bytes(&slice(9, at)));
    }
    let out = TempDir::new("nifti-all-before");
    // With nothing before, nothing is told.
    let output = save_all(three.path(), out.path(), &[]);
    assert_eq!(earlier(&said(&output)), [""; 0]);
    let quiet = String::from_utf8(output.stderr).unwrap();
    assert!(!quiet.contains("earlier_files"), "{quiet}");
    // Those of somebody else, the same ones with another ending, and what is not of
    // this command.
    let mine = [
        "other-2.nii",
        "series-1.nii",
        "series-x.nii",
        "GARCIA.nii.gz",
    ];
    for name in mine {
        std::fs::write(out.path().join(name), "before").unwrap();
    }
    std::fs::create_dir(out.path().join("series-7.nii")).unwrap();
    let output = save_all(one.path(), out.path(), &["--force"]);
    assert_eq!(output.status.code(), Some(0));
    let told = said(&output);
    let left = [
        "other-2.nii",
        "series-1.nii",
        "series-2.nii.gz",
        "series-3.nii.gz",
    ];
    assert_eq!(earlier(&told), left);
    let words = String::from_utf8(output.stderr).unwrap();
    assert!(words.contains("earlier_files"), "{words}");
    assert!(words.contains(": 4"), "{words}");
    // They are told, and not touched.
    for name in mine {
        assert_eq!(std::fs::read(out.path().join(name)).unwrap(), b"before");
    }
    for name in ["series-2.nii.gz", "series-3.nii.gz"] {
        assert!(std::fs::read(out.path().join(name)).unwrap().len() > 100);
    }
}

/// A series that could be saved before and now cannot: with its name there is a file
/// of before.
#[test]
fn a_refusal_says_if_there_is_a_file_of_before() {
    let dir = TempDir::new("nifti-all-worse");
    for at in 0..5 {
        for series in 1..=2 {
            write(&dir, series, at, &image_bytes(&slice(series, at)));
        }
    }
    let out = TempDir::new("nifti-all-worse-out");
    let output = save_all(dir.path(), out.path(), &[]);
    assert!(output.status.success());
    let lost = dir.path().join("GARCIA JUANA 1").join("GARCIA-1-2.dcm");
    std::fs::remove_file(lost).unwrap();
    // Its number may be another one now: what is told is of the name.
    let first = numbers(dir.path())[&uid(1)].clone();
    let old = |told: &Value| {
        let all = told["refused"].as_array().unwrap().iter();
        all.map(|one| (one["code"].clone(), one["earlier_file"].clone()))
            .collect::<Vec<_>>()
    };
    let told = said(&save_all(dir.path(), out.path(), &["--force"]));
    assert_eq!(old(&told), [("uneven".into(), true.into())]);
    assert_eq!(earlier(&told), [format!("{first}.nii.gz")]);
    // The same with the other ending, and there is none in a new folder.
    let args = ["--force", "--as", "nii"];
    let told = said(&save_all(dir.path(), out.path(), &args));
    assert_eq!(old(&told), [("uneven".into(), true.into())]);
    let told = said(&save_all(dir.path(), &out.path().join("new"), &[]));
    assert_eq!(old(&told), [("uneven".into(), false.into())]);
    // One that is there because it was not replaced.
    let told = said(&save_all(dir.path(), out.path(), &[]));
    let old: std::collections::BTreeMap<_, _> = old(&told)
        .into_iter()
        .map(|(code, old)| (code.to_string(), old))
        .collect();
    assert_eq!(old["\"already_there\""], true);
}

#[test]
fn the_choices_are_for_all_of_them() {
    let dir = everything();
    let numbers = numbers(dir.path());
    let out = TempDir::new("nifti-all-choices");
    let output = save_all(dir.path(), out.path(), &["--tilt", "matrix"]);
    let told = said(&output);
    assert_eq!(told["saved"].as_array().unwrap().len(), 3, "{told}");
    let straight: BTreeMap<_, _> = told["saved"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| (one["series_id"].as_str().unwrap(), &one["straight"]))
        .collect();
    for (series, is_straight) in [(1, true), (2, true), (4, false)] {
        assert_eq!(straight[numbers[&uid(series)].as_str()], &is_straight);
    }
    // None of them is of Philips.
    let output = save_all(dir.path(), out.path(), &["--scale", "philips", "--force"]);
    assert_eq!(output.status.code(), Some(5));
    let told = said(&output);
    assert_eq!(refused(&told)[&numbers[&uid(1)]], "no_philips_scale");
}

#[test]
fn a_mistake_is_told_before_anything_is_saved() {
    let dir = everything();
    let out = TempDir::new("nifti-all-wrong");
    let deep = out.path().join("not").join("there");
    let file = out.path().join("a-file");
    std::fs::write(&file, "mine").unwrap();
    let here = out.path().to_path_buf();
    for (path, more) in [
        (&deep, &[][..]),
        (&file, &[]),
        (&here, &["--series", "1.2.3"]),
        (&here, &["--as", "zip"]),
        (&here, &["--tilt", "no"]),
        (&here, &["--what"]),
    ] {
        let output = save_all(dir.path(), path, more);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{more:?}: {errors}");
        assert!(output.stdout.is_empty() && !errors.is_empty(), "{more:?}");
        assert_eq!(files(out.path()).len(), 1, "{more:?}");
    }
    assert_eq!(std::fs::read(&file).unwrap(), b"mine");
    // Of one series, the names are those of always.
    let args = ["nifti", &dir_arg(dir.path()), "--series", &uid(1)];
    let mut args: Vec<String> = args.map(str::to_string).to_vec();
    args.extend(["--as", "nii", "--out", "x.nii"].map(str::to_string));
    assert_eq!(trasluz(&args).status.code(), Some(1));
    // Where there is nothing to save, no folder is left.
    let empty = TempDir::new("nifti-all-empty");
    empty.write("a.txt", b"nothing");
    let made = out.path().join("made");
    let output = save_all(empty.path(), &made, &[]);
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(said(&output)["saved"], serde_json::json!([]));
    assert!(!made.exists());
}

/// The codes are the same, and the words are not.
#[test]
fn it_is_told_in_every_language() {
    let dir = everything();
    let out = TempDir::new("nifti-all-words");
    let mut codes = None;
    let mut words = std::collections::BTreeSet::new();
    for lang in ["en", "es", "fr", "de", "pt", "it"] {
        let output = save_all(dir.path(), out.path(), &["--force", "--lang", lang]);
        let told = said(&output);
        let refused = refused(&told);
        assert_eq!(codes.get_or_insert(refused.clone()), &refused);
        let messages: Vec<_> = told["refused"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| one["message"].to_string())
            .collect();
        assert!(words.insert(messages.concat()), "{lang}");
        let errors = String::from_utf8(output.stderr).unwrap();
        assert!(errors.contains('2') && errors.contains('6'), "{errors}");
        assert!(words.insert(errors), "{lang}");
    }
}
