//! `trasluz nifti`: each voxel where it was in the patient and with its value,
//! read by the places of the standard and not by the code of the program.

mod common;

use std::path::Path;
use std::process::Output;

use common::cli::{dir_arg, trasluz};
use common::color::{ColorSpec, picture};
use common::gunzip::gunzip;
use common::nifti::Nifti;
use common::*;
use serde_json::Value;

const SERIES: &str = "1.2.826.0.1.3680043.8.498.960.1";
const ROWS: u16 = 4;
const COLS: u16 = 6;
/// Column, row and slice of the only voxel that is not like the others.
const LANDMARK: [usize; 3] = [4, 1, 2];
const LANDMARK_VALUE: i32 = 1000;

type Vector = [f64; 3];

fn save(dir: &Path, out: &Path, more: &[&str]) -> Output {
    let mut args = vec!["nifti".to_string(), dir_arg(dir)];
    args.extend(["--series", SERIES, "--out"].map(str::to_string));
    args.push(dir_arg(out));
    args.extend(more.iter().map(|one| one.to_string()));
    trasluz(&args)
}

fn saved(dir: &TempDir) -> (Nifti, Value) {
    let out = TempDir::new("nifti-out");
    let path = out.path().join("one.nii");
    let output = save(dir.path(), &path, &[]);
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    let summary = serde_json::from_slice(&output.stdout).expect("a summary in JSON");
    (Nifti::read(&path), summary)
}

/// A slice, with the landmark if it is in this one.
fn slice(at: usize, iop: [f64; 6], ipp: Vector) -> ImageSpec {
    let mut samples = vec![10; usize::from(ROWS) * usize::from(COLS)];
    if at == LANDMARK[2] {
        samples[LANDMARK[1] * usize::from(COLS) + LANDMARK[0]] = LANDMARK_VALUE;
    }
    let mut spec = ImageSpec::new(SERIES, ROWS, COLS, samples);
    spec.iop = iop;
    spec.ipp = ipp;
    // Between rows, and between columns.
    spec.spacing = [2.0, 0.5];
    spec.instance_number = at as i32 + 1;
    spec
}

fn write(dir: &TempDir, at: usize, spec: &ImageSpec) {
    dir.write(&format!("{at:03}.dcm"), &image_bytes(spec));
}

fn assert_near(got: Vector, expected: Vector, most: f64, what: &str) {
    let near = got
        .iter()
        .zip(expected)
        .all(|(one, other)| (one - other).abs() < most);
    assert!(near, "{what}: {got:?} and not {expected:?}");
}

fn landmark(file: &Nifti) -> [usize; 3] {
    let values = file.values();
    let mut there = (0..values.len()).filter(|at| values[*at] == f64::from(LANDMARK_VALUE));
    let at = there.next().expect("the landmark");
    assert_eq!(there.next(), None);
    let [nx, ny, _] = file.size;
    [at % nx, at / nx % ny, at / nx / ny]
}

