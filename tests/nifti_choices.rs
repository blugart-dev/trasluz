//! `trasluz nifti` with what a NIfTI file cannot tell as it is: a tilted
//! scanner, the scale of Philips and a slope of zero. Nothing of it is decided
//! in silence.

mod common;

use std::path::Path;
use std::process::Output;

use common::cli::{dir_arg, series_json, trasluz};
use common::nifti::Nifti;
use common::*;
use serde_json::{Value, json};

const SERIES: &str = "1.2.826.0.1.3680043.8.498.961.1";
const ROWS: usize = 8;
const COLS: usize = 6;
/// Between rows, between columns and between slices.
const ROW_MM: f64 = 2.0;
const COL_MM: f64 = 0.5;
const SLICE_MM: f64 = 3.0;
const SLICES: usize = 5;

type Vector = [f64; 3];

fn save(dir: &Path, out: &Path, more: &[&str]) -> Output {
    let mut args = vec!["nifti".to_string(), dir_arg(dir)];
    args.extend(["--series", SERIES, "--out"].map(str::to_string));
    args.push(dir_arg(out));
    args.extend(more.iter().map(|one| one.to_string()));
    trasluz(&args)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The file, what is said of it in JSON, and the rest that is said.
fn saved(dir: &TempDir, more: &[&str]) -> (Nifti, Value, String) {
    let out = TempDir::new("choices-out");
    let path = out.path().join("one.nii");
    let output = save(dir.path(), &path, more);
    let said = text(&output.stderr);
    assert!(output.status.success(), "{said}");
    let summary = serde_json::from_slice(&output.stdout).expect("a summary in JSON");
    (Nifti::read(&path), summary, said)
}

/// It is not saved, and this is said.
fn refused(dir: &TempDir, more: &[&str]) -> String {
    let out = TempDir::new("choices-refused");
    let path = out.path().join("one.nii");
    let output = save(dir.path(), &path, more);
    let said = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{more:?}: {said}");
    assert!(output.stdout.is_empty() && !path.exists(), "{more:?}");
    said
}

fn dot(a: Vector, b: Vector) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// A stack whose slices lean this many degrees against the way from one to the
/// next, and what there is in each place of the patient: a value that changes
/// evenly along the three axes, so that a point between two is known without a
/// doubt.
struct Leaning {
    row: Vector,
    col: Vector,
    step: Vector,
}

impl Leaning {
    fn new(degrees: f64, side: f64) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Self {
            row: [1.0, 0.0, 0.0],
            col: [0.0, cos, sin],
            step: [side, 0.0, SLICE_MM],
        }
    }

    fn origin(&self, slice: usize) -> Vector {
        std::array::from_fn(|axis| [-20.0, 30.0, 5.0][axis] + self.step[axis] * slice as f64)
    }

    fn value(point: Vector) -> f64 {
        100.0 + 3.0 * point[0] + 2.0 * point[1] - point[2]
    }

    /// Column and row, with decimals, of a point of this slice.
    fn within(&self, point: Vector, slice: usize) -> [f64; 2] {
        let origin = self.origin(slice);
        let away = std::array::from_fn(|axis| point[axis] - origin[axis]);
        [dot(away, self.row) / COL_MM, dot(away, self.col) / ROW_MM]
    }

    fn write(&self) -> TempDir {
        let dir = TempDir::new("choices-tilt");
        for slice in 0..SLICES {
            let origin = self.origin(slice);
            let samples = (0..ROWS * COLS).map(|at| {
                let (col, row) = ((at % COLS) as f64, (at / COLS) as f64);
                let point = std::array::from_fn(|axis| {
                    origin[axis] + self.row[axis] * COL_MM * col + self.col[axis] * ROW_MM * row
                });
                (Self::value(point) / 0.01).round() as i32
            });
            let mut spec = ImageSpec::new(SERIES, ROWS as u16, COLS as u16, samples.collect());
            [spec.iop[0], spec.iop[1], spec.iop[2]] = self.row;
            [spec.iop[3], spec.iop[4], spec.iop[5]] = self.col;
            spec.ipp = origin;
            spec.spacing = [ROW_MM, COL_MM];
            spec.slope = 0.01;
            spec.instance_number = slice as i32 + 1;
            dir.write(&format!("{slice:03}.dcm"), &image_bytes(&spec));
        }
        dir
    }
}

