//! Files with one series UID that are of two people, of two studies or told from
//! two points of reference: two people are never put in one volume, and the rest
//! is always said, by every command and by the MCP server.

mod common;

use std::path::Path;
use std::process::Output;

use common::cli::{dir_arg, series_json, trasluz};
use common::color::ColorSpec;
use common::doctor::*;
use common::mcp::{Session, assert_ok, assert_tool_error_with, content_json};
use common::viewer::Open;
use common::*;
use serde_json::{Value, json};
use trasluz::doctor::Language;
use trasluz::volume::{assemble_series, load_images_from_dir, load_volume};

const SERIES: &str = "1.2.3.970.1";
const STUDY: &str = "1.2.3.970";
const TAG_REFERENCE: Tag = (0x0020, 0x0052);
const SECRETS: [&str; 5] = ["GARCIA", "PEREZ", "ID-A", "ID-B", "1980"];

const TWO_PEOPLE: &str = "more than one person";
const DOUBT: &str = "patient data differ";
const TWO_STUDIES: &str = "2 different studies";
const TWO_REFERENCES: &str = "2 different points of reference";
const ALL: [&str; 4] = [TWO_PEOPLE, DOUBT, TWO_STUDIES, TWO_REFERENCES];

/// Ten slices of somebody.
#[derive(Clone, Copy)]
struct Half {
    name: &'static str,
    id: &'static str,
    study: &'static str,
    reference: &'static str,
    /// Where its first slice is, and how far the next one is.
    from: f64,
    step: f64,
    value: i32,
}

const ANA: Half = Half {
    name: "GARCIA^ANA",
    id: "ID-A",
    study: STUDY,
    reference: "1.2.3.970.8",
    from: 0.0,
    step: 1.0,
    value: 100,
};
/// Just above the slices of the first one.
const LUIS: Half = Half {
    name: "PEREZ^LUIS",
    id: "ID-B",
    from: 10.0,
    value: 900,
    ..ANA
};

fn write_half(dir: &TempDir, folder: &str, half: &Half) {
    for slice in 0..10 {
        let samples = (0..64).map(|pixel| half.value + pixel).collect();
        let mut spec = ImageSpec::new(SERIES, 8, 8, samples);
        spec.ipp = [0.0, 0.0, half.from + half.step * slice as f64];
        spec.instance_number = slice + 1;
        tag_study_and_identity(
            &mut spec,
            half.study,
            "ORIGINAL\\PRIMARY",
            half.name,
            half.id,
        );
        add_text(&mut spec, TAG_REFERENCE, "UI", half.reference);
        let name = format!("{folder}/IM-{}-{slice}", half.value);
        dir.write(&name, &image_bytes(&spec));
    }
}

/// The two halves, each one in its folder.
fn copy(folders: [&str; 2], halves: [&Half; 2]) -> TempDir {
    let dir = TempDir::new("mixed-series");
    for (folder, half) in folders.into_iter().zip(halves) {
        write_half(&dir, folder, half);
    }
    dir
}