/// The point of the landmark is worked out here from the DICOM standard, towards
/// left, back and head. A wrong sign would swap left and right with nobody
/// seeing it.
#[test]
fn a_point_of_the_patient_stays_where_it_was() {
    let (sin, cos) = 0.35_f64.sin_cos();
    let axial = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let coronal = [1.0, 0.0, 0.0, 0.0, 0.0, -1.0];
    let sagittal = [0.0, 1.0, 0.0, 0.0, 0.0, -1.0];
    let face_down = [-1.0, 0.0, 0.0, 0.0, -1.0, 0.0];
    let oblique = [cos, sin, 0.0, -sin, cos, 0.0];
    for (what, iop, step) in [
        ("axial", axial, [0.0, 0.0, 3.0]),
        ("axial, downwards", axial, [0.0, 0.0, -3.0]),
        ("coronal", coronal, [0.0, 3.0, 0.0]),
        ("sagittal", sagittal, [3.0, 0.0, 0.0]),
        ("face down", face_down, [0.0, 0.0, 3.0]),
        ("oblique", oblique, [0.0, 0.0, 3.0]),
    ] {
        let dir = TempDir::new("nifti-place");
        let first = [-31.0, 47.0, 112.0];
        let origin = |at: usize| -> Vector {
            std::array::from_fn(|axis| first[axis] + step[axis] * at as f64)
        };
        for at in 0..5 {
            write(&dir, at, &slice(at, iop, origin(at)));
        }
        let [col, row, at] = LANDMARK;
        let point: Vector = std::array::from_fn(|axis| {
            origin(at)[axis] + iop[axis] * 0.5 * col as f64 + iop[axis + 3] * 2.0 * row as f64
        });
        let expected = [-point[0], -point[1], point[2]];
        let (file, summary) = saved(&dir);
        let voxel = landmark(&file);
        assert_eq!(voxel[..2], LANDMARK[..2], "{what}");
        assert_near(file.by_matrix(voxel), expected, 1e-5, what);
        // It has three of its four numbers, and the other one is worked out: in
        // half a turn, with the digits of the file, it is some 0.0003 and not 0.
        assert_near(file.by_quaternion(voxel), expected, 5e-3, what);
        assert_eq!((file.short(252), file.short(254)), (1, 1), "{what}");
        assert_eq!(summary["size"], serde_json::json!([6, 4, 5]));
        assert_eq!(summary["straight"], true);
    }
}

fn straight(at: usize) -> ImageSpec {
    let iop = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    slice(at, iop, [0.0, 0.0, 3.0 * at as f64])
}

#[test]
fn the_values_are_those_of_the_images() {
    // With and without sign, and one scale for all: the bits stay as they are.
    for (signed, low, kind) in [(1, -900, 4), (0, 60_000, 512)] {
        let dir = TempDir::new("nifti-values");
        for at in 0..3 {
            let mut spec = straight(at);
            spec.pixel_representation = signed;
            spec.samples[0] = low;
            (spec.slope, spec.intercept) = (0.5, -100.0);
            write(&dir, at, &spec);
        }
        let (file, _) = saved(&dir);
        assert_eq!(file.short(70), kind);
        let values = file.values();
        assert_eq!(values[0], f64::from(low) * 0.5 - 100.0);
        assert_eq!(values[1], -95.0);
    }
    // Each slice with its own, as in PET: worked out.
    let dir = TempDir::new("nifti-scales");
    for at in 0..3 {
        let mut spec = straight(at);
        spec.slope = 0.25 * (at + 1) as f64;
        write(&dir, at, &spec);
    }
    let (file, summary) = saved(&dir);
    assert_eq!(file.short(70), 16);
    assert_eq!(summary["datatype"], "float32");
    let values = file.values();
    let each = usize::from(ROWS) * usize::from(COLS);
    assert_eq!([0, 1, 2].map(|at| values[at * each]), [2.5, 5.0, 7.5]);
}

/// The same file, only smaller, by a reader that shares nothing with what wrote it.
#[test]
fn compressed_it_is_the_same_file() {
    // Large enough for several pieces, with noise, steps and nothing at all: each
    // goes in its own way.
    let (rows, cols) = (256, 300);
    let mut state = 11u32;
    let mut noise = |bits: u32| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> (32 - bits)) as i32
    };
    let dir = TempDir::new("nifti-gzip");
    for at in 0..12 {
        let mut spec = straight(at);
        (spec.rows, spec.cols) = (rows, cols);
        spec.samples = (0..i32::from(rows) * i32::from(cols))
            .map(|pixel| match at {
                0..4 => noise(16),
                4..7 => 1000 + noise(5),
                7..9 => pixel / 300 * 7,
                _ => 0,
            })
            .collect();
        write(&dir, at, &spec);
    }
    let out = TempDir::new("nifti-gzip-out");
    let kept = |name: &str| {
        let path = out.path().join(name);
        let output = save(dir.path(), &path, &[]);
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "{said}");
        (std::fs::read(path).expect("the file"), output.stdout, said)
    };
    let plain = kept("one.nii");
    let packed = kept("one.nii.gz");
    assert!(gunzip(&packed.0) == plain.0);
    assert_eq!((&packed.1, &packed.2), (&plain.1, &plain.2));
    assert_eq!(
        Nifti::of(gunzip(&packed.0)).size,
        [usize::from(cols), usize::from(rows), 12]
    );
    // A third of it is noise, that nothing makes smaller.
    let part = packed.0.len() as f64 / plain.0.len() as f64;
    assert!((0.33..0.5).contains(&part), "{part}");
    // Always the same, and with the name in any case. Nor does it say the name.
    assert!(kept("OTHER.NII.GZ").0 == packed.0);
}