/// ITK does not open a file whose axes are not at right angles, and others show
/// a leaning head. So whoever saves it says which of the two they want.
#[test]
fn a_tilted_scanner_is_not_saved_without_saying_how() {
    let dir = Leaning::new(20.0, 0.0).write();
    let mut all = Vec::new();
    for lang in ["en", "es", "fr", "de", "pt", "it"] {
        let said = refused(&dir, &["--lang", lang]);
        for part in ["20", "ITK", "--tilt resample", "--tilt matrix"] {
            assert!(said.contains(part), "{lang}, {part}: {said}");
        }
        all.push(said);
    }
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 6);
    let said = refused(&dir, &["--tilt", "half"]);
    assert!(said.contains("--tilt") && said.contains("half"), "{said}");
}

#[test]
fn a_tilted_scanner_may_be_told_only_in_the_matrix() {
    let tilted = Leaning::new(20.0, 0.0);
    let (file, summary, said) = saved(&tilted.write(), &["--tilt", "matrix"]);
    // A quaternion cannot say it, and one that is almost right would be taken
    // for good.
    assert_eq!((file.short(252), file.short(254)), (0, 1));
    assert_eq!(summary["straight"], false);
    assert_eq!(summary["resampled"], false);
    assert!((summary["gantry_tilt_deg"].as_f64().unwrap().abs() - 20.0).abs() < 1e-3);
    assert_eq!(file.size, [COLS, ROWS, SLICES]);
    for voxel in [[0, 0, 0], [3, 5, 2], [5, 7, 4]] {
        let [x, y, z] = file.by_matrix(voxel);
        let there = tilted.within([-x, -y, z], voxel[2]);
        assert!((there[0] - voxel[0] as f64).abs() < 1e-3, "{there:?}");
        assert!((there[1] - voxel[1] as f64).abs() < 1e-3, "{there:?}");
    }
    // Who opens it with ITK finds out why it does not open.
    assert!(said.contains("ITK"), "{said}");
    assert!(summary["warnings"].to_string().contains("ITK"), "{summary}");
}

/// Each value of the new file is the one that was there, and where nothing was
/// taken there is the lowest one and not something made up.
#[test]
fn a_tilted_scanner_may_be_made_straight() {
    for (what, degrees, side) in [
        ("forwards", 20.0, 0.0),
        ("backwards", -20.0, 0.0),
        ("sideways", 0.0, 0.7),
        ("both, and back", 12.0, -0.4),
    ] {
        let tilted = Leaning::new(degrees, side);
        let (file, summary, _) = saved(&tilted.write(), &["--tilt", "resample"]);
        assert_eq!((file.short(252), file.short(254)), (1, 1), "{what}");
        assert_eq!(summary["straight"], true, "{what}");
        assert_eq!(summary["resampled"], true, "{what}");
        assert_eq!(summary["datatype"], "float32", "{what}");
        assert_eq!(file.size[2], SLICES);
        assert!(file.size[0] >= COLS && file.size[1] >= ROWS, "{what}");
        assert!(file.size[0] * file.size[1] > COLS * ROWS, "{what}");
        let fill = summary["fill_value"].as_f64().unwrap();
        let values = file.values();
        let lowest = values.iter().copied().fold(f64::INFINITY, f64::min);
        assert!((fill - lowest).abs() < 1e-3, "{what}: {fill} {lowest}");
        let (mut inside, mut outside) = (0, 0);
        for (at, value) in values.iter().enumerate() {
            let [nx, ny, _] = file.size;
            let voxel = [at % nx, at / nx % ny, at / nx / ny];
            let [x, y, z] = file.by_matrix(voxel);
            for (one, other) in file.by_quaternion(voxel).into_iter().zip([x, y, z]) {
                // Its first number is worked out, with few digits in half a turn.
                assert!((one - other).abs() < 2e-2, "{what}: {one} {other}");
            }
            let point = [-x, -y, z];
            let there = tilted.within(point, voxel[2]);
            let last = [COLS as f64 - 1.0, ROWS as f64 - 1.0];
            let all = |test: &dyn Fn(f64, f64) -> bool| (0..2).all(|i| test(there[i], last[i]));
            if all(&|at, last| (-1e-3..=last + 1e-3).contains(&at)) {
                inside += 1;
                let expected = Leaning::value(point);
                assert!(
                    (value - expected).abs() < 0.02,
                    "{what} {voxel:?}: {value} and not {expected}"
                );
            } else if !all(&|at, last| (-0.51..=last + 0.51).contains(&at)) {
                outside += 1;
                assert_eq!(*value as f32, fill as f32, "{what} {voxel:?}");
            }
        }
        // Nearly all that was taken is there.
        assert!(inside >= SLICES * (COLS - 1) * (ROWS - 1), "{what}");
        assert!(outside > 0, "{what}");
    }
}

