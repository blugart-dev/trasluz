//! `trasluz pet-volume` and the tool `pet_volume` of the MCP server: the same
//! numbers as the viewer for the same ball, and why when there are none.

mod common;

use std::process::Output;

use common::cli::{dir_arg, series_json, trasluz};
use common::doctor::*;
use common::facts::*;
use common::mcp::*;
use common::pet::*;
use common::viewer::{Open, STUDY, image};
use common::*;
use serde_json::{Value, json};
use trasluz::doctor::Language;

/// SUV of each Bq/ml: the dose left an hour after the injection, for 70 kg.
fn factor() -> f64 {
    70_000.0 / (370e6 * 0.5_f64.powf(3600.0 / 6586.2))
}

fn uid(series: usize) -> String {
    format!("{STUDY}.{series}")
}

fn pet(change: impl Fn(&mut ImageSpec, usize)) -> TempDir {
    let dir = TempDir::new("pet-volume");
    write(&dir, 1, change);
    dir
}

fn run(dir: &TempDir, series: &str, options: &[&str]) -> Output {
    let folder = dir_arg(dir.path());
    let args = ["pet-volume", &folder, "--series", series];
    let args = args.iter().chain(options).map(|arg| arg.to_string());
    trasluz(&args.collect::<Vec<_>>())
}

fn measured(dir: &TempDir, options: &[&str]) -> Value {
    let output = run(dir, &uid(1), options);
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{options:?}: {said}");
    serde_json::from_slice(&output.stdout).unwrap()
}

/// Why it is not done, without any number.
fn refused(dir: &TempDir, series: &str, options: &[&str]) -> String {
    let output = run(dir, series, options);
    assert_eq!(output.status.code(), Some(1), "{options:?}");
    assert!(output.stdout.is_empty(), "{options:?}");
    String::from_utf8(output.stderr).unwrap()
}

fn served<T>(dir: &TempDir, flags: &[&str], work: impl FnOnce(&mut Session) -> T) -> T {
    let mut session = Session::start_with_args(dir.path(), flags);
    session.initialize();
    let done = work(&mut session);
    session.finish();
    done
}

fn asked(session: &mut Session, series: &str, more: Value) -> Value {
    let mut arguments = json!({ "series_uid": series });
    for (name, value) in more.as_object().unwrap() {
        arguments[name] = value.clone();
    }
    session.call_tool("pet_volume", arguments)
}

fn numbers(value: &Value) -> Vec<f64> {
    let all = value.as_array().unwrap().iter();
    all.map(|one| one.as_f64().unwrap()).collect()
}

/// What the viewer calls each number.
const NAMES: [(&str, &str); 8] = [
    ("voxels", "count"),
    ("volume_ml", "ml"),
    ("suv_max", "max"),
    ("suv_mean", "mean"),
    ("suv_peak", "peak"),
    ("counted_from_suv", "from"),
    ("parts", "pieces"),
    ("goes_on_outside", "goes_on"),
];

/// Not nearly the same: they are worked out in one place.
#[test]
fn the_three_say_the_same() {
    let dir = pet(|_, _| {});
    let open = Open::new(dir.path(), Language::En);
    let mut session = Session::start(dir.path());
    session.initialize();
    for (at, radius, rule) in [
        ([7.0, 9.31, 10.77], "17", "all"),
        ([7.0, 9.31, 10.77], "17", "41p"),
        ([7.0, 9.31, 10.77], "17", "50.5p"),
        ([7.4, 9.31, 10.77], "24", "2.5"),
        ([7.0, 9.0, 12.0], "24", "45p"),
        ([0.0, 9.0, 10.0], "1.6", "all"),
    ] {
        let what = format!("{at:?}, {radius} mm, {rule}");
        let [x, y, z] = place(at).map(|mm| format!("{mm:.4}"));
        let route = format!("v/1/{x}/{y}/{z}/{radius}/{rule}");
        let page: Value = serde_json::from_slice(&open.get(&route).body).unwrap();
        assert!(page["count"].is_u64(), "{what}: {page}");

        let point = format!("{x},{y},{z}");
        let mut options = vec!["--point", &point, "--radius", radius];
        let mm: Vec<f64> = [&x, &y, &z].map(|mm| mm.parse().unwrap()).to_vec();
        let mut arguments = json!({"center_mm": mm, "radius_mm": radius.parse::<f64>().unwrap()});
        match rule.strip_suffix('p') {
            Some(percent) => {
                options.extend(["--percent", percent]);
                arguments["threshold_percent"] = json!(percent.parse::<f64>().unwrap());
            }
            None if rule != "all" => {
                options.extend(["--suv", rule]);
                arguments["threshold_suv"] = json!(rule.parse::<f64>().unwrap());
            }
            None => {}
        }
        let command = measured(&dir, &options);
        let tool = asked(&mut session, &uid(1), arguments);
        assert_ok(&tool, &what);
        assert_eq!(content_json(&tool), command, "{what}");
        for (name, of_the_page) in NAMES {
            assert_eq!(command[name], page[of_the_page], "{what}: {name}");
            assert!(command.get(name).is_some(), "{what}: {name}");
        }
        assert_eq!(command["max"]["patient_mm"], page["top"], "{what}");
        assert_eq!(command["unit"], "SUVbw");
        assert_eq!(numbers(&command["center_mm"]), mm, "{what}");
        assert_eq!(command["radius_mm"].as_f64(), radius.parse().ok(), "{what}");
        let [ml, mean, tlg] =
            ["volume_ml", "suv_mean", "tlg_g"].map(|name| command[name].as_f64().unwrap());
        assert!((tlg - ml * mean).abs() < 1e-9 * tlg, "{what}: {tlg}");
    }
    session.finish();
}