/// What does not fit is not saved, and nobody is left with half a file.
#[test]
fn what_the_file_could_not_tell_is_refused() {
    let gap = TempDir::new("nifti-gap");
    for at in [0, 1, 2, 4, 5] {
        write(&gap, at, &straight(at));
    }
    let one = TempDir::new("nifti-one");
    write(&one, 0, &straight(0));
    let color = TempDir::new("nifti-color");
    let mut painted = ColorSpec::new(4, 4, picture(4, 4, 1));
    painted.series = SERIES.to_string();
    color.write("a.dcm", &painted.bytes());
    let good = TempDir::new("nifti-good");
    for at in 0..3 {
        write(&good, at, &straight(at));
    }
    for (dir, name, why) in [
        (&gap, "a.nii", "some slice is missing"),
        (&one, "a.nii", "two slices or more"),
        (&color, "a.nii", "in greyscale"),
        (&gap, "a.nii.gz", "some slice is missing"),
        (&good, "a", "must end in .nii"),
        (&good, "a.gz", "in .nii.gz"),
        (&good, "nii.gz", "in .nii.gz"),
        (&good, "a.nii.zip", "in .nii.gz"),
    ] {
        let out = TempDir::new("nifti-refused");
        let path = out.path().join(name);
        let output = save(dir.path(), &path, &[]);
        let said = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{said}");
        assert!(said.contains(why), "{said}");
        assert!(output.stdout.is_empty());
        assert!(!path.exists());
    }
    // In each language it is said in its own way.
    let mut all: Vec<String> = ["en", "es", "fr", "de", "pt", "it"]
        .map(|lang| {
            let output = save(gap.path(), Path::new("a.nii"), &["--lang", lang]);
            String::from_utf8(output.stderr).unwrap()
        })
        .to_vec();
    assert!(all.iter().all(|said| said.contains("NIfTI")), "{all:?}");
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 6);
}

#[test]
fn nothing_in_the_file_says_whose_it_is() {
    let dir = TempDir::new("nifti-whose");
    let texts = [
        ((0x0008, 0x0020), "DA", "20240131"),
        ((0x0008, 0x0080), "LO", "CLINICA NORTE"),
        ((0x0008, 0x103E), "LO", "CRANEO GARCIA"),
        ((0x0010, 0x0010), "PN", "GARCIA^JUANA"),
        ((0x0010, 0x0020), "LO", "HC-778899"),
    ];
    for at in 0..3 {
        let mut spec = straight(at);
        for (tag, vr, text) in texts {
            extra_text(&mut spec, tag, vr, text);
        }
        write(&dir, at, &spec);
    }
    let (file, summary) = saved(&dir);
    let all = String::from_utf8_lossy(&file.bytes).into_owned() + &summary.to_string();
    for (_, _, text) in texts {
        assert!(!all.contains(text), "{text}");
    }
    assert!(!all.contains(SERIES));
    // Of all that is text, only the name of the program.
    let program = concat!("Trasluz ", env!("CARGO_PKG_VERSION"));
    assert!(file.bytes[148..228].starts_with(program.as_bytes()));
    for part in [4..40, 148 + program.len()..252, 328..344] {
        assert!(file.bytes[part].iter().all(|byte| *byte == 0));
    }
}
