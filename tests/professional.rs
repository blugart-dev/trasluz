//! What a radiologist and an imaging engineer missed: values that are not in
//! Hounsfield units, the same series twice, and one answer from every command.

mod common;

use common::cli::{dir_arg, series_json, trasluz};
use common::doctor::*;
use common::*;
use serde_json::Value;

const SERIES: &str = "1.2.826.0.1.3680043.10.1300.1";
const STUDY: &str = "1.2.826.0.1.3680043.10.1300.2";
const TAG_SOP_INSTANCE: Tag = (0x0008, 0x0018);
const TAG_SOP_CLASS: Tag = (0x0008, 0x0016);

const ROWS: u16 = 24;
const COLS: u16 = 20;

/// Slice `z` of a CT of slices of 2 mm.
fn slice(z: usize) -> ImageSpec {
    let samples = (0..usize::from(ROWS) * usize::from(COLS))
        .map(|at| ((at * 37 + z * 101) % 900 + 100) as i32)
        .collect();
    let mut spec = slice_spec(SERIES, ROWS, COLS, samples, [-10.0, -12.0, 2.0 * z as f64]);
    spec.instance_number = z as i32 + 1;
    spec.intercept = -1024.0;
    spec.extra_elements = [
        (TAG_SOP_INSTANCE, format!("1.2.3.{}", z + 1)),
        (TAG_STUDY_UID, STUDY.to_string()),
    ]
    .into_iter()
    .map(|(tag, uid)| explicit_elem(tag, "UI", uid.as_bytes()))
    .collect();
    spec
}

/// A slice that does not say how to get Hounsfield units, or says nothing.
fn without_rescale(spec: &ImageSpec, blank: bool) -> Vec<u8> {
    let empty = |tag| match blank {
        true => explicit_elem(tag, "DS", b""),
        false => Vec::new(),
    };
    image_bytes_with_tag_replacements(
        spec,
        &[
            (TAG_RESCALE_SLOPE, empty(TAG_RESCALE_SLOPE)),
            (TAG_RESCALE_INTERCEPT, empty(TAG_RESCALE_INTERCEPT)),
        ],
    )
}

fn the_series(json: &Value) -> &Value {
    let series = json["studies"][0]["series"].as_array().unwrap();
    assert_eq!(series.len(), 1, "{:?}", problems(json));
    &series[0]
}

fn exit_code(args: &[&str]) -> Option<i32> {
    let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    trasluz(&args).status.code()
}

#[test]
fn a_ct_that_does_not_say_its_rescale_is_told() {
    for blank in [false, true] {
        let dir = TempDir::new("no-rescale");
        for z in 0..30 {
            dir.write(&format!("IM{z}"), &without_rescale(&slice(z), blank));
        }
        let json = doctor(dir.path());
        assert_eq!(json["verdict_code"], "notice");
        assert_eq!(problems(&json), ["notice no_rescale"]);
        assert_eq!(the_series(&json)["issues"][0]["count"], 30);
        let listed = series_json(dir.path());
        let warnings = listed["series"][0]["warnings"].to_string();
        assert!(warnings.contains("Hounsfield"), "{warnings}");
    }
}

/// In MR, PET and others there is nothing to be missed.
#[test]
fn only_a_ct_needs_its_rescale() {
    let dir = TempDir::new("no-rescale-mr");
    for z in 0..30 {
        let mut spec = slice(z);
        spec.modality = "MR".to_string();
        dir.write(&format!("IM{z}"), &without_rescale(&spec, false));
    }
    assert_healthy(&doctor(dir.path()));
    let listed = series_json(dir.path());
    assert_eq!(listed["series"][0]["warnings"], serde_json::json!([]));
}

#[test]
fn a_ct_slice_on_another_scale_is_told() {
    let dir = TempDir::new("uneven-rescale");
    for z in 0..30 {
        let mut spec = slice(z);
        if z == 14 {
            spec.intercept = 0.0;
        }
        dir.write(&format!("IM{z}"), &image_bytes(&spec));
    }
    let json = doctor(dir.path());
    assert_eq!(problems(&json), ["notice uneven_rescale"]);
    assert_eq!(the_series(&json)["issues"][0]["count"], 1);
    let warnings = series_json(dir.path())["series"][0]["warnings"].to_string();
    assert!(warnings.contains("rescale"), "{warnings}");
}

/// The same series twice, the second one written in another way.
fn with_a_copy(label: &str, copy: impl Fn(ImageSpec) -> ImageSpec) -> TempDir {
    let dir = TempDir::new(label);
    for z in 0..30 {
        let spec = slice(z);
        dir.write(&format!("one/IM{z}"), &image_bytes(&spec));
        dir.write(&format!("two/IM{z}"), &image_bytes(&copy(spec)));
    }
    dir
}