/// Two moments in one series are two series for all of them, each with its own numbers.
#[test]
fn each_moment_is_measured_apart() {
    let dir = pet(|_, _| {});
    let later = pet(|spec, slice| {
        spec.instance_number += 100;
        extra_text(spec, (0x0020, 0x0100), "IS", "2");
        for sample in &mut spec.samples {
            *sample /= if slice < 9 { 2 } else { 3 };
        }
    });
    for slice in 0..SLICES {
        let bytes = std::fs::read(later.path().join(format!("S1-{slice:02}"))).unwrap();
        dir.write(&format!("T1-{slice:02}"), &bytes);
    }
    let open = Open::new(dir.path(), Language::En);
    let listed = series_json(dir.path());
    let moments = listed["series"].as_array().unwrap();
    assert_eq!(moments.len(), 2, "{listed}");
    let [x, y, z] = place([7.0, 9.31, 10.77]).map(|mm| format!("{mm:.4}"));
    let point = format!("{x},{y},{z}");
    let mm: Vec<f64> = [&x, &y, &z].map(|mm| mm.parse().unwrap()).to_vec();
    let mut highest = served(&dir, &[], |session| {
        let one = |moment: &Value| {
            let uid = moment["uid"].as_str().unwrap();
            let number = moment["series_id"].as_str().unwrap();
            let number = number.strip_prefix("series-").unwrap();
            let route = format!("v/{number}/{x}/{y}/{z}/17/41p");
            let page: Value = serde_json::from_slice(&open.get(&route).body).unwrap();
            let options = ["--point", &point, "--radius", "17", "--percent", "41"];
            let output = run(&dir, uid, &options);
            let said = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(0), "{said}");
            let command: Value = serde_json::from_slice(&output.stdout).unwrap();
            let arguments = json!({"center_mm": mm, "radius_mm": 17, "threshold_percent": 41});
            let tool = asked(session, uid, arguments);
            assert_ok(&tool, uid);
            assert_eq!(content_json(&tool), command);
            for (name, of_the_page) in NAMES {
                assert_eq!(command[name], page[of_the_page], "{uid}: {name}");
            }
            command["suv_max"].as_f64().unwrap()
        };
        moments.iter().map(one).collect::<Vec<_>>()
    });
    highest.sort_by(f64::total_cmp);
    let times = highest[1] / highest[0];
    // What is stored is whole.
    assert!((times - 2.0).abs() < 1e-3, "{highest:?}");
    // Without saying which one, there is not one to measure.
    let ball = ["--point", &point, "--radius", "17"];
    refused(&dir, &uid(1), &ball);
}