/// Positions that nobody has would ask for a file as large as they are far apart.
#[test]
fn slices_that_lean_beyond_reason_are_not_moved() {
    // Some thirty thousand columns, and more than any number holds.
    for away in [[3700.0, 14000.0], [1e9, 0.0], [0.0, 1e15]] {
        let mut stack = Leaning::new(0.0, away[0]);
        stack.step[1] = away[1];
        let said = refused(&stack.write(), &["--tilt", "resample"]);
        assert!(said.contains("too large"), "{away:?}: {said}");
    }
}

/// The hundredths of a millimetre of a position that was rounded are not a tilt,
/// and in one that is not tilted there is nothing to choose.
#[test]
fn a_position_with_few_decimals_is_no_tilt() {
    for (side, more) in [
        (0.0, &[][..]),
        (0.0, &["--tilt", "resample"]),
        (0.0, &["--tilt", "matrix"]),
        (0.02, &[]),
    ] {
        let stack = Leaning::new(0.0, side);
        let (file, summary, said) = saved(&stack.write(), more);
        assert_eq!(summary["straight"], true, "{side}");
        assert_eq!(summary["resampled"], false, "{side}");
        assert_eq!((file.short(252), file.short(254)), (1, 1));
        assert!(!said.contains("ITK"), "{said}");
        let worst = summary["largest_error_mm"].as_f64().unwrap();
        let expected = side * (SLICES - 1) as f64;
        assert!(
            (worst - expected).abs() < 1e-6,
            "{worst} and not {expected}"
        );
        assert_eq!(file.real(280 + 8), 0.0, "straight up");
    }
}

fn slice(at: usize, slope: f64, intercept: f64) -> ImageSpec {
    let samples = (0..24).map(|p| p * 10 + at as i32).collect();
    let mut spec = ImageSpec::new(SERIES, 4, 6, samples);
    spec.modality = "MR".to_string();
    spec.ipp = [0.0, 0.0, 3.0 * at as f64];
    spec.instance_number = at as i32 + 1;
    (spec.slope, spec.intercept) = (slope, intercept);
    spec
}

const PHILIPS: &str = "Philips MR Imaging DD 001";

/// The scale of the maker: its slope and its intercept.
fn philips(maker: &str, scale: Option<f32>, intercept: Option<f32>) -> Vec<Vec<u8>> {
    let real = |tag, value: f32| explicit_elem(tag, "FL", &value.to_le_bytes());
    let mut elements = vec![explicit_elem((0x2005, 0x0010), "LO", maker.as_bytes())];
    elements.extend(intercept.map(|value| real((0x2005, 0x100D), value)));
    elements.extend(scale.map(|value| real((0x2005, 0x100E), value)));
    elements
}

fn series(images: impl IntoIterator<Item = ImageSpec>) -> TempDir {
    let dir = TempDir::new("choices-scale");
    for (at, spec) in images.into_iter().enumerate() {
        dir.write(&format!("{at:03}.dcm"), &image_bytes(&spec));
    }
    dir
}