#[track_caller]
fn is_one_whole_series(dir: &TempDir) {
    let json = doctor(dir.path());
    assert_eq!(problems(&json), ["info duplicate_slices"]);
    let series = the_series(&json);
    assert_eq!(series["readable_image_count"], 30);
    assert_eq!(series["duplicate_slices"], 30);
    let listed = series_json(dir.path());
    assert_eq!(listed["series"].as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(listed["series"][0]["slices"], 30);
}

#[test]
fn a_copy_with_compression_is_the_same_series() {
    let dir = with_a_copy("raw-and-rle", |mut spec| {
        spec.syntax = TestSyntax::Rle;
        spec
    });
    is_one_whole_series(&dir);
}

/// Some programs write positions and directions with fewer decimals.
#[test]
fn a_copy_with_rounded_positions_is_the_same_series() {
    let exact = |mut spec: ImageSpec| {
        let (sin, cos) = 0.1_f64.sin_cos();
        spec.iop = [1.0, 0.0, 0.0, 0.0, cos, sin];
        let z = 2.0 * f64::from(spec.instance_number - 1);
        spec.slope = 0.954_818;
        spec.ipp = [-120.123456, -110.0 - sin * z, 40.0 + cos * z];
        spec
    };
    let rounded = |value: f64, unit: f64| (value / unit).round() * unit;
    let dir = TempDir::new("snapped");
    for z in 0..30 {
        let spec = exact(slice(z));
        dir.write(&format!("one/IM{z}"), &image_bytes(&spec));
        let mut copy = spec.clone();
        copy.ipp = spec.ipp.map(|value| rounded(value, 0.002));
        copy.iop = spec.iop.map(|value| rounded(value, 0.0001));
        copy.slope = 0.954_817_999_999_999;
        extra_text(&mut copy, (0x0008, 0x0032), "TM", "101500");
        dir.write(&format!("two/IM{z}"), &image_bytes(&copy));
    }
    is_one_whole_series(&dir);
}

/// With one identifier and other pixels, it is not known which one is right.
#[test]
fn a_copy_with_other_pixels_is_not_dropped() {
    let dir = with_a_copy("other-pixels", |mut spec| {
        spec.samples[7] += 1;
        spec.syntax = TestSyntax::Rle;
        spec
    });
    let json = doctor(dir.path());
    assert_eq!(the_series(&json)["role_code"], "unordered");
    let listed = series_json(dir.path());
    assert_eq!(listed["series"], serde_json::json!([]));
}

#[test]
fn series_looks_in_the_folders_inside() {
    let dir = TempDir::new("nested");
    for z in 0..30 {
        // One series in two folders, as a disc may have it.
        let folder = if z < 15 { "DICOM/A" } else { "DICOM/B" };
        dir.write(&format!("{folder}/IM{z}"), &image_bytes(&slice(z)));
    }
    dir.write("DICOM/B/notes.txt", b"nothing");
    let listed = series_json(dir.path());
    let series = listed["series"].as_array().unwrap();
    assert_eq!(series.len(), 1, "{listed}");
    assert_eq!(series[0]["slices"], 30);
    assert_eq!(series[0]["warnings"], serde_json::json!([]));
    assert_eq!(listed["skipped"][0]["file"], "DICOM/B/notes.txt");
    assert_healthy(&doctor(dir.path()));

    let folder = dir_arg(dir.path());
    let out = dir_arg(&dir.path().join("out.png"));
    let probed =
        trasluz(&["probe", &folder, "--series", SERIES, "--voxel", "3,2,20"].map(String::from));
    let probed: Value = serde_json::from_slice(&probed.stdout).unwrap();
    let expected = f64::from(slice(20).samples[2 * usize::from(COLS) + 3]) - 1024.0;
    assert_eq!(probed["value"], expected);
    for args in [
        vec![
            "slice", &folder, "--series", SERIES, "--plane", "axial", "--index", "20", "--window",
            "40,400",
        ],
        vec![
            "mip", &folder, "--series", SERIES, "--plane", "coronal", "--window", "40,400",
        ],
    ] {
        let args = [args, vec!["--out", &out]].concat();
        assert_eq!(exit_code(&args), Some(0), "{args:?}");
    }
}

/// Scanners round positions: what is even for the check is so for the list.
#[test]
fn series_and_doctor_agree_on_the_spacing() {
    let write = |label: &str, extra: f64| {
        let dir = TempDir::new(label);
        for z in 0..30 {
            let mut spec = slice(z);
            spec.ipp[2] = 3.27 * z as f64 + if z >= 9 { extra } else { 0.0 };
            dir.write(&format!("IM{z}"), &image_bytes(&spec));
        }
        dir
    };
    let warnings = |dir: &TempDir| series_json(dir.path())["series"][0]["warnings"].to_string();

    let close = write("spacing-close", -0.08);
    assert_healthy(&doctor(close.path()));
    let said = warnings(&close);
    assert!(
        !said.contains("non-uniform") && said.contains("slightly"),
        "{said}"
    );

    let far = write("spacing-far", 1.2);
    assert_defect(&doctor(far.path()), "irregular_spacing");
    assert!(warnings(&far).contains("non-uniform"));

    let gap = write("spacing-gap", 3.35);
    assert_defect(&doctor(gap.path()), "missing_slices");
    assert!(warnings(&gap).contains("missing 1 slice"));
}

/// Segmentations, doses and plans are fine, and are not images to look at.
#[test]
fn a_file_that_holds_no_image_is_not_damaged() {
    for class in [
        "1.2.840.10008.5.1.4.1.1.66.4",
        "1.2.840.10008.5.1.4.1.1.481.2",
        "1.2.840.10008.5.1.4.1.1.481.5",
        "1.2.840.10008.5.1.4.1.1.88.11",
    ] {
        let dir = TempDir::new("no-image");
        let mut spec = slice(0);
        spec.extra_elements
            .push(explicit_elem(TAG_SOP_CLASS, "UI", class.as_bytes()));
        dir.write("OBJECT", &image_bytes(&spec));
        let json = doctor(dir.path());
        assert_eq!(json["verdict_code"], "unchecked", "{class}");
        assert_eq!(
            problems(&json),
            ["info non_image_objects", "notice no_images"],
            "{class}"
        );
        assert!(!asks_for_another_copy(&json), "{}", json["request_text"]);
    }
}

#[test]
fn the_exit_code_of_the_check_is_its_verdict() {
    let check = |dir: &TempDir| {
        let report = dir_arg(&dir.path().with_extension("html"));
        let code = exit_code(&["doctor", &dir_arg(dir.path()), "--out", &report]);
        let _ = std::fs::remove_file(report);
        code
    };
    let fine = TempDir::new("code-ok");
    for z in 0..30 {
        fine.write(&format!("IM{z}"), &image_bytes(&slice(z)));
    }
    assert_eq!(check(&fine), Some(0));

    let notice = TempDir::new("code-notice");
    for z in 0..30 {
        notice.write(&format!("IM{z}"), &without_rescale(&slice(z), false));
    }
    assert_eq!(check(&notice), Some(0));

    let problem = TempDir::new("code-problem");
    for z in (0..30).filter(|z| *z != 12) {
        problem.write(&format!("IM{z}"), &image_bytes(&slice(z)));
    }
    assert_eq!(check(&problem), Some(2));

    let unusable = TempDir::new("code-unusable");
    let whole = image_bytes(&slice(0));
    unusable.write("IM0.dcm", &whole[..whole.len() / 2]);
    assert_eq!(check(&unusable), Some(3));

    let unchecked = TempDir::new("code-unchecked");
    let mut plan = slice(0);
    plan.extra_elements.push(explicit_elem(
        TAG_SOP_CLASS,
        "UI",
        b"1.2.840.10008.5.1.4.1.1.481.5",
    ));
    unchecked.write("PLAN", &image_bytes(&plan));
    assert_eq!(check(&unchecked), Some(4));

    let nothing = TempDir::new("code-nothing");
    nothing.write("letter.txt", b"hello");
    assert_eq!(check(&nothing), Some(5));

    // It could not be done at all.
    assert_eq!(check(&nothing), Some(5));
    let missing = dir_arg(&nothing.path().join("not-there"));
    assert_eq!(exit_code(&["doctor", &missing]), Some(1));
}

#[test]
fn series_says_when_it_finds_none() {
    let empty = TempDir::new("series-none");
    empty.write("letter.txt", b"hello");
    assert_eq!(exit_code(&["series", &dir_arg(empty.path())]), Some(5));

    let zip = empty.write(
        "study.zip",
        &zip_bytes(&[("IM0", &image_bytes(&slice(0)), ZipMethod::Stored)]),
    );
    let output = trasluz(&["series".to_string(), dir_arg(&zip)]);
    assert_eq!(output.status.code(), Some(1));
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(said.contains("ZIP") && said.contains("doctor"), "{said}");
}

/// A slice of 64 x 64, with air of zeros around the body.
fn body(z: usize) -> ImageSpec {
    let mut spec = slice(z);
    (spec.rows, spec.cols) = (64, 64);
    spec.samples = (0..64 * 64)
        .map(|at| {
            let (x, y) = ((at % 64) as f64 - 31.5, (at / 64) as f64 - 31.5);
            let inside = (x / 28.0).powi(2) + (y / 26.0).powi(2) < 1.0;
            i32::from(inside) * (900 + (at * 31 + z as i32 * 17) % 300)
        })
        .collect();
    spec
}

/// A black band in one slice, with the body above it, under it and in the
/// slices before and after it, is not the body.
#[test]
fn a_band_of_zeros_across_a_slice_is_lost_data() {
    let study = |rows: std::ops::Range<usize>, of: std::ops::Range<usize>| {
        let dir = TempDir::new("zero-band");
        for z in 0..40 {
            let mut spec = body(z);
            if of.contains(&z) {
                spec.samples[rows.start * 64..rows.end * 64].fill(0);
            }
            dir.write(&format!("IM{z}"), &image_bytes(&spec));
        }
        dir
    };
    assert_healthy(&doctor(study(0..0, 0..0).path()));
    for rows in [20..30, 16..48] {
        let json = doctor(study(rows.clone(), 20..21).path());
        assert_eq!(problems(&json), ["defect lost_data"], "{rows:?}");
        assert_eq!(the_series(&json)["issues"][0]["count"], 1);
    }
    // Between two parts of the body, from some slice on, there is only air.
    assert_healthy(&doctor(study(20..30, 20..40).path()));
}

/// The first rows of one slice of a CT without a zero, between two that have
/// them. The air of a CT is -1024, and the first byte of that number is zero.
#[test]
fn black_rows_at_the_top_of_one_slice_are_lost_data() {
    const HEIGHT: usize = 200;
    const WIDTH: usize = 64;
    let study = |black: &dyn Fn(usize) -> usize| {
        let dir = TempDir::new("zero-top");
        for z in 0..40 {
            let mut spec = slice(z);
            (spec.rows, spec.cols) = (HEIGHT as u16, WIDTH as u16);
            spec.pixel_representation = 1;
            spec.intercept = 0.0;
            spec.samples = (0..HEIGHT * WIDTH)
                .map(|at| match at % WIDTH {
                    0..4 => -1024,
                    _ => 40 + ((at * 31 + z * 17) % 90) as i32,
                })
                .collect();
            spec.samples[..black(z) * WIDTH].fill(0);
            dir.write(&format!("IM{z}"), &image_bytes(&spec));
        }
        doctor(dir.path())
    };
    // A twentieth of the picture, and less than a fifth.
    for rows in [10, 39] {
        let json = study(&|z| if z == 20 { rows } else { 0 });
        assert_eq!(problems(&json), ["defect lost_data"], "{rows}");
        assert_eq!(the_series(&json)["issues"][0]["count"], 1);
    }
    // Less than that, black in all of them, from one on, or more in each.
    assert_healthy(&study(&|z| if z == 20 { 9 } else { 0 }));
    assert_healthy(&study(&|_| 39));
    assert_healthy(&study(&|z| if z < 20 { 0 } else { 39 }));
    assert_healthy(&study(&|z| z));
}

/// Keeps anyone else from listing a folder while the result lives.
#[cfg(windows)]
fn locked(folder: &std::path::Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(folder)
        .expect("lock folder")
}

/// A series with a folder that cannot be read may lack images.
#[test]
#[cfg(windows)]
fn a_series_is_not_listed_with_a_folder_that_cannot_be_read() {
    let dir = TempDir::new("locked-folder");
    for z in 0..30 {
        let folder = if z < 20 { "A" } else { "B" };
        dir.write(&format!("{folder}/IM{z}"), &image_bytes(&slice(z)));
    }
    let lock = locked(&dir.path().join("B"));
    assert!(std::fs::read_dir(dir.path().join("B")).is_err());
    let listed = series_json(dir.path());
    assert_eq!(listed["series"], serde_json::json!([]), "{listed}");
    assert!(listed["skipped"].to_string().contains("unreadable"));
    let folder = dir_arg(dir.path());
    let probe = ["probe", &folder, "--series", SERIES, "--voxel", "3,2,10"];
    assert_eq!(exit_code(&probe), Some(1));
    drop(lock);
    assert_eq!(exit_code(&probe), Some(0));
}

/// What a system keeps in a drive is not part of the copy.
#[test]
fn series_leaves_out_the_folders_of_the_system() {
    let dir = TempDir::new("system-folder");
    for z in 0..30 {
        let folder = if z < 20 { "A" } else { ".Trashes/501" };
        dir.write(&format!("{folder}/IM{z}"), &image_bytes(&slice(z)));
    }
    let listed = series_json(dir.path());
    assert_eq!(listed["series"][0]["slices"], 20, "{listed}");
}