/// The middle may be a voxel, and the highest one is told as a voxel: those of
/// `probe`, which knows nothing of SUV.
#[test]
fn its_voxels_are_those_of_the_other_commands() {
    // The first slice may be the one at the feet or the one at the head.
    for upwards in [true, false] {
        let dir = pet(|spec, slice| {
            if !upwards {
                spec.instance_number = 100 - slice as i32;
            }
        });
        let probe = |voxel: &str| -> Value {
            let folder = dir_arg(dir.path());
            let args = ["probe", &folder, "--series", &uid(1), "--voxel", voxel];
            serde_json::from_slice(&trasluz(&args.map(str::to_string)).stdout).unwrap()
        };
        let ball = measured(&dir, &["--voxel", "10,9,7", "--radius", "9.5"]);
        assert_eq!(ball["center_mm"], probe("10,9,7")["patient_mm"]);
        let voxel = &ball["max"]["voxel"];
        let [x, y, z] = ["x", "y", "z"].map(|side| voxel[side].as_u64().unwrap());
        let there = probe(&format!("{x},{y},{z}"));
        let suv = there["value"].as_f64().unwrap() * factor();
        assert!((ball["suv_max"].as_f64().unwrap() / suv - 1.0).abs() < 1e-9);
        for (a, b) in numbers(&there["patient_mm"])
            .into_iter()
            .zip(numbers(&ball["max"]["patient_mm"]))
        {
            assert!((a - b).abs() < 1e-6, "{ball} {there}");
        }
        served(&dir, &[], |session| {
            let tool = json!({"x": 10, "y": 9, "z": 7, "radius_mm": 9.5});
            let tool = asked(session, &uid(1), tool);
            assert_eq!(content_json(&tool), ball);
        });
    }
}

/// The two ways to ask, for something that has no numbers.
fn no_numbers(dir: &TempDir, middle: [f64; 3], radius: f64, suv: Option<f64>) -> [String; 2] {
    let mm = place(middle);
    let point = mm.map(|mm| mm.to_string()).join(",");
    let radius_text = radius.to_string();
    let suv_text = suv.unwrap_or_default().to_string();
    let mut options = vec!["--point", &point, "--radius", &radius_text];
    let mut arguments = json!({"center_mm": mm, "radius_mm": radius});
    if suv.is_some() {
        options.extend(["--suv", &suv_text]);
        arguments["threshold_suv"] = json!(suv);
    }
    let tool = served(dir, &[], |session| {
        let result = asked(session, &uid(1), arguments);
        assert_tool_error_with(&result, "pet_volume");
        content_text(&result)
    });
    [refused(dir, &uid(1), &options), tool]
}

#[test]
fn without_a_number_it_says_why() {
    let whole = pet(|_, _| {});
    let gap = pet(|spec, slice| {
        if slice == 9 {
            spec.series_uid.clear();
        }
    });
    for (dir, middle, radius, suv, why) in [
        (&whole, [0.0, 8.5, 9.5], 5.0, None, "out of the images"),
        (&whole, [0.0, 8.5, 9.5], 1.6, None, "no voxel"),
        (&whole, [7.0, 9.0, 10.0], 15.0, Some(900.0), "SUV 900"),
        (&gap, [7.0, 9.0, 10.0], 12.0, None, "slice is missing"),
    ] {
        for said in no_numbers(dir, middle, radius, suv) {
            assert!(said.contains(why), "{why}: {said}");
            assert!(!said.contains("--"), "{said}");
        }
    }
    // Where the slice that is missing is not, there are.
    let ball = ["--voxel", "10,9,7", "--radius", "6"];
    assert_eq!(
        measured(&gap, &ball)["voxels"],
        measured(&whole, &ball)["voxels"]
    );
    let outside = refused(&whole, &uid(1), &["--voxel", "22,0,0", "--radius", "6"]);
    assert!(outside.contains("22×20×16"), "{outside}");
}

/// Only of a PET with SUV; and why it has none, without what may be of somebody.
#[test]
fn nothing_else_is_measured() {
    let dir = TempDir::new("pet-volume-others");
    let ball = ["--voxel", "10,9,7", "--radius", "6"];
    let arguments = json!({"x": 10, "y": 9, "z": 7, "radius_mm": 6});
    let with = |series: usize, dose: Dose| {
        write(&dir, series, |spec, slice| {
            let mut plain = image(&series.to_string(), slice);
            std::mem::swap(&mut spec.extra_elements, &mut plain.extra_elements);
            dosed(spec, slice, &dose);
        });
    };
    let dose = |change: fn(&mut Dose)| {
        let mut dose = USUAL.clone();
        change(&mut dose);
        dose
    };
    with(1, dose(|dose| dose.weight = ""));
    with(2, dose(|dose| dose.units = "GARCIA"));
    with(3, dose(|dose| dose.decay = "GARCIA"));
    with(4, dose(|dose| dose.weight = "8123"));
    with(
        5,
        dose(|dose| (dose.start, dose.start_date_time) = ("100000", "20210708100000")),
    );
    write(&dir, 6, |spec, slice| {
        let mut plain = image("6", slice);
        std::mem::swap(&mut spec.extra_elements, &mut plain.extra_elements);
        spec.modality = "CT".to_string();
    });
    write(&dir, 7, |spec, slice| {
        spec.ipp[2] = 100.0 + (slice * slice) as f64
    });
    served(&dir, &[], |session| {
        for (series, why) in [
            (1, "PatientWeight"),
            (2, "Units"),
            (3, "DecayCorrection"),
            (4, "PatientWeight"),
            (5, "24 hours"),
            (6, "PET with SUV"),
            (7, ""),
        ] {
            let tool = asked(session, &uid(series), arguments.clone());
            assert_tool_error_with(&tool, "pet_volume");
            for said in [refused(&dir, &uid(series), &ball), content_text(&tool)] {
                assert!(said.contains(why), "{series}: {said}");
                for secret in ["GARCIA", "8123", "2021", "SECRET", "20240305"] {
                    assert!(!said.contains(secret), "{series}: {said}");
                }
            }
        }
    });
    let missing = refused(&dir, "9.9", &ball);
    assert!(missing.contains("9.9"), "{missing}");
}