const SCALE: &[&str] = &["--scale", "philips"];

/// The standard value is what is saved, and that there is another one is said:
/// with a scale for each slice, those of two slices cannot be compared.
#[test]
fn the_scale_of_philips_is_told_and_used_if_asked() {
    // The stored value less 50, over 0.01 or 0.02.
    let scales = [0.01_f32, 0.01, 0.02];
    let dir = series((0..3).map(|at| {
        let mut spec = slice(at, 2.0, -100.0);
        spec.extra_elements = philips(PHILIPS, Some(scales[at]), Some(50.0));
        spec
    }));
    let (file, summary, said) = saved(&dir, &[]);
    assert_eq!(summary["values"], "standard");
    let values = file.values();
    let stored = |slice: usize, at: usize| (at * 10 + slice) as f64;
    for (slice, at) in [(0, 0), (1, 7), (2, 23)] {
        assert_eq!(values[slice * 24 + at], stored(slice, at) * 2.0 - 100.0);
    }
    for text in [said, summary["warnings"].to_string()] {
        assert!(text.contains("(2005,100E)"), "{text}");
        assert!(text.contains("compare"), "{text}");
    }
    // Whoever lists the series knows it too.
    let listed = series_json(dir.path());
    let warnings = listed["series"][0]["warnings"].to_string();
    assert!(warnings.contains("(2005,100E)"), "{listed}");

    let (file, summary, said) = saved(&dir, SCALE);
    assert_eq!(summary["values"], "philips");
    // What was true of the others is not said of these.
    assert!(said.contains("floating point") && !said.contains("second scale"));
    assert!(!said.contains("do not compare"), "{said}");
    let values = file.values();
    for (slice, at) in [(0, 0), (1, 7), (2, 23)] {
        let expected = (stored(slice, at) - 50.0) / f64::from(scales[slice]);
        let got = values[slice * 24 + at];
        assert!((got - expected).abs() < 1e-2, "{got} and not {expected}");
    }
}

/// With the same scale in all of them, or without the public one, as in the older
/// files of Philips.
#[test]
fn one_scale_for_all_keeps_the_stored_bits() {
    let images = (0..3).map(|at| {
        let mut spec = slice(at, 1.0, 0.0);
        spec.extra_elements = philips(PHILIPS, Some(0.25), Some(0.0));
        spec
    });
    let dir = TempDir::new("choices-old");
    let none = [TAG_RESCALE_INTERCEPT, TAG_RESCALE_SLOPE].map(|tag| (tag, Vec::new()));
    for (at, spec) in images.enumerate() {
        let bytes = image_bytes_with_tag_replacements(&spec, &none);
        dir.write(&format!("{at:03}.dcm"), &bytes);
    }
    let (_, summary, said) = saved(&dir, &[]);
    assert!(said.contains("(2005,100E)"), "{said}");
    assert!(!said.contains("compare"), "{said}");
    assert_eq!(summary["scl_slope"], 1.0);
    let (file, summary, _) = saved(&dir, SCALE);
    assert_eq!(summary["datatype"], "uint16");
    assert_eq!(summary["scl_slope"], 4.0);
    assert_eq!(file.values()[25], 11.0 * 4.0);
}

