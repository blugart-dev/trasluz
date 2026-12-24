mod common;

use std::io::Cursor;
use std::path::Path;
use std::process::{Command, Output};

use common::*;
use serde_json::{Value, json};

fn voxel(args: &[String]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_voxel"))
        .args(args)
        .output()
        .expect("spawn voxel binary")
}

fn s(value: &str) -> String {
    value.to_string()
}

fn dir_arg(dir: &Path) -> String {
    dir.to_str().expect("test temp path is UTF-8").to_string()
}

fn path_arg(path: &Path) -> String {
    path.to_str().expect("test temp path is UTF-8").to_string()
}

fn spec(
    series: &str,
    modality: &str,
    rows: u16,
    cols: u16,
    samples: Vec<i32>,
    spacing: [f64; 2],
    ipp: [f64; 3],
) -> ImageSpec {
    let mut value = ImageSpec::new(series, rows, cols, samples);
    value.modality = modality.to_string();
    value.spacing = spacing;
    value.ipp = ipp;
    value
}

fn decode_png(bytes: &[u8]) -> (u32, u32, png::ColorType, png::BitDepth, Vec<u8>) {
    let decoder = png::Decoder::new(Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("PNG header");
    let buffer_size = reader.output_buffer_size().expect("PNG buffer size");
    let mut buffer = vec![0u8; buffer_size];
    let info = reader.next_frame(&mut buffer).expect("PNG frame");
    buffer.truncate(info.buffer_size());
    (
        info.width,
        info.height,
        info.color_type,
        info.bit_depth,
        buffer,
    )
}

fn assert_error(label: &str, args: &[String]) {
    let output = voxel(args);
    assert!(
        !output.status.success(),
        "{label}: expected non-zero exit, got success; stdout={:?} stderr={:?}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{label}: error must not write stdout, got {:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        !output.stderr.is_empty(),
        "{label}: error must write a message to stderr"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.to_lowercase().contains("panicked"),
        "{label}: stderr exposes a panic: {stderr}"
    );
}

#[test]
fn series_emits_contract_json_for_multiple_series() {
    let dir = TempDir::new("cli_series");
    let a0 = spec(
        "1.2.3.1",
        "CT",
        2,
        3,
        vec![1, 2, 3, 4, 5, 6],
        [0.5, 0.25],
        [0.0, 0.0, 0.0],
    );
    let a1 = spec(
        "1.2.3.1",
        "CT",
        2,
        3,
        vec![7, 8, 9, 10, 11, 12],
        [0.5, 0.25],
        [0.0, 0.0, 2.0],
    );
    let b0 = spec(
        "1.2.3.2",
        "MR",
        1,
        2,
        vec![21, 22],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    let b1 = spec(
        "1.2.3.2",
        "MR",
        1,
        2,
        vec![23, 24],
        [1.0, 1.0],
        [0.0, 0.0, 1.0],
    );
    dir.write("z_last.dcm", &image_bytes(&b1));
    dir.write("y_middle.dcm", &image_bytes(&a1));
    dir.write("x_second.dcm", &image_bytes(&b0));
    dir.write("w_first.dcm", &image_bytes(&a0));

    let output = voxel(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert!(output.stdout.ends_with(b"\n"));

    let text = String::from_utf8(output.stdout.clone()).expect("JSON is UTF-8");
    let parsed: Value = serde_json::from_str(&text).expect("valid JSON");
    let expected = json!({
        "series": [
            {
                "uid": "1.2.3.1",
                "modality": "CT",
                "rows": 2,
                "cols": 3,
                "slices": 2,
                "spacing_mm": [2.0, 0.5, 0.25],
                "warnings": []
            },
            {
                "uid": "1.2.3.2",
                "modality": "MR",
                "rows": 1,
                "cols": 2,
                "slices": 2,
                "spacing_mm": [1.0, 1.0, 1.0],
                "warnings": []
            }
        ]
    });
    assert_eq!(parsed, expected);

    // Contract field order for the first series object.
    let keys = [
        "\"uid\"",
        "\"modality\"",
        "\"rows\"",
        "\"cols\"",
        "\"slices\"",
        "\"spacing_mm\"",
        "\"warnings\"",
    ];
    let first_object_end = text.find("},{\"uid\"").unwrap_or(text.len());
    let first_object = &text[..first_object_end];
    let positions: Vec<usize> = keys
        .iter()
        .map(|key| {
            first_object
                .find(key)
                .unwrap_or_else(|| panic!("missing {key}"))
        })
        .collect();
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "field order wrong: {positions:?} in {text}"
    );
}

#[test]
fn series_reports_missing_slice_warning() {
    let dir = TempDir::new("cli_missing");
    for (index, (z, value)) in [(0.0, 10), (2.0, 20), (6.0, 30), (8.0, 40)]
        .into_iter()
        .enumerate()
    {
        let slice = spec(
            "1.2.3.30",
            "CT",
            1,
            1,
            vec![value],
            [1.0, 1.0],
            [0.0, 0.0, z],
        );
        dir.write(&format!("slice_{index}.dcm"), &image_bytes(&slice));
    }
    let output = voxel(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let series = &parsed["series"][0];
    assert_eq!(series["spacing_mm"], json!([2.0, 1.0, 1.0]));
    let warnings = series["warnings"].as_array().expect("warnings array");
    assert_eq!(warnings.len(), 1);
    assert!(
        warnings[0]
            .as_str()
            .expect("warning string")
            .to_lowercase()
            .contains("missing")
    );
}

#[test]
fn series_empty_directory_is_valid_empty_list() {
    let dir = TempDir::new("cli_empty");
    let output = voxel(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(parsed, json!({"series": []}));
}

#[test]
fn probe_emits_value_and_patient_mm() {
    let dir = TempDir::new("cli_probe");
    let mut s0 = spec(
        "1.2.3.20",
        "CT",
        2,
        2,
        vec![-100, 0, 50, 100],
        [0.75, 0.5],
        [10.0, 20.0, 5.0],
    );
    s0.pixel_representation = 1;
    s0.slope = 2.0;
    s0.intercept = -50.0;
    let mut s1 = spec(
        "1.2.3.20",
        "CT",
        2,
        2,
        vec![-2048, 10, 20, 30],
        [0.75, 0.5],
        [10.0, 20.0, 7.0],
    );
    s1.pixel_representation = 1;
    s1.slope = 0.5;
    s1.intercept = 100.0;
    dir.write("one.dcm", &image_bytes(&s1));
    dir.write("two.dcm", &image_bytes(&s0));

    let output = voxel(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s("1.2.3.20"),
        s("--voxel"),
        s("0,1,1"),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert!(output.stdout.ends_with(b"\n"));
    let text = String::from_utf8(output.stdout.clone()).expect("UTF-8");
    assert!(text.starts_with("{\"value\":"), "stdout: {text}");
    assert!(text.contains(",\"patient_mm\":["), "stdout: {text}");
    let parsed: Value = serde_json::from_str(&text).expect("valid JSON");
    assert_eq!(parsed.as_object().unwrap().len(), 2);
    assert_eq!(parsed["value"].as_f64(), Some(110.0));
    let patient = parsed["patient_mm"].as_array().expect("patient_mm array");
    assert_eq!(patient.len(), 3);
    let expected = [10.0, 20.75, 7.0];
    for (actual, expected) in patient.iter().zip(expected) {
        let actual = actual.as_f64().expect("number");
        assert!(
            (actual - expected).abs() <= 1e-9,
            "expected {expected}, got {actual}"
        );
    }
}

fn mip_volume() -> ImageSpec {
    let mut s0 = spec(
        "1.2.3.10",
        "CT",
        2,
        3,
        vec![10, 120, 30, 40, 50, 60],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    s0.instance_number = 1;
    s0
}

fn mip_volume_second() -> ImageSpec {
    let mut s1 = spec(
        "1.2.3.10",
        "CT",
        2,
        3,
        vec![90, 20, 200, 70, 110, 80],
        [1.0, 1.0],
        [0.0, 0.0, 1.0],
    );
    s1.instance_number = 2;
    s1
}

#[test]
fn slice_and_mip_write_deterministic_png() {
    let dir = TempDir::new("cli_png");
    dir.write("b.dcm", &image_bytes(&mip_volume_second()));
    dir.write("a.dcm", &image_bytes(&mip_volume()));
    let series_uid = "1.2.3.10";
    let slice1 = dir.path().join("slice1.png");
    let slice2 = dir.path().join("slice2.png");
    let axial = dir.path().join("axial.png");
    let mip = dir.path().join("mip.png");

    // Options in a non-contract order are still accepted.
    let output = voxel(&[
        s("slice"),
        dir_arg(dir.path()),
        s("--out"),
        path_arg(&slice1),
        s("--window"),
        s("100,100"),
        s("--index"),
        s("0"),
        s("--plane"),
        s("coronal"),
        s("--series"),
        s(series_uid),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());

    // `--flag=value` forms and contract order.
    let output = voxel(&[
        s("slice"),
        dir_arg(dir.path()),
        format!("--series={series_uid}"),
        s("--plane=coronal"),
        s("--index=0"),
        s("--window=100,100"),
        format!("--out={}", path_arg(&slice2)),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    let png1 = std::fs::read(&slice1).expect("slice1.png");
    let png2 = std::fs::read(&slice2).expect("slice2.png");
    assert_eq!(png1, png2, "PNG bytes must be deterministic");
    let (width, height, color, depth, pixels) = decode_png(&png1);
    assert_eq!((width, height), (3, 2));
    assert_eq!(color, png::ColorType::Grayscale);
    assert_eq!(depth, png::BitDepth::Eight);
    assert_eq!(pixels, vec![102, 0, 255, 0, 179, 0]);

    let output = voxel(&[
        s("slice"),
        dir_arg(dir.path()),
        s("--series"),
        s(series_uid),
        s("--plane"),
        s("axial"),
        s("--index"),
        s("1"),
        s("--window"),
        s("100,100"),
        s("--out"),
        path_arg(&axial),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    let (_, _, _, _, axial_pixels) = decode_png(&std::fs::read(&axial).unwrap());
    assert_eq!(axial_pixels, vec![102, 0, 255, 51, 153, 77]);

    let output = voxel(&[
        s("mip"),
        dir_arg(dir.path()),
        s("--series"),
        s(series_uid),
        s("--plane"),
        s("axial"),
        s("--window"),
        s("100,100"),
        s("--out"),
        path_arg(&mip),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    let (width, height, color, depth, mip_pixels) = decode_png(&std::fs::read(&mip).unwrap());
    assert_eq!((width, height), (3, 2));
    assert_eq!(color, png::ColorType::Grayscale);
    assert_eq!(depth, png::BitDepth::Eight);
    assert_eq!(mip_pixels, vec![102, 179, 255, 51, 153, 77]);
}

#[test]
fn cli_errors_are_nonzero_with_stderr() {
    let dir = TempDir::new("cli_errors");
    dir.write("a.dcm", &image_bytes(&mip_volume()));
    dir.write("b.dcm", &image_bytes(&mip_volume_second()));
    let d = dir_arg(dir.path());
    let uid = "1.2.3.10";
    let good_out = path_arg(&dir.path().join("out.png"));
    let no_parent_out = path_arg(&dir.path().join("missing_parent").join("out.png"));

    let corrupt = TempDir::new("cli_corrupt");
    corrupt.write("bad.dcm", b"not a dicom file");
    let c = dir_arg(corrupt.path());

    let missing_dir = path_arg(&dir.path().join("no_such_directory"));

    let cases: Vec<(&str, Vec<String>)> = vec![
        ("no args", vec![]),
        ("unknown command", vec![s("bogus")]),
        ("series missing dir", vec![s("series")]),
        (
            "series nonexistent dir",
            vec![s("series"), missing_dir.clone()],
        ),
        ("series corrupt file", vec![s("series"), c.clone()]),
        ("series extra arg", vec![s("series"), d.clone(), s("extra")]),
        (
            "slice missing option",
            vec![s("slice"), d.clone(), s("--series"), s(uid)],
        ),
        (
            "slice unknown option",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("0"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
                s("--bogus"),
                s("x"),
            ],
        ),
        (
            "duplicate option",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("0"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
            ],
        ),
        (
            "missing option value",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("0"),
                s("--window"),
                s("100,100"),
                s("--out"),
            ],
        ),
        (
            "bad plane",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial2"),
                s("--index"),
                s("0"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
            ],
        ),
        (
            "bad index",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("abc"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
            ],
        ),
        (
            "negative index",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("-1"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
            ],
        ),
        (
            "out of range index",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("9"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
            ],
        ),
        (
            "bad window",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("0"),
                s("--window"),
                s("0,0"),
                s("--out"),
                good_out.clone(),
            ],
        ),
        (
            "unknown series",
            vec![
                s("probe"),
                d.clone(),
                s("--series"),
                s("9.9.9"),
                s("--voxel"),
                s("0,0,0"),
            ],
        ),
        (
            "bad voxel arity",
            vec![
                s("probe"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--voxel"),
                s("1,2"),
            ],
        ),
        (
            "bad voxel negative",
            vec![
                s("probe"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--voxel"),
                s("-1,0,0"),
            ],
        ),
        (
            "voxel out of range",
            vec![
                s("probe"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--voxel"),
                s("99,0,0"),
            ],
        ),
        (
            "unwritable output",
            vec![
                s("mip"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--window"),
                s("100,100"),
                s("--out"),
                no_parent_out.clone(),
            ],
        ),
        (
            "mip bad plane",
            vec![
                s("mip"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("diagonal"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
            ],
        ),
    ];

    for (label, args) in &cases {
        assert_error(label, args);
    }
}

#[test]
fn cli_rejects_unsupported_transfer_syntax() {
    let dir = TempDir::new("cli_bad_ts");
    let spec = mip_volume();
    let mut bytes = file_meta(TS_JPEG_BASELINE);
    bytes.extend_from_slice(&image_dataset_bytes(&spec));
    dir.write("jpeg.dcm", &bytes);

    let output = voxel(&[s("series"), dir_arg(dir.path())]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.is_empty());
    assert!(
        stderr.to_lowercase().contains("transfer syntax"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains(TS_JPEG_BASELINE), "stderr: {stderr}");
}