#[test]
fn what_is_asked_wrongly_is_refused() {
    let dir = pet(|_, _| {});
    for (options, why) in [
        (&["--radius", "6"][..], "--point"),
        (&["--voxel", "1,2,3"], "--radius"),
        (
            &["--voxel", "1,2,3", "--point", "1,2,3", "--radius", "6"],
            "--point",
        ),
        (&["--voxel", "1,2", "--radius", "6"], "--voxel"),
        (&["--point", "1,2", "--radius", "6"], "--point"),
        (&["--point", "1,2,x", "--radius", "6"], "--point"),
        (&["--point", "1,2,inf", "--radius", "6"], "--point"),
        (&["--voxel", "1,2,3", "--radius", "0"], "--radius"),
        (&["--voxel", "1,2,3", "--radius", "-6"], "--radius"),
        (&["--voxel", "1,2,3", "--radius", "nan"], "--radius"),
        (&["--voxel", "1,2,3", "--radius", "1e9"], "--radius"),
        (&["--voxel", "1,2,3", "--radius", "1001"], "1000"),
        (
            &["--voxel", "1,2,3", "--radius", "6", "--percent", "101"],
            "100",
        ),
        (
            &["--voxel", "1,2,3", "--radius", "6", "--percent", "0"],
            "--percent",
        ),
        (
            &["--voxel", "1,2,3", "--radius", "6", "--suv", "0"],
            "--suv",
        ),
        (
            &[
                "--voxel",
                "1,2,3",
                "--radius",
                "6",
                "--suv",
                "2",
                "--percent",
                "41",
            ],
            "--percent",
        ),
        (
            &["--voxel", "1,2,3", "--radius", "6", "--rule", "all"],
            "--rule",
        ),
    ] {
        let said = refused(&dir, &uid(1), options);
        assert!(said.contains(why), "{options:?}: {said}");
    }
    served(&dir, &[], |session| {
        for wrong in [
            json!({"radius_mm": 6}),
            json!({"x": 1, "y": 2, "radius_mm": 6}),
            json!({"x": 1, "y": 2, "z": 3}),
            json!({"x": 1, "y": 2, "z": 3, "center_mm": [1, 2, 3], "radius_mm": 6}),
            json!({"x": 1.5, "y": 2, "z": 3, "radius_mm": 6}),
            json!({"center_mm": [1, 2], "radius_mm": 6}),
            json!({"center_mm": "here", "radius_mm": 6}),
            json!({"x": 1, "y": 2, "z": 3, "radius_mm": 0}),
            json!({"x": 1, "y": 2, "z": 3, "radius_mm": 1001}),
            json!({"x": 1, "y": 2, "z": 3, "radius_mm": 6, "threshold_percent": 0}),
            json!({"x": 1, "y": 2, "z": 3, "radius_mm": 6, "threshold_percent": 101}),
            json!({"x": 1, "y": 2, "z": 3, "radius_mm": 6, "threshold_suv": -1}),
            json!({"x": 1, "y": 2, "z": 3, "radius_mm": 6, "threshold_suv": 1, "threshold_percent": 41}),
            json!({"x": 1, "y": 2, "z": 3, "radius_mm": 6, "colour": "red"}),
        ] {
            let mut arguments = wrong.clone();
            arguments["series_uid"] = json!(uid(1));
            let call = json!({"name": "pet_volume", "arguments": arguments});
            assert_rpc_error(&session.request("tools/call", call), -32602);
        }
    });
}