/// In a file with many images each frame has its own, in a private sequence with
/// other things that are not those of the frame.
#[test]
fn each_frame_of_an_enhanced_file_has_its_scale() {
    let real = |tag, value: f32| explicit_elem(tag, "FL", &value.to_le_bytes());
    let one = |tag, elements: &[Vec<u8>]| {
        sequence_explicit(tag, &[item_defined(&elements.concat())], false)
    };
    let place = |z: f64| explicit_elem(TAG_IPP, "DS", ds_multi(&[0.0, 0.0, z]).as_bytes());
    let scales = [0.5_f32, 0.25, 0.125];
    let frames: Vec<Vec<u8>> = (0..3)
        .map(|at| {
            let private = [
                place(99.0),
                explicit_elem((0x2005, 0x0010), "LO", PHILIPS.as_bytes()),
                real((0x2005, 0x100D), 0.0),
                real((0x2005, 0x100E), scales[at]),
            ];
            item_defined(
                &[
                    one((0x0020, 0x9113), &[place(3.0 * at as f64)]),
                    one((0x2005, 0x140F), &private),
                ]
                .concat(),
            )
        })
        .collect();
    let mut spec = slice(0, 1.0, 0.0);
    spec.samples = (0..72).collect();
    spec.number_of_frames = Some(3);
    spec.extra_elements = vec![sequence_explicit((0x5200, 0x9230), &frames, true)];
    let mut deflated = file_meta("1.2.840.10008.1.2.1.99");
    deflated.extend(common::doctor::deflate_stored(&image_dataset_bytes(&spec)));
    for bytes in [image_bytes(&spec), deflated] {
        let dir = TempDir::new("choices-enhanced");
        dir.write("all.dcm", &bytes);
        let (_, _, said) = saved(&dir, &[]);
        assert!(said.contains("(2005,100E)"), "{said}");
        let (file, summary, _) = saved(&dir, SCALE);
        assert_eq!(summary["size"], json!([6, 4, 3]));
        assert_eq!(summary["spacing_mm"], json!([1.0, 1.0, 3.0]));
        let values = file.values();
        for (at, value) in values.iter().enumerate() {
            assert_eq!(*value, at as f64 / f64::from(scales[at / 24]));
        }
    }
}

/// If the two are the same there is nothing to tell.
#[test]
fn a_scale_that_changes_nothing_is_not_told() {
    let dir = series((0..3).map(|at| {
        let mut spec = slice(at, 1.0, 0.0);
        spec.extra_elements = philips(PHILIPS, Some(1.0), Some(0.0));
        spec
    }));
    let (_, summary, said) = saved(&dir, &[]);
    assert_eq!(said, "");
    assert_eq!(summary["warnings"], json!([]));
}

#[test]
fn a_scale_of_philips_with_a_doubt_is_not_used() {
    let usual = (PHILIPS, Some(0.01), Some(50.0));
    for (what, odd, told) in [
        ("without it", (PHILIPS, None, Some(50.0)), true),
        ("without its intercept", (PHILIPS, Some(0.01), None), true),
        ("zero", (PHILIPS, Some(0.0), Some(50.0)), true),
        ("below zero", (PHILIPS, Some(-0.01), Some(50.0)), true),
        ("no number", (PHILIPS, Some(f32::NAN), Some(50.0)), true),
        // The public one says 50.
        (
            "against the public one",
            (PHILIPS, Some(0.01), Some(9.0)),
            true,
        ),
        (
            "of another maker",
            ("ACME MR 001", Some(0.01), Some(50.0)),
            true,
        ),
    ] {
        let dir = series((0..3).map(|at| {
            let (maker, scale, intercept) = if at == 1 { odd } else { usual };
            let mut spec = slice(at, 2.0, -100.0);
            spec.extra_elements = philips(maker, scale, intercept);
            spec
        }));
        let said = refused(&dir, SCALE);
        assert!(said.contains("Philips"), "{what}: {said}");
        // The usual way is still there.
        let (_, _, said) = saved(&dir, &[]);
        assert_eq!(said.contains("(2005,100E)"), told, "{what}: {said}");
    }
    let plain = series((0..3).map(|at| slice(at, 2.0, -100.0)));
    let mut all: Vec<String> = ["en", "es", "fr", "de", "pt", "it"]
        .map(|lang| refused(&plain, &[SCALE, &["--lang", lang]].concat()))
        .to_vec();
    assert!(all.iter().all(|said| said.contains("Philips")), "{all:?}");
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 6);
    let said = refused(&plain, &["--scale", "mine"]);
    assert!(said.contains("--scale") && said.contains("mine"), "{said}");
    let (_, summary, _) = saved(&plain, &["--scale", "standard"]);
    assert_eq!(summary["values"], "standard");
}

