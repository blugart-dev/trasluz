//! For who takes the exit code of `doctor` as a filter: it never lets through a
//! series of slices that the other commands cannot take as a volume.

mod common;

use std::process::Output;

use common::cli::{dir_arg, series_json, trasluz};
use common::doctor::*;
use common::*;
use serde_json::Value;

const LANGUAGES: [&str; 6] = ["en", "es", "fr", "de", "pt", "it"];

fn slice(at: usize) -> ImageSpec {
    let samples = (0..16 * 16).map(|p| ((p * 37 + at as i32 * 101) % 900) + 1);
    let mut spec = slice_spec(
        "1.2.3.60",
        16,
        16,
        samples.collect(),
        [0.0, 0.0, 2.0 * at as f64],
    );
    spec.modality = "MR".to_string();
    spec.instance_number = at as i32 + 1;
    spec
}

fn series(change: impl Fn(usize, &mut ImageSpec)) -> TempDir {
    let dir = TempDir::new("volumes");
    for at in 0..6 {
        let mut spec = slice(at);
        change(at, &mut spec);
        dir.write(&format!("IM{at}"), &image_bytes(&spec));
    }
    dir
}

/// The same images in another way of writing them.
fn written(write: impl Fn(&ImageSpec) -> Vec<u8>) -> TempDir {
    let dir = TempDir::new("volumes-written");
    for at in 0..6 {
        dir.write(&format!("IM{at}"), &write(&slice(at)));
    }
    dir
}

fn run(args: &[&str]) -> Output {
    trasluz(&args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>())
}

fn code_and_report(dir: &TempDir) -> (Option<i32>, Value) {
    let output = run(&["doctor", &dir_arg(dir.path()), "--json", "--no-thumbnails"]);
    let report = serde_json::from_slice(&output.stdout).expect("a report");
    (output.status.code(), report)
}

fn volume_codes(report: &Value) -> Vec<&str> {
    let studies = report["studies"].as_array().unwrap();
    studies
        .iter()
        .flat_map(|study| study["series"].as_array().unwrap())
        .map(|series| series["volume_code"].as_str().unwrap())
        .collect()
}

/// It opens, and for who only looks at it nothing is wrong: the verdict stays.
#[test]
fn slices_that_are_no_volume_have_their_own_exit_code() {
    let cases: [(&str, TempDir, &str); 8] = [
        (
            "a scale of zero",
            series(|_, spec| spec.spacing = [0.0, 0.0]),
            "failed",
        ),
        (
            "axes that are not at right angles",
            series(|_, spec| spec.iop = [1.0, 0.0, 0.0, 0.5, 0.75_f64.sqrt(), 0.0]),
            "failed",
        ),
        (
            "two in one place",
            series(|at, spec| {
                // Neither its place nor its number says which one is good.
                spec.ipp[2] = 2.0 * at.min(4) as f64;
                spec.instance_number = at.min(4) as i32 + 1;
            }),
            "failed",
        ),
        (
            "two scales",
            series(|at, spec| spec.spacing = [1.0, if at < 3 { 1.0 } else { 2.0 }]),
            "failed",
        ),
        (
            "no position",
            written(|spec| image_bytes_with_tag_replacements(spec, &[(TAG_IPP, Vec::new())])),
            "failed",
        ),
        (
            "bits that only the check puts right",
            series(|_, spec| (spec.bits_stored, spec.high_bit) = (Some(12), Some(15))),
            "nonstandard",
        ),
        (
            "without a header",
            written(|spec| {
                let first = explicit_elem((0x0008, 0x0005), "CS", b"ISO_IR 100");
                [first, image_dataset_bytes(spec)].concat()
            }),
            "nonstandard",
        ),
        (
            "one that is not for this program",
            {
                let dir = series(|_, _| {});
                let mut video = file_meta("1.2.840.10008.1.2.4.100");
                video.extend(image_dataset_bytes(&slice(3)));
                dir.write("IM3", &video);
                dir
            },
            "incomplete",
        ),
    ];
    for (what, dir, expected) in cases {
        let (code, report) = code_and_report(&dir);
        assert_eq!(report["verdict_code"], "notice", "{what}: {report}");
        assert_eq!(volume_codes(&report), [expected], "{what}");
        assert_eq!(code, Some(6), "{what}");
        assert_eq!(report["summary"]["series_without_volume_count"], 1);
        // It is not for nothing: the other commands do not have it.
        let listed = series_json(dir.path());
        assert_eq!(listed["series"].as_array().unwrap().len(), 0, "{what}");
    }
}