/// The server keeps the check of a folder, and not when it is another one.
#[test]
fn the_server_sees_what_changes() {
    let dir = TempDir::new("pet-volume-changes");
    write(&dir, 1, |_, _| {});
    let arguments = json!({"x": 10, "y": 9, "z": 7, "radius_mm": 9.5});
    served(&dir, &[], |session| {
        let mut ask = |arguments: &Value| asked(session, &uid(1), arguments.clone());
        let before = content_json(&ask(&arguments));
        assert_eq!(content_json(&ask(&arguments)), before);
        // Twice the uptake, in files of the same length.
        write(&dir, 1, |spec, _| {
            for sample in &mut spec.samples {
                *sample *= 2;
            }
        });
        let after = content_json(&ask(&arguments));
        let part = after["suv_max"].as_f64().unwrap() / before["suv_max"].as_f64().unwrap();
        assert!((part - 2.0).abs() < 1e-9, "{part}");
        // More slices of it further in, that the other tools do not take.
        let mut more = image("1", SLICES);
        (more.rows, more.cols) = (ROWS as u16, COLS as u16);
        more.spacing = [MM[1], MM[2]];
        more.samples = vec![5; ROWS * COLS];
        more.ipp = [-40.0, -35.0, 100.0 + MM[0] * SLICES as f64];
        dosed(&mut more, SLICES, &USUAL);
        dir.write("more/one", &image_bytes(&more));
        let mixed = ask(&arguments);
        assert_tool_error_with(&mixed, "pet_volume");
        assert!(content_text(&mixed).contains("not the same"), "{mixed}");
    });
}

/// The same slices with other values in a folder further in: what is to be done is to
/// take them apart, and it is a PET with SUV.
#[test]
fn the_server_says_that_there_is_another_one_further_in() {
    let dir = pet(|_, _| {});
    let other = pet(|spec, _| {
        for sample in &mut spec.samples {
            *sample += 7;
        }
    });
    for slice in 0..SLICES {
        let name = format!("S1-{slice:02}");
        let bytes = std::fs::read(other.path().join(&name)).unwrap();
        dir.write(&format!("more/{name}"), &bytes);
    }
    served(&dir, &[], |session| {
        let arguments = json!({"x": 10, "y": 9, "z": 7, "radius_mm": 9.5});
        let said = asked(session, &uid(1), arguments);
        assert_tool_error_with(&said, "pet_volume");
        let said = content_text(&said);
        assert!(said.contains("folder of its own"), "{said}");
        assert!(!said.contains("PET with SUV"), "{said}");
    });
}

/// As the rest of the tools.
#[test]
fn the_server_has_its_limits() {
    let dir = pet(|spec, _| {
        let [rows, cols] = [200, 220];
        (spec.rows, spec.cols) = (rows, cols);
        let pixels = 0..i32::from(rows) * i32::from(cols);
        spec.samples = pixels.map(|at| at % 97).collect();
    });
    let arguments = json!({"x": 100, "y": 100, "z": 7, "radius_mm": 9.5});
    for (most, fits) in [("1", false), ("64", true)] {
        served(&dir, &["--max-volume-mb", most], |session| {
            let result = asked(session, &uid(1), arguments.clone());
            assert_eq!(result.get("isError").is_none(), fits, "{result}");
            assert_eq!(content_text(&result).contains("budget exceeded"), !fits);
        });
    }
}

/// With the warnings of the series, and nothing of whose it is.
#[test]
fn it_says_nothing_of_the_patient() {
    let dir = TempDir::new("pet-volume-secrets");
    write(&dir, 1, |spec, slice| {
        extra_text(spec, TAG_SERIES_DESCRIPTION, "LO", "CUERPO DE GARCIA");
        // Half of them may be of somebody else.
        let id = |text: &str| explicit_elem((0x0010, 0x0020), "LO", text.as_bytes());
        for element in &mut spec.extra_elements {
            if slice >= SLICES / 2 && *element == id("ID") {
                *element = id("HC-998877");
            }
        }
    });
    let output = run(&dir, &uid(1), &["--voxel", "10,9,7", "--radius", "6"]);
    let mut all = String::from_utf8(output.stdout).unwrap();
    assert!(all.contains("patient ID"), "{all}");
    all += &String::from_utf8(output.stderr).unwrap();
    served(&dir, &[], |session| {
        let arguments = json!({"x": 10, "y": 9, "z": 7, "radius_mm": 6});
        let said = asked(session, &uid(1), arguments).to_string();
        assert!(said.contains("patient ID"), "{said}");
        all += &said;
    });
    for secret in [
        "SECRET",
        "NAME",
        "GARCIA",
        "CUERPO",
        "998877",
        "pet-volume-secrets",
    ] {
        assert!(!all.contains(secret), "{secret}: {all}");
    }
}