/// A file that is there may be the work of a day: it goes only if somebody says so.
#[test]
fn a_file_that_is_there_is_not_replaced_unless_asked() {
    let dir = series((0..3).map(|at| slice(at, 1.0, 0.0)));
    let out = TempDir::new("choices-there");
    for name in ["one.nii", "one.nii.gz"] {
        let path = out.path().join(name);
        let first = save(dir.path(), &path, &[]);
        assert!(first.status.success(), "{}", text(&first.stderr));
        let good = std::fs::read(&path).unwrap();
        std::fs::write(&path, "mine").unwrap();
        let mut all = Vec::new();
        for lang in ["en", "es", "fr", "de", "pt", "it"] {
            for more in [&[][..], &["--force=false"]] {
                let output = save(dir.path(), &path, &[&["--lang", lang], more].concat());
                let said = text(&output.stderr);
                assert_eq!(output.status.code(), Some(1), "{lang}: {said}");
                assert!(output.stdout.is_empty(), "{lang}");
                assert!(said.contains(name) && said.contains("--force"), "{said}");
                assert_eq!(std::fs::read(&path).unwrap(), b"mine", "{lang}");
                all.push(said);
            }
        }
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 6);
        // Anywhere among the options, as it takes no value.
        for more in [&["--force"][..], &["--force", "--scale", "standard"]] {
            std::fs::write(&path, "mine").unwrap();
            let output = save(dir.path(), &path, more);
            assert!(output.status.success(), "{}", text(&output.stderr));
            assert_eq!(std::fs::read(&path).unwrap(), good);
        }
    }
    // It is known before the series is read, but not before what is wrong in the order.
    let path = out.path().join("one.nii");
    let said = text(&save(dir.path(), &path, &["--force", "--force"]).stderr);
    assert!(said.contains("--force"), "{said}");
    let said = text(&save(dir.path(), &path, &["--force=maybe"]).stderr);
    assert!(said.contains("--force"), "{said}");
    // Nor does it make the folder of a name, or take one for a file.
    let folder = out.path().join("folder.nii");
    std::fs::create_dir(&folder).unwrap();
    for more in [&[][..], &["--force"]] {
        let output = save(dir.path(), &folder, more);
        assert_eq!(output.status.code(), Some(1));
        assert!(text(&output.stderr).contains("could not write"));
        assert!(folder.is_dir());
    }
    // Another name of an image of the study: the image is not written.
    let image = std::fs::read_dir(dir.path()).unwrap().next().unwrap();
    let image = image.unwrap().path();
    let before = std::fs::read(&image).unwrap();
    let linked = out.path().join("linked.nii");
    std::fs::hard_link(&image, &linked).unwrap();
    assert!(save(dir.path(), &linked, &["--force"]).status.success());
    assert!(std::fs::read(&image).unwrap() == before);
    assert!(std::fs::read(&linked).unwrap() != before);
    // Nothing else is left there.
    let parts = std::fs::read_dir(out.path()).unwrap().map(Result::unwrap);
    let mut parts = parts.map(|entry| entry.file_name().into_string().unwrap());
    assert!(parts.all(|name| name.contains(".nii")));
    // New with it is as new without it, and the other commands do not know it.
    let new = out.path().join("new.nii");
    assert!(save(dir.path(), &new, &["--force"]).status.success());
    let mut probe = vec!["probe".to_string(), dir_arg(dir.path())];
    probe.extend(["--series", SERIES, "--voxel", "0,0,0", "--force"].map(str::to_string));
    let output = trasluz(&probe);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("--force"));
}

/// For NIfTI, a slope of 0 is that there is no scale: the reader would give the
/// stored values.
#[test]
fn a_slope_of_zero_is_worked_out() {
    let dir = series((0..3).map(|at| slice(at, 0.0, 7.0)));
    let (file, summary, said) = saved(&dir, &[]);
    assert_eq!(summary["datatype"], "float32");
    assert_eq!(summary["scl_slope"], 1.0);
    assert!(file.values().iter().all(|value| *value == 7.0));
    assert!(said.contains("RescaleSlope"), "{said}");
}