#[test]
fn what_is_no_volume_by_its_nature_is_no_failure() {
    let typed = |spec: &mut ImageSpec, image_type: &str| {
        add_text(spec, TAG_IMAGE_TYPE, "CS", image_type);
    };
    let radiograph = |dir: &TempDir, modality: &str| {
        let mut spec = slice(0);
        spec.modality = modality.to_string();
        let bytes = image_bytes_with_tag_replacements(&spec, &[(TAG_IPP, Vec::new())]);
        dir.write("IM0", &bytes);
    };
    let whole = series(|_, _| {});
    let localizer = series(|at, spec| {
        typed(spec, "ORIGINAL\\PRIMARY\\LOCALIZER");
        spec.spacing = [1.0, 1.0 + at as f64];
    });
    let derived = series(|_, spec| {
        typed(spec, "DERIVED\\SECONDARY\\REFORMATTED");
        spec.spacing = [0.0, 0.0];
    });
    let [plate, single] = [("DX", "plate"), ("CT", "single")].map(|(modality, name)| {
        let dir = TempDir::new(name);
        radiograph(&dir, modality);
        dir
    });
    for (what, dir, expected) in [
        ("a volume", whole, "complete"),
        ("the plan of the scan", localizer, "not_expected"),
        ("made from another one", derived, "not_expected"),
        ("a radiograph", plate, "not_expected"),
        ("one image", single, "not_expected"),
    ] {
        let (code, report) = code_and_report(&dir);
        assert_eq!(volume_codes(&report), [expected], "{what}: {report}");
        assert_eq!(code, Some(0), "{what}");
        assert_eq!(report["summary"]["series_without_volume_count"], 0);
    }
}

/// What is worse keeps its own code, and it is said there too.
#[test]
fn a_defect_goes_before() {
    let hole = series(|at, spec| spec.ipp[2] = if at < 3 { 2.0 } else { 4.0 } * at as f64);
    let (code, report) = code_and_report(&hole);
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(volume_codes(&report), ["incomplete"]);
    let blank = series(|_, spec| spec.samples.fill(0));
    let (code, report) = code_and_report(&blank);
    assert_eq!(code, Some(3));
    assert_eq!(volume_codes(&report), ["not_expected"]);
}

/// Why it is no volume, and that it is none, in the words of who reads it.
#[test]
fn it_says_that_they_cannot_go_together() {
    let two_scales = series(|at, spec| spec.spacing = [1.0, if at < 3 { 1.0 } else { 2.0 }]);
    let askew = series(|_, spec| spec.iop = [1.0, 0.0, 0.0, 0.5, 0.75_f64.sqrt(), 0.0]);
    let mut all = Vec::new();
    for lang in LANGUAGES {
        for (dir, part) in [(&two_scales, "mil"), (&askew, "90°")] {
            let report = doctor_with(dir.path(), &["--lang", lang]);
            let issues = &report["studies"][0]["series"][0]["issues"];
            assert_eq!(issues[0]["code"], "unordered_series", "{issues}");
            let message = issues[0]["message"].as_str().unwrap();
            assert!(message.to_lowercase().contains(part), "{lang}: {message}");
            // Two sentences: why, and what comes of it.
            assert_eq!(message.matches(". ").count(), 1, "{lang}: {message}");
            all.push(message.to_string());
        }
    }
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 2 * LANGUAGES.len());
}

/// All its values are one, whatever is stored.
#[test]
fn a_slope_of_zero_is_said() {
    let dir = series(|at, spec| spec.slope = f64::from(at > 1));
    let report = doctor(dir.path());
    assert_eq!(problems(&report), ["notice zero_slope"]);
    let issue = &report["studies"][0]["series"][0]["issues"][0];
    assert_eq!(issue["count"], 2, "{issue}");
}

#[test]
fn the_help_has_every_exit_code() {
    let mut all = Vec::new();
    for lang in LANGUAGES {
        let output = run(&["help", "--lang", lang]);
        let text = String::from_utf8(output.stdout).unwrap();
        for code in 0..=6 {
            let begins = format!("\n  {code}  ");
            assert!(text.contains(&begins), "{lang}, {code}: {text}");
        }
        let six = text.lines().find(|line| line.starts_with("  6  ")).unwrap();
        assert!(six.contains("volume_code"), "{lang}: {six}");
        // From the worst one, as several copies give it.
        assert!(text.contains("3, 1, 2, 5, 4, 6, 0"), "{lang}: {text}");
        // `series` has one too.
        let line = text
            .lines()
            .skip_while(|line| !line.contains("trasluz series "));
        assert!(line.clone().nth(1).unwrap().contains('5'), "{lang}: {text}");
        all.push(six.to_string());
    }
    all.sort();
    all.dedup();
    assert_eq!(all.len(), LANGUAGES.len());
}