/// How the slices of the second person may be among those of the first one.
fn arrangements() -> [(&'static str, [Half; 2]); 3] {
    let every_other = |from| Half {
        from,
        step: 2.0,
        ..ANA
    };
    [
        ("one above the other", [ANA, LUIS]),
        (
            "every other slice",
            [
                every_other(0.0),
                Half {
                    from: 1.0,
                    step: 2.0,
                    ..LUIS
                },
            ],
        ),
        ("in the same places", [ANA, Half { from: 0.0, ..LUIS }]),
    ]
}

fn run(command: &str, dir: &Path, out: &TempDir, lang: &str) -> (Output, String) {
    let more: &[&str] = match command {
        "slice" => &["--plane", "axial", "--index", "0", "--window", "500,1000"],
        "mip" => &["--plane", "coronal", "--window", "500,1000"],
        "probe" => &["--voxel", "1,1,1"],
        _ => &[],
    };
    let mut args = vec![command.to_string(), dir_arg(dir)];
    args.extend(["--series", SERIES].map(String::from));
    args.extend(more.iter().map(|arg| arg.to_string()));
    let extension = match command {
        "nifti" => Some("nii"),
        "slice" | "mip" => Some("png"),
        _ => None,
    };
    if let Some(extension) = extension {
        let path = out.path().join(format!("{command}.{extension}"));
        args.extend(["--out".to_string(), dir_arg(&path)]);
    }
    args.extend(["--lang".to_string(), lang.to_string()]);
    let output = trasluz(&args);
    let said = String::from_utf8(output.stderr.clone()).unwrap();
    (output, said)
}

fn no_secrets(text: &str) {
    for secret in SECRETS {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
}

#[test]
fn two_people_are_never_put_in_one_volume() {
    for (what, halves) in arrangements() {
        for folders in [["all", "all"], ["one", "other"]] {
            let dir = copy(folders, halves.each_ref());
            let listed = series_json(dir.path());
            assert_eq!(listed["series"], json!([]), "{what}: {listed}");
            let skipped = listed["skipped"].as_array().unwrap();
            assert_eq!(skipped.len(), 1, "{what}: {listed}");
            assert_eq!(skipped[0]["uid"], SERIES);
            assert!(
                skipped[0]["reason"].as_str().unwrap().contains(TWO_PEOPLE),
                "{what}: {listed}"
            );
            no_secrets(&listed.to_string());
            for command in ["nifti", "slice", "mip", "probe"] {
                let out = TempDir::new("mixed-series-out");
                let (output, said) = run(command, dir.path(), &out, "en");
                assert_eq!(output.status.code(), Some(1), "{what}, {command}: {said}");
                assert!(said.contains(TWO_PEOPLE), "{what}, {command}: {said}");
                assert!(output.stdout.is_empty(), "{what}, {command}");
                let written = std::fs::read_dir(out.path()).unwrap().count();
                assert_eq!(written, 0, "{what}, {command}");
                no_secrets(&said);
            }
        }
    }
}

#[test]
fn it_is_told_in_the_language_of_the_user() {
    let dir = copy(["all", "all"], [&ANA, &LUIS]);
    let out = TempDir::new("mixed-series-out");
    for (lang, expected) in [
        ("en", "more than one person"),
        ("es", "más de una persona"),
        ("fr", "plus d'une personne"),
        ("de", "mehr als einer Person"),
        ("pt", "mais de uma pessoa"),
        ("it", "più di una persona"),
    ] {
        let (_, said) = run("nifti", dir.path(), &out, lang);
        assert!(said.contains(expected), "{lang}: {said}");
        assert!(!said.contains("geometry error"), "{lang}: {said}");
        let report = doctor_with(dir.path(), &["--lang", lang]);
        let issues = report["studies"][0]["series"][0]["issues"].to_string();
        assert!(issues.contains(expected), "{lang}: {issues}");
    }
}

#[test]
fn the_library_refuses_too() {
    let dir = copy(["all", "all"], [&ANA, &LUIS]);
    let folder = dir.path().join("all");
    let images = load_images_from_dir(&folder).unwrap();
    assert_eq!(images.len(), 20);
    let error = assemble_series(&images).unwrap_err().to_string();
    assert!(error.contains(TWO_PEOPLE), "{error}");
    let error = load_volume(&folder, SERIES).unwrap_err().to_string();
    assert!(error.contains(TWO_PEOPLE), "{error}");
    no_secrets(&error);
}

/// Pictures in colour are shown one by one, and are not of two people either.
#[test]
fn nor_are_pictures_in_colour() {
    let dir = TempDir::new("mixed-colour");
    for (at, half) in [ANA, LUIS].iter().enumerate() {
        let mut spec = ColorSpec::new(4, 4, vec![90; 48]);
        (spec.series, spec.number) = (SERIES.to_string(), at as i32 + 1);
        for (tag, vr, text) in [
            (TAG_STUDY_UID, "UI", STUDY),
            (TAG_PATIENT_NAME, "PN", half.name),
            (TAG_PATIENT_ID, "LO", half.id),
        ] {
            spec.extra.push(explicit_elem(tag, vr, text.as_bytes()));
        }
        dir.write(&format!("IM{at}"), &spec.bytes());
    }
    let listed = series_json(dir.path());
    assert_eq!(listed["series"], json!([]), "{listed}");
    assert!(listed.to_string().contains(TWO_PEOPLE), "{listed}");
}

/// What may be right is made, and always with its warning.
fn doubtful() -> [(&'static str, Half, &'static [&'static str]); 5] {
    [
        (
            "nothing",
            Half {
                name: ANA.name,
                id: ANA.id,
                ..LUIS
            },
            &[],
        ),
        // One person with the numbers of two hospitals, or two.
        (
            "a number",
            Half {
                name: ANA.name,
                ..LUIS
            },
            &[DOUBT],
        ),
        (
            "a study",
            Half {
                name: ANA.name,
                id: ANA.id,
                study: "1.2.3.971",
                ..LUIS
            },
            &[TWO_STUDIES],
        ),
        (
            "a reference",
            Half {
                name: ANA.name,
                id: ANA.id,
                reference: "1.2.3.971.8",
                ..LUIS
            },
            &[TWO_REFERENCES],
        ),
        (
            "all",
            Half {
                name: ANA.name,
                study: "1.2.3.971",
                reference: "1.2.3.971.8",
                ..LUIS
            },
            &[DOUBT, TWO_STUDIES, TWO_REFERENCES],
        ),
    ]
}

/// Those that are expected, and none of the others.
#[track_caller]
fn says(text: &str, expected: &[&str], what: &str) {
    for one in ALL {
        assert_eq!(
            text.contains(one),
            expected.contains(&one),
            "{what}: {text}"
        );
    }
    no_secrets(text);
}

#[test]
fn what_is_not_sure_is_always_said() {
    for (what, other, expected) in doubtful() {
        for folders in [["all", "all"], ["one", "other"]] {
            let dir = copy(folders, [&ANA, &other]);
            let listed = series_json(dir.path());
            assert_eq!(listed["series"][0]["slices"], 20, "{what}: {listed}");
            says(&listed["series"][0]["warnings"].to_string(), expected, what);
            let out = TempDir::new("mixed-series-out");
            for command in ["nifti", "slice", "mip", "probe"] {
                let (output, said) = run(command, dir.path(), &out, "en");
                assert_eq!(output.status.code(), Some(0), "{what}, {command}: {said}");
                says(&said, expected, &format!("{what}, {command}"));
                if command == "nifti" {
                    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
                    says(&json["warnings"].to_string(), expected, what);
                }
            }
        }
    }
}

/// Which data differ is said, and never what they are.
#[test]
fn a_doubt_says_which_data_differ() {
    let other = Half {
        name: ANA.name,
        ..LUIS
    };
    let dir = copy(["all", "all"], [&ANA, &other]);
    let warnings = series_json(dir.path())["series"][0]["warnings"].to_string();
    assert!(warnings.contains("patient ID"), "{warnings}");
    assert!(!warnings.contains("patient name"), "{warnings}");
}

const TOOLS: [&str; 7] = [
    "render_slice",
    "render_mip",
    "probe_voxel",
    "region_statistics",
    "volume_extrema",
    "line_profile",
    "pet_volume",
];

fn arguments(tool: &str, directory: &str) -> Value {
    let mut out = json!({"directory": directory, "series_uid": SERIES});
    let more = match tool {
        "render_slice" => json!({"plane": "axial", "index": 0, "window": "500,1000"}),
        "render_mip" => json!({"plane": "axial", "window": "500,1000"}),
        "probe_voxel" => json!({"x": 1, "y": 1, "z": 1}),
        "pet_volume" => json!({"x": 1, "y": 1, "z": 1, "radius_mm": 5}),
        "region_statistics" => {
            json!({"slice": 0, "shape": "rectangle", "x": 0, "y": 0, "width": 2, "height": 2})
        }
        "line_profile" => {
            json!({"start": {"x": 0, "y": 0, "z": 0}, "end": {"x": 0, "y": 0, "z": 2}})
        }
        _ => json!({}),
    };
    for (key, value) in more.as_object().unwrap() {
        out[key] = value.clone();
    }
    out
}

fn serve(dir: &TempDir, flags: &[&str], check: impl Fn(&mut Session)) {
    let mut session = Session::start_with_args(dir.path(), flags);
    session.initialize();
    check(&mut session);
    session.finish();
}

#[test]
fn the_server_does_not_mix_two_people() {
    for (what, halves) in arrangements() {
        let dir = copy(["all", "all"], halves.each_ref());
        for flags in [&[][..], &["--show-free-text"]] {
            serve(&dir, flags, |session| {
                for tool in ["list_series", "list_studies"] {
                    let all = json!({"directory": ".", "recursive": true, "detail": true});
                    let listed = session.call_tool(tool, all);
                    assert_ok(&listed, tool);
                    let listed = content_json(&listed);
                    assert_eq!(listed["total"], 0, "{what}, {tool}: {listed}");
                    let reason = listed["skipped"][0]["reason"].as_str().unwrap();
                    assert!(reason.contains(TWO_PEOPLE), "{what}, {tool}: {reason}");
                    no_secrets(&listed.to_string());
                }
                for tool in TOOLS {
                    let result = session.call_tool(tool, arguments(tool, "all"));
                    assert_tool_error_with(&result, tool);
                    let text = result.to_string();
                    assert!(text.contains(TWO_PEOPLE), "{what}, {tool}: {text}");
                    no_secrets(&text);
                }
            });
        }
    }
}

/// Each folder is on its own there, and nobody is told to join them.
#[test]
fn the_server_keeps_two_folders_apart() {
    let dir = copy(["one", "other"], [&ANA, &LUIS]);
    serve(&dir, &[], |session| {
        let all = json!({"directory": ".", "recursive": true});
        let listed = content_json(&session.call_tool("list_series", all));
        assert_eq!(listed["total"], 2, "{listed}");
        for series in listed["series"].as_array().unwrap() {
            assert_eq!(series["slices"], 10);
            let warnings = series["warnings"].to_string();
            assert!(warnings.contains("folder"), "{warnings}");
            assert!(warnings.contains("same person"), "{warnings}");
        }
        for (folder, value) in [("one", 109.0), ("other", 909.0)] {
            let probed = session.call_tool("probe_voxel", arguments("probe_voxel", folder));
            assert_eq!(content_json(&probed)["value"], value);
        }
    });
}

#[test]
fn the_server_says_what_is_not_sure() {
    for (what, other, expected) in doubtful() {
        let dir = copy(["all", "all"], [&ANA, &other]);
        for flags in [&[][..], &["--show-free-text"]] {
            serve(&dir, flags, |session| {
                for detail in [false, true] {
                    for tool in ["list_series", "list_studies"] {
                        let all = json!({"directory": ".", "recursive": true, "detail": detail});
                        let listed = content_json(&session.call_tool(tool, all));
                        let series = match tool {
                            "list_series" => &listed["series"][0],
                            _ => &listed["studies"][0]["series"][0],
                        };
                        assert_eq!(series["slices"], 20, "{listed}");
                        let what = format!("{what}, {tool}, {detail}");
                        says(&series["warnings"].to_string(), expected, &what);
                    }
                }
                // This one is no PET: `pet_volume.rs` has one like it.
                for tool in TOOLS.into_iter().filter(|tool| *tool != "pet_volume") {
                    let result = session.call_tool(tool, arguments(tool, "all"));
                    assert_ok(&result, tool);
                    let warnings = content_json(&result)["warnings"].to_string();
                    says(&warnings, expected, &format!("{what}, {tool}"));
                }
            });
        }
    }
}

/// The check says that there is no volume, as the other commands do, and the
/// images are still there to be looked at.
#[test]
fn the_check_and_the_viewer_agree() {
    for (what, halves) in arrangements() {
        let dir = copy(["all", "all"], halves.each_ref());
        let report = doctor(dir.path());
        assert_defect(&report, "multiple_patients");
        let all = report["studies"][0]["series"].as_array().unwrap();
        assert_eq!(all.len(), 1, "{what}: {report}");
        let series = &all[0];
        assert_eq!(series["volume_code"], "failed", "{what}");
        assert_eq!(series["use_for_3d"], false, "{what}");
        assert_eq!(series["readable_image_count"], 20, "{what}");
        assert_eq!(report["recommended_series"], json!([]), "{what}");
        no_secrets(&report.to_string());

        let open = Open::new(dir.path(), Language::Es);
        let listed = open.series();
        assert_eq!(listed.len(), 1, "{what}");
        assert!(
            !listed[0].1.contains("data-planes"),
            "{what}: {}",
            listed[0].1
        );
        for at in [0, 19] {
            assert_eq!(open.picture(listed[0].0, at).width, 8, "{what}");
        }
    }
}
