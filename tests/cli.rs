mod common;

use std::io::Cursor;
use std::path::Path;

use common::cli::{dir_arg, trasluz, trasluz_with_env, was_done};
use common::jpeg::{LosslessJpegSpec, encode_lossless_jpeg, jpeg_dicom_file};
use common::*;
use serde_json::{Value, json};
fn s(value: &str) -> String {
    value.to_string()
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
    let output = trasluz(args);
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

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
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
                "warnings": [],
                "series_id": "series-1"
            },
            {
                "uid": "1.2.3.2",
                "modality": "MR",
                "rows": 1,
                "cols": 2,
                "slices": 2,
                "spacing_mm": [1.0, 1.0, 1.0],
                "warnings": [],
                "series_id": "series-2"
            }
        ],
        "skipped": []
    });
    assert_eq!(parsed, expected);
    assert!(text.ends_with(",\"skipped\":[]}\n"), "stdout tail: {text}");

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
    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let series = &parsed["series"][0];
    assert_eq!(series["spacing_mm"], json!([2.0, 1.0, 1.0]));
    assert_eq!(parsed["skipped"], json!([]));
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
    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(parsed, json!({"series": [], "skipped": []}));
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

    let output = trasluz(&[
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
    let output = trasluz(&[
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
    let output = trasluz(&[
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

    let output = trasluz(&[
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

    let output = trasluz(&[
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

    let missing_dir = path_arg(&dir.path().join("no_such_directory"));

    let cases: Vec<(&str, Vec<String>)> = vec![
        ("no args", vec![]),
        ("unknown command", vec![s("bogus")]),
        ("series missing dir", vec![s("series")]),
        (
            "series nonexistent dir",
            vec![s("series"), missing_dir.clone()],
        ),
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

fn good_series_specs(series_uid: &str) -> Vec<ImageSpec> {
    vec![
        spec(series_uid, "CT", 1, 1, vec![1], [1.0, 1.0], [0.0, 0.0, 0.0]),
        spec(series_uid, "CT", 1, 1, vec![2], [1.0, 1.0], [0.0, 0.0, 1.0]),
    ]
}

fn find_skipped<'a>(parsed: &'a Value, key: &str, value: &str) -> &'a Value {
    let skipped = parsed["skipped"].as_array().expect("skipped array");
    skipped
        .iter()
        .find(|entry| entry[key].as_str() == Some(value))
        .unwrap_or_else(|| panic!("missing skipped entry {key}={value}: {skipped:?}"))
}

fn assert_skipped_selection_fails(dir: &Path, uid: &str, reason: &str, stem: &str) {
    let d = dir_arg(dir);
    let out = path_arg(&dir.join(format!("{stem}.png")));
    let cases: Vec<(&str, Vec<String>)> = vec![
        (
            "probe",
            vec![
                s("probe"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--voxel"),
                s("0,0,0"),
            ],
        ),
        (
            "slice",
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
                out.clone(),
            ],
        ),
        (
            "mip",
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
                out.clone(),
            ],
        ),
    ];
    for (kind, args) in cases {
        let output = trasluz(&args);
        assert!(
            !output.status.success(),
            "{kind} on skipped series must fail: stdout={:?} stderr={:?}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{kind} on skipped series must not write stdout"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!stderr.is_empty(), "{kind}: empty stderr");
        assert!(
            stderr.to_lowercase().contains("skipped"),
            "{kind}: stderr should say the series was skipped: {stderr}"
        );
        assert!(
            stderr.contains(reason),
            "{kind}: stderr should include the skipped reason {reason:?}: {stderr}"
        );
        assert!(
            !dir.join(format!("{stem}.png")).exists(),
            "{kind}: failed command must not create an output file"
        );
    }
}

#[test]
fn series_keeps_good_series_when_localizer_series_is_inconsistent() {
    let dir = TempDir::new("cli_localizer");
    let good_uid = "1.2.3.40";
    for (index, slice) in good_series_specs(good_uid).iter().enumerate() {
        dir.write(&format!("good_{index}.dcm"), &image_bytes(slice));
    }
    let localizer_uid = "1.2.3.41";
    let loc0 = spec(
        localizer_uid,
        "CT",
        1,
        1,
        vec![10],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    let mut loc1 = spec(
        localizer_uid,
        "CT",
        1,
        1,
        vec![20],
        [1.0, 1.0],
        [0.0, 0.0, 1.0],
    );
    loc1.iop = [0.0, 1.0, 0.0, 1.0, 0.0, 0.0];
    dir.write("loc_0.dcm", &image_bytes(&loc0));
    dir.write("loc_1.dcm", &image_bytes(&loc1));

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let series = parsed["series"].as_array().expect("series array");
    assert_eq!(
        series.len(),
        3,
        "good series plus two localizer planes: {parsed}"
    );
    let good = series
        .iter()
        .find(|entry| entry["uid"] == json!(good_uid))
        .expect("good series listed");
    assert_eq!(good["slices"], json!(2));
    let localizer_volumes: Vec<&Value> = series
        .iter()
        .filter(|entry| entry["uid"] != json!(good_uid))
        .collect();
    assert_eq!(localizer_volumes.len(), 2);
    for volume in &localizer_volumes {
        let uid = volume["uid"].as_str().expect("split uid");
        assert!(uid.starts_with(localizer_uid));
        assert_eq!(volume["slices"], json!(1));
        let description = volume["description"].as_str().expect("description");
        assert!(
            description.to_lowercase().contains("orientation"),
            "description: {description}"
        );
    }
    assert!(
        parsed["skipped"]
            .as_array()
            .expect("skipped array")
            .is_empty(),
        "split localizer must not be skipped: {parsed}"
    );

    // Selecting the original UID of a split localizer reports the split.
    let output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(localizer_uid),
        s("--voxel"),
        s("0,0,0"),
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
    assert!(
        stderr.contains("split") || stderr.contains("select"),
        "split selection stderr: {stderr}"
    );

    // The good series remains fully selectable despite the skipped series.
    let output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(good_uid),
        s("--voxel"),
        s("0,0,1"),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let probe: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(probe["value"].as_f64(), Some(2.0));
}

fn part10_without_pixel_data(spec: &ImageSpec) -> Vec<u8> {
    let mut bytes = file_meta(TS_EXPLICIT_LE);
    bytes.extend_from_slice(&metadata_dataset_bytes(spec));
    bytes
}

#[test]
fn series_skips_non_image_structured_report_and_selection_fails_with_reason() {
    let dir = TempDir::new("cli_sr");
    let good_uid = "1.2.3.50";
    for (index, slice) in good_series_specs(good_uid).iter().enumerate() {
        dir.write(&format!("good_{index}.dcm"), &image_bytes(slice));
    }
    let sr_uid = "1.2.3.51";
    let mut sr = ImageSpec::new(sr_uid, 1, 1, Vec::new());
    sr.modality = "SR".to_string();
    dir.write("report.dcm", &part10_without_pixel_data(&sr));

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(parsed["series"].as_array().unwrap().len(), 1);
    assert_eq!(parsed["series"][0]["uid"], json!(good_uid));
    let skipped = parsed["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 1, "skipped: {skipped:?}");
    let entry = &skipped[0];
    assert_eq!(entry["file"], json!("report.dcm"));
    assert!(entry.get("uid").is_none());
    assert_eq!(entry.as_object().unwrap().len(), 2);
    let reason = entry["reason"].as_str().expect("reason string");
    assert!(reason.contains("PixelData"), "reason: {reason}");

    assert_skipped_selection_fails(dir.path(), sr_uid, reason, "sr_selected");

    let output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(good_uid),
        s("--voxel"),
        s("0,0,0"),
    ]);
    assert!(output.status.success());
}

#[test]
fn series_handles_hospital_cd_folder_junk() {
    let dir = TempDir::new("cli_cd_junk");
    let good_uid = "1.2.3.60";
    for (index, slice) in good_series_specs(good_uid).iter().enumerate() {
        dir.write(&format!("good_{index}.dcm"), &image_bytes(slice));
    }

    // Non-DICOM file.
    dir.write("notes.txt", b"this is not DICOM\n");

    // DICOMDIR-like Part 10 file with standard VRs and no image dataset.
    let mut dicomdir = file_meta(TS_EXPLICIT_LE);
    dicomdir.extend_from_slice(&explicit_elem(
        (0x0008, 0x0016),
        "UI",
        b"1.2.840.10008.1.3.10",
    ));
    dicomdir.extend_from_slice(&explicit_elem((0x0008, 0x0018), "UI", b"1.2.3.999"));
    dicomdir.extend_from_slice(&explicit_elem((0x0004, 0x1130), "CS", b"TEST"));
    dir.write("DICOMDIR", &dicomdir);

    // Colour secondary capture (SamplesPerPixel = 3).
    let color_uid = "1.2.3.61";
    let mut color = spec(color_uid, "OT", 1, 1, vec![7], [1.0, 1.0], [0.0, 0.0, 0.0]);
    color.samples_per_pixel = 3;
    dir.write("color.dcm", &image_bytes(&color));

    // Unsupported compressed syntax.
    let compressed_uid = "1.2.3.62";
    let compressed_spec = spec(
        compressed_uid,
        "CT",
        1,
        1,
        vec![1],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    let mut compressed = file_meta("1.2.840.10008.1.2.4.92");
    compressed.extend_from_slice(&image_dataset_bytes(&compressed_spec));
    dir.write("compressed.dcm", &compressed);

    // Corrupt/truncated DICOM file in its own series.
    let truncated_uid = "1.2.3.63";
    let mut truncated = image_bytes(&spec(
        truncated_uid,
        "CT",
        1,
        1,
        vec![1],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    ));
    truncated.truncate(truncated.len() - 10);
    dir.write("truncated.dcm", &truncated);

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let series = parsed["series"].as_array().expect("series array");
    assert_eq!(series.len(), 1, "good series must survive junk: {series:?}");
    assert_eq!(series[0]["uid"], json!(good_uid));
    let skipped = parsed["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 5, "skipped: {skipped:?}");

    for file in [
        "notes.txt",
        "DICOMDIR",
        "color.dcm",
        "compressed.dcm",
        "truncated.dcm",
    ] {
        let entry = find_skipped(&parsed, "file", file);
        assert_eq!(entry.as_object().unwrap().len(), 2, "entry: {entry}");
        assert!(entry.get("uid").is_none());
        let reason = entry["reason"].as_str().expect("reason string");
        assert!(!reason.is_empty());
    }
    let notes_reason = find_skipped(&parsed, "file", "notes.txt")["reason"]
        .as_str()
        .unwrap()
        .to_lowercase();
    assert!(
        notes_reason.contains("dicm") || notes_reason.contains("part 10"),
        "reason: {notes_reason}"
    );
    let color_reason = find_skipped(&parsed, "file", "color.dcm")["reason"]
        .as_str()
        .unwrap()
        .to_lowercase();
    assert!(
        color_reason.contains("color") && color_reason.contains("samplesperpixel"),
        "reason: {color_reason}"
    );
    let dicomdir_reason = find_skipped(&parsed, "file", "DICOMDIR")["reason"]
        .as_str()
        .unwrap()
        .to_lowercase();
    assert!(
        dicomdir_reason.contains("pixeldata") || dicomdir_reason.contains("image"),
        "reason: {dicomdir_reason}"
    );
    let compressed_reason = find_skipped(&parsed, "file", "compressed.dcm")["reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        compressed_reason.to_lowercase().contains("transfer syntax")
            && compressed_reason.contains("1.2.840.10008.1.2.4.92"),
        "reason: {compressed_reason}"
    );

    assert_skipped_selection_fails(
        dir.path(),
        color_uid,
        find_skipped(&parsed, "file", "color.dcm")["reason"]
            .as_str()
            .unwrap(),
        "color_selected",
    );
    assert_skipped_selection_fails(
        dir.path(),
        compressed_uid,
        &compressed_reason,
        "compressed_selected",
    );
    assert_skipped_selection_fails(
        dir.path(),
        truncated_uid,
        find_skipped(&parsed, "file", "truncated.dcm")["reason"]
            .as_str()
            .unwrap(),
        "truncated_selected",
    );

    let output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(good_uid),
        s("--voxel"),
        s("0,0,0"),
    ]);
    assert!(output.status.success());
}

#[test]
fn series_all_unusable_reports_skipped_json() {
    let dir = TempDir::new("cli_all_skipped");
    dir.write("notes.txt", b"not DICOM");
    let truncated_uid = "1.2.3.70";
    let mut broken = image_bytes(&spec(
        truncated_uid,
        "CT",
        1,
        1,
        vec![1],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    ));
    broken.truncate(broken.len() - 10);
    dir.write("broken.dcm", &broken);

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(parsed["series"], json!([]));
    let skipped = parsed["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 2, "skipped: {skipped:?}");
    assert_eq!(
        skipped
            .iter()
            .map(|entry| entry["file"].as_str().unwrap())
            .collect::<Vec<_>>()
            .len(),
        2
    );
    find_skipped(&parsed, "file", "notes.txt");
    let broken_entry = find_skipped(&parsed, "file", "broken.dcm");
    let reason = broken_entry["reason"].as_str().unwrap();
    assert!(!reason.is_empty());
    assert_skipped_selection_fails(dir.path(), truncated_uid, reason, "broken_selected");
}

#[test]
fn series_reports_unsupported_transfer_syntax_as_skipped() {
    let dir = TempDir::new("cli_bad_ts");
    let spec = mip_volume();
    let mut bytes = file_meta("1.2.840.10008.1.2.4.92");
    bytes.extend_from_slice(&image_dataset_bytes(&spec));
    dir.write("jpeg.dcm", &bytes);

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(parsed["series"], json!([]));
    let entry = find_skipped(&parsed, "file", "jpeg.dcm");
    let reason = entry["reason"].as_str().unwrap();
    assert!(
        reason.to_lowercase().contains("transfer syntax"),
        "reason: {reason}"
    );
    assert!(
        reason.contains("1.2.840.10008.1.2.4.92"),
        "reason: {reason}"
    );
    assert_skipped_selection_fails(dir.path(), "1.2.3.10", reason, "jpeg_selected");
}

#[test]
fn series_with_unusable_member_file_is_skipped_as_incomplete() {
    let dir = TempDir::new("cli_poisoned_series");
    let uid = "1.2.3.80";
    for (index, z) in [0.0, 1.0, 2.0].into_iter().enumerate() {
        let mut slice = spec(
            uid,
            "CT",
            1,
            1,
            vec![index as i32 + 1],
            [1.0, 1.0],
            [0.0, 0.0, z],
        );
        slice.instance_number = index as i32 + 1;
        let bytes = image_bytes(&slice);
        if index == 2 {
            let mut broken = bytes;
            broken.truncate(broken.len() - 10);
            dir.write("slice_2.dcm", &broken);
        } else {
            dir.write(&format!("slice_{index}.dcm"), &bytes);
        }
    }

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(parsed["series"], json!([]));
    let skipped = parsed["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 2, "skipped: {skipped:?}");
    let file_entry = find_skipped(&parsed, "file", "slice_2.dcm");
    assert!(file_entry.get("uid").is_none());
    let series_entry = find_skipped(&parsed, "uid", uid);
    assert!(series_entry.get("file").is_none());
    let reason = series_entry["reason"].as_str().unwrap();
    assert!(
        reason.contains("unusable files") && reason.contains("slice_2.dcm"),
        "reason: {reason}"
    );
    assert_skipped_selection_fails(dir.path(), uid, reason, "poisoned_selected");
}

#[test]
fn tilted_mr_series_warns_over_half_degree_and_renders_slice_and_mip() {
    let dir = TempDir::new("cli_tilt");
    let small_uid = "1.2.3.95";
    let small_iop = [1.0, -0.002, 0.0, 0.002, 1.0, 0.0];
    let big_uid = "1.2.3.96";
    let angle = 2.0_f64.to_radians();
    let (sin, cos) = angle.sin_cos();
    let big_iop = [cos, sin, 0.0, -sin, cos, 0.0];

    let make_pair = |uid: &str, iop: [f64; 6]| {
        let mut s0 = spec(
            uid,
            "MR",
            2,
            3,
            vec![10, 20, 30, 40, 50, 60],
            [1.0, 1.0],
            [0.0, 0.0, 0.0],
        );
        s0.iop = iop;
        let mut s1 = spec(
            uid,
            "MR",
            2,
            3,
            vec![110, 120, 130, 140, 150, 160],
            [1.0, 1.0],
            [0.0, 0.0, 1.0],
        );
        s1.iop = iop;
        [s0, s1]
    };
    for (prefix, uid, iop) in [("small", small_uid, small_iop), ("big", big_uid, big_iop)] {
        for (index, slice) in make_pair(uid, iop).iter().enumerate() {
            dir.write(&format!("{prefix}_{index}.dcm"), &image_bytes(slice));
        }
    }

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let series = parsed["series"].as_array().expect("series array");
    assert_eq!(series.len(), 2);
    let small = series
        .iter()
        .find(|entry| entry["uid"] == json!(small_uid))
        .unwrap();
    assert_eq!(small["warnings"], json!([]));
    let big = series
        .iter()
        .find(|entry| entry["uid"] == json!(big_uid))
        .unwrap();
    let warnings = big["warnings"].as_array().expect("warnings");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let warning = warnings[0].as_str().unwrap();
    assert!(warning.to_lowercase().contains("tilted"), "{warning}");
    assert!(warning.contains("2.000"), "{warning}");
    assert!(warning.to_lowercase().contains("degrees"), "{warning}");
    assert_eq!(parsed["skipped"], json!([]));

    for (series_uid, stem) in [(small_uid, "small"), (big_uid, "big")] {
        let slice_path = dir.path().join(format!("{stem}_axial.png"));
        let output = trasluz(&[
            s("slice"),
            dir_arg(dir.path()),
            s("--series"),
            s(series_uid),
            s("--plane"),
            s("axial"),
            s("--index"),
            s("0"),
            s("--window"),
            s("127.5,255"),
            s("--out"),
            path_arg(&slice_path),
        ]);
        assert!(
            output.status.success(),
            "{stem} slice stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty());
        let (width, height, color, depth, pixels) =
            decode_png(&std::fs::read(&slice_path).unwrap());
        assert_eq!((width, height), (3, 2));
        assert_eq!(color, png::ColorType::Grayscale);
        assert_eq!(depth, png::BitDepth::Eight);
        assert_eq!(pixels, vec![10, 20, 30, 40, 50, 60]);

        let mip_path = dir.path().join(format!("{stem}_mip.png"));
        let output = trasluz(&[
            s("mip"),
            dir_arg(dir.path()),
            s("--series"),
            s(series_uid),
            s("--plane"),
            s("axial"),
            s("--window"),
            s("127.5,255"),
            s("--out"),
            path_arg(&mip_path),
        ]);
        assert!(
            output.status.success(),
            "{stem} mip stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty());
        let (_, _, _, _, mip_pixels) = decode_png(&std::fs::read(&mip_path).unwrap());
        assert_eq!(mip_pixels, vec![110, 120, 130, 140, 150, 160]);
    }
}

#[test]
fn jpeg_lossless_series_renders_and_skips_color_and_truncated_files() {
    let dir = TempDir::new("cli_jpeg");
    let good_uid = "1.2.3.110";
    let make_slice = |z: f64, samples: &[u16]| {
        let mut spec = spec(good_uid, "CT", 2, 2, Vec::new(), [1.0, 1.0], [0.0, 0.0, z]);
        spec.bits_allocated = 8;
        spec.bits_stored = Some(8);
        spec.high_bit = Some(7);
        let stream = encode_lossless_jpeg(&LosslessJpegSpec {
            width: 2,
            height: 2,
            precision: 8,
            predictor: 6,
            point_transform: 0,
            restart_interval: 0,
            samples,
        });
        let fragments = vec![
            stream[..stream.len() / 2].to_vec(),
            stream[stream.len() / 2..].to_vec(),
        ];
        let bytes = jpeg_dicom_file(&spec, TS_JPEG_LOSSLESS_P14, &[], &fragments);
        (spec, bytes)
    };
    let (_, slice0) = make_slice(0.0, &[10, 20, 30, 40]);
    let (_, slice1) = make_slice(1.0, &[50, 60, 70, 80]);
    dir.write("jpeg_0.dcm", &slice0);
    dir.write("jpeg_1.dcm", &slice1);

    // Colour/multi-sample secondary capture with JPEG Lossless syntax.
    let color_uid = "1.2.3.111";
    let mut color = spec(
        color_uid,
        "OT",
        2,
        2,
        Vec::new(),
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    color.bits_allocated = 8;
    color.bits_stored = Some(8);
    color.high_bit = Some(7);
    color.samples_per_pixel = 3;
    let color_stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width: 2,
        height: 2,
        precision: 8,
        predictor: 1,
        point_transform: 0,
        restart_interval: 0,
        samples: &[1, 2, 3, 4],
    });
    dir.write(
        "color_jpeg.dcm",
        &jpeg_dicom_file(&color, TS_JPEG_LOSSLESS_P14, &[], &[color_stream]),
    );

    // Corrupt JPEG scan in its own series: must be skipped, not abort.
    let broken_uid = "1.2.3.112";
    let mut broken = spec(
        broken_uid,
        "CT",
        2,
        2,
        Vec::new(),
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    broken.bits_allocated = 8;
    broken.bits_stored = Some(8);
    broken.high_bit = Some(7);
    let good_stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width: 2,
        height: 2,
        precision: 8,
        predictor: 1,
        point_transform: 0,
        restart_interval: 0,
        samples: &[1, 2, 3, 4],
    });
    let broken_stream = good_stream[..good_stream.len() - 3].to_vec();
    dir.write(
        "broken_jpeg.dcm",
        &jpeg_dicom_file(&broken, TS_JPEG_LOSSLESS_SV1, &[], &[broken_stream]),
    );

    // DICOM says single-sample, but the JPEG SOF3 frame has 3 components.
    let multi_uid = "1.2.3.113";
    let mut multi_spec = spec(
        multi_uid,
        "CT",
        2,
        2,
        Vec::new(),
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    multi_spec.bits_allocated = 8;
    multi_spec.bits_stored = Some(8);
    multi_spec.high_bit = Some(7);
    let mut multi_stream = vec![0xFF, 0xD8];
    let sof3 = common::jpeg::jpeg_segment(
        0xC3,
        &common::jpeg::sof3_payload(2, 2, 8, &[(1, 0x11), (2, 0x11), (3, 0x11)]),
    );
    multi_stream.extend_from_slice(&sof3);
    multi_stream.extend_from_slice(&[0xFF, 0xD9]);
    dir.write(
        "multi_component_jpeg.dcm",
        &jpeg_dicom_file(&multi_spec, TS_JPEG_LOSSLESS_P14, &[], &[multi_stream]),
    );

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let series = parsed["series"].as_array().expect("series array");
    assert_eq!(series.len(), 1);
    assert_eq!(series[0]["uid"], json!(good_uid));
    assert_eq!(series[0]["warnings"], json!([]));
    let skipped = parsed["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 3, "skipped: {skipped:?}");
    let color_entry = find_skipped(&parsed, "file", "color_jpeg.dcm");
    let color_reason = color_entry["reason"].as_str().unwrap().to_lowercase();
    assert!(
        color_reason.contains("color")
            || color_reason.contains("samplesperpixel")
            || color_reason.contains("multi-component"),
        "color reason: {color_reason}"
    );
    let broken_entry = find_skipped(&parsed, "file", "broken_jpeg.dcm");
    let broken_reason = broken_entry["reason"].as_str().unwrap().to_lowercase();
    assert!(
        broken_reason.contains("jpeg") || broken_reason.contains("truncated"),
        "broken reason: {broken_reason}"
    );
    let multi_entry = find_skipped(&parsed, "file", "multi_component_jpeg.dcm");
    let multi_reason = multi_entry["reason"].as_str().unwrap().to_lowercase();
    assert!(
        (multi_reason.contains("multi-component") || multi_reason.contains("color"))
            && multi_reason.contains("not supported"),
        "multi-component reason: {multi_reason}"
    );

    let slice_path = dir.path().join("jpeg_axial.png");
    let output = trasluz(&[
        s("slice"),
        dir_arg(dir.path()),
        s("--series"),
        s(good_uid),
        s("--plane"),
        s("axial"),
        s("--index"),
        s("0"),
        s("--window"),
        s("127.5,255"),
        s("--out"),
        path_arg(&slice_path),
    ]);
    assert!(
        output.status.success(),
        "slice stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (width, height, color, depth, pixels) = decode_png(&std::fs::read(&slice_path).unwrap());
    assert_eq!((width, height), (2, 2));
    assert_eq!(color, png::ColorType::Grayscale);
    assert_eq!(depth, png::BitDepth::Eight);
    assert_eq!(pixels, vec![10, 20, 30, 40]);

    let mip_path = dir.path().join("jpeg_mip.png");
    let output = trasluz(&[
        s("mip"),
        dir_arg(dir.path()),
        s("--series"),
        s(good_uid),
        s("--plane"),
        s("axial"),
        s("--window"),
        s("127.5,255"),
        s("--out"),
        path_arg(&mip_path),
    ]);
    assert!(
        output.status.success(),
        "mip stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (_, _, _, _, mip_pixels) = decode_png(&std::fs::read(&mip_path).unwrap());
    assert_eq!(mip_pixels, vec![50, 60, 70, 80]);

    let output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(good_uid),
        s("--voxel"),
        s("1,1,1"),
    ]);
    assert!(output.status.success());
    let probe: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(probe["value"].as_f64(), Some(80.0));
}

fn png_digest(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

const PNG_PINS: &[(&str, u64)] = &[
    ("standard:axial:slice", 0x0de4_e14d_70d4_3598),
    ("standard:axial:mip", 0xb0de_5641_9bca_e82b),
    ("standard:coronal:slice", 0x3612_fd22_ee30_eb01),
    ("standard:coronal:mip", 0xbab0_0d86_fc9b_7dbc),
    ("standard:sagittal:slice", 0xfe6f_e74f_633f_f09c),
    ("standard:sagittal:mip", 0xf94b_eb10_5556_3d9a),
    ("oblique:axial:slice", 0x1629_0b37_469b_2473),
    ("oblique:axial:mip", 0xad92_09bb_fc22_26b2),
    ("oblique:coronal:slice", 0x064b_7d3c_aa1f_c300),
    ("oblique:coronal:mip", 0xcef3_77b6_3032_31c8),
    ("oblique:sagittal:slice", 0x26b5_387c_87d8_21b5),
    ("oblique:sagittal:mip", 0x40dc_9ec7_12fa_cbe9),
];

#[derive(Clone, Copy)]
struct PinOrientation {
    name: &'static str,
    uid: &'static str,
    iop: [f64; 6],
    origin: [f64; 3],
    spacing: [f64; 2],
    normal: [f64; 3],
}

#[test]
fn cli_png_bytes_are_pinned_for_all_planes_and_orientations() {
    let dir = TempDir::new("cli_png_pin");
    let out_dir = TempDir::new("cli_png_pin_out");
    let angle = 30.0_f64.to_radians();
    let (sin, cos) = angle.sin_cos();
    let orientations = [
        PinOrientation {
            name: "standard",
            uid: "1.2.3.910.1",
            iop: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            origin: [1.25, -2.5, 0.75],
            spacing: [0.85, 0.7],
            normal: [0.0, 0.0, 1.0],
        },
        PinOrientation {
            name: "oblique",
            uid: "1.2.3.910.2",
            iop: [1.0, 0.0, 0.0, 0.0, cos, sin],
            origin: [-0.75, 2.25, 3.5],
            spacing: [0.75, 0.9],
            normal: [0.0, -sin, cos],
        },
    ];
    let rows = 6u16;
    let cols = 7u16;
    let slices = 4usize;
    for orientation in &orientations {
        let PinOrientation {
            name,
            uid,
            iop,
            origin,
            spacing,
            normal,
        } = *orientation;
        for slice_index in 0..slices {
            let mut samples = Vec::with_capacity(usize::from(rows) * usize::from(cols));
            for y in 0..u32::from(rows) {
                for x in 0..u32::from(cols) {
                    let raw = ((slice_index as u32) * 911 + y * 47 + x * 31 + (x * y) % 73) % 4096;
                    samples.push(raw as u16);
                }
            }
            let stream = encode_lossless_jpeg(&LosslessJpegSpec {
                width: usize::from(cols),
                height: usize::from(rows),
                precision: 12,
                predictor: 4 + (slice_index as u8 % 4),
                point_transform: 0,
                restart_interval: 0,
                samples: &samples,
            });
            let mut spec = spec(
                uid,
                "CT",
                rows,
                cols,
                Vec::new(),
                spacing,
                [
                    origin[0] + normal[0] * slice_index as f64 * 1.3,
                    origin[1] + normal[1] * slice_index as f64 * 1.3,
                    origin[2] + normal[2] * slice_index as f64 * 1.3,
                ],
            );
            spec.iop = iop;
            spec.bits_allocated = 16;
            spec.bits_stored = Some(12);
            spec.high_bit = Some(11);
            spec.slope = 0.95 + 0.03 * slice_index as f64;
            spec.intercept = -30.0 + 5.0 * slice_index as f64;
            dir.write(
                &format!("{name}_{slice_index}.dcm"),
                &jpeg_dicom_file(&spec, TS_JPEG_LOSSLESS_P14, &[], &[stream]),
            );
        }
    }

    let mut failures = String::new();
    for orientation in &orientations {
        let name = orientation.name;
        let uid = orientation.uid;
        for plane in ["axial", "coronal", "sagittal"] {
            for mode in ["slice", "mip"] {
                let label = format!("{name}:{plane}:{mode}");
                let out_path = out_dir
                    .path()
                    .join(format!("{}_{}_{}.png", name, plane, mode));
                let mut args = vec![
                    s(mode),
                    dir_arg(dir.path()),
                    s("--series"),
                    s(uid),
                    s("--plane"),
                    s(plane),
                ];
                if mode == "slice" {
                    args.push(s("--index"));
                    args.push(s("0"));
                }
                args.extend([
                    s("--window"),
                    s("1500,2000"),
                    s("--out"),
                    path_arg(&out_path),
                ]);
                let output = trasluz(&args);
                assert!(
                    output.status.success(),
                    "{label} failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert!(output.stdout.is_empty(), "{label} wrote stdout");
                let bytes = std::fs::read(&out_path).expect("read pinned PNG");
                let actual = png_digest(&bytes);
                match PNG_PINS.iter().find(|(pin_label, _)| *pin_label == label) {
                    Some(&(_, expected)) if expected == actual => {}
                    Some(&(_, expected)) => failures.push_str(&format!(
                        "{label}: expected {expected:#018x}, actual {actual:#018x}\n"
                    )),
                    None => failures.push_str(&format!("    (\"{label}\", {actual:#018x}),\n")),
                }
            }
        }
    }
    assert!(failures.is_empty(), "CLI PNG pins differ:\n{failures}");
}

#[test]
fn cli_fails_when_selected_series_file_cannot_be_read() {
    let dir = TempDir::new("cli_unreadable_member");
    let uid = "1.2.3.950.1";
    for (name, value, z) in [("s_0.dcm", 10, 0.0), ("s_1.dcm", 20, 1.0)] {
        let mut slice = spec(uid, "CT", 1, 1, vec![value], [1.0, 1.0], [0.0, 0.0, z]);
        slice.slice_spacing_hint = Some(1.0);
        dir.write(name, &image_bytes(&slice));
    }
    let locked_path = dir.path().join("s_1.dcm");
    #[cfg(windows)]
    let _lock = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&locked_path)
            .expect("lock slice exclusively")
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&locked_path, std::fs::Permissions::from_mode(0o000))
            .expect("make slice unreadable");
    }
    assert!(
        std::fs::read(&locked_path).is_err(),
        "test precondition: locked file must not be readable"
    );

    let mip_out = dir.path().join("mip.png");
    let output = trasluz(&[
        s("mip"),
        dir_arg(dir.path()),
        s("--series"),
        s(uid),
        s("--plane"),
        s("axial"),
        s("--window"),
        s("127.5,255"),
        s("--out"),
        path_arg(&mip_out),
    ]);
    assert!(
        !output.status.success(),
        "mip must fail when a selected-series file cannot be read; stdout={:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
    assert!(
        stderr.contains("unreadable")
            || stderr.contains("cannot read")
            || stderr.contains("s_1.dcm")
            || stderr.contains("i/o"),
        "unhelpful mip stderr: {stderr}"
    );
    assert!(!mip_out.exists(), "failed mip must not write PNG");

    let output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(uid),
        s("--voxel"),
        s("0,0,1"),
    ]);
    assert!(
        !output.status.success(),
        "probe must not silently report fewer slices; stdout={:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(output.stdout.is_empty());
    assert!(!output.stderr.is_empty());
}

#[test]
fn cli_slice_and_mip_emit_missing_slice_warnings_on_stderr() {
    let dir = TempDir::new("cli_render_warning");
    let uid = "1.2.3.951.1";
    for (k, z) in [(0usize, 0.0), (1, 1.0), (2, 3.0)] {
        let mut slice = spec(
            uid,
            "CT",
            1,
            1,
            vec![10 + k as i32 * 10],
            [1.0, 1.0],
            [0.0, 0.0, z],
        );
        slice.slice_spacing_hint = Some(1.0);
        dir.write(&format!("s_{k}.dcm"), &image_bytes(&slice));
    }
    for (mode, args) in [
        (
            "slice",
            vec![
                s("slice"),
                dir_arg(dir.path()),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("0"),
                s("--window"),
                s("127.5,255"),
                s("--out"),
                path_arg(&dir.path().join("slice.png")),
            ],
        ),
        (
            "mip",
            vec![
                s("mip"),
                dir_arg(dir.path()),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--window"),
                s("127.5,255"),
                s("--out"),
                path_arg(&dir.path().join("mip.png")),
            ],
        ),
    ] {
        let output = trasluz(&args);
        assert!(
            output.status.success(),
            "{mode} stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
        assert!(
            stderr.contains("warning") && stderr.contains("missing"),
            "{mode} should warn about missing slices on stderr, got: {stderr}"
        );
    }
}

#[test]
fn cli_skips_palette_color_and_modality_lut_with_clear_reasons() {
    let dir = TempDir::new("cli_unsupported_photometric");
    let palette_uid = "1.2.3.952.1";
    let mut palette = spec(
        palette_uid,
        "OT",
        1,
        1,
        vec![1],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    palette.extra_elements = vec![explicit_elem((0x0028, 0x0004), "CS", b"PALETTE COLOR")];
    dir.write("palette.dcm", &image_bytes(&palette));

    let lut_uid = "1.2.3.952.2";
    let mut lut = spec(lut_uid, "CT", 1, 1, vec![1], [1.0, 1.0], [0.0, 0.0, 0.0]);
    lut.extra_elements = vec![sequence_explicit(
        (0x0028, 0x3000),
        &[item_defined(&explicit_elem(
            (0x0028, 0x3002),
            "US",
            &0u16.to_le_bytes(),
        ))],
        false,
    )];
    dir.write("modality_lut.dcm", &image_bytes(&lut));

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(was_done(&output));
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(parsed["series"], json!([]));
    let skipped = parsed["skipped"].as_array().expect("skipped");
    assert_eq!(skipped.len(), 2, "skipped: {skipped:?}");
    let palette_reason = find_skipped(&parsed, "file", "palette.dcm")["reason"]
        .as_str()
        .unwrap()
        .to_lowercase();
    assert!(
        palette_reason.contains("palette") && palette_reason.contains("not supported"),
        "palette reason: {palette_reason}"
    );
    let lut_reason = find_skipped(&parsed, "file", "modality_lut.dcm")["reason"]
        .as_str()
        .unwrap()
        .to_lowercase();
    assert!(
        lut_reason.contains("modality lut") && lut_reason.contains("not supported"),
        "LUT reason: {lut_reason}"
    );
    for uid in [palette_uid, lut_uid] {
        let probe = trasluz(&[
            s("probe"),
            dir_arg(dir.path()),
            s("--series"),
            s(uid),
            s("--voxel"),
            s("0,0,0"),
        ]);
        assert!(!probe.status.success());
        assert!(String::from_utf8_lossy(&probe.stderr).contains("skipped"));
    }
}

#[test]
fn cli_sheared_series_warns_probes_true_positions_and_renders() {
    let dir = TempDir::new("cli_sheared");
    let uid = "1.2.3.970.1";
    let rows = 2usize;
    let cols = 3usize;
    for k in 0..3usize {
        let samples: Vec<i32> = (0..rows * cols)
            .map(|i| (k * 30 + (i / cols) * 10 + (i % cols)) as i32)
            .collect();
        let mut slice = spec(
            uid,
            "CT",
            rows as u16,
            cols as u16,
            samples,
            [1.0, 1.0],
            [10.0, 20.0 + 2.0 * k as f64, 30.0 + 5.0 * k as f64],
        );
        slice.slice_spacing_hint = Some(5.0);
        dir.write(&format!("s_{k}.dcm"), &image_bytes(&slice));
    }
    let series_output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        series_output.status.success(),
        "series stderr: {}",
        String::from_utf8_lossy(&series_output.stderr)
    );
    let series_json: Value = serde_json::from_slice(&series_output.stdout).expect("series JSON");
    let warnings = series_json["series"][0]["warnings"]
        .as_array()
        .expect("series warnings");
    assert!(
        warnings.iter().any(|warning| {
            let lower = warning.as_str().unwrap_or("").to_lowercase();
            lower.contains("gantry tilt") && lower.contains("21.801")
        }),
        "series warnings should include gantry tilt 21.801: {warnings:?}"
    );

    let probe_output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(uid),
        s("--voxel"),
        s("1,1,1"),
    ]);
    assert!(
        probe_output.status.success(),
        "probe stderr: {}",
        String::from_utf8_lossy(&probe_output.stderr)
    );
    let probe_json: Value = serde_json::from_slice(&probe_output.stdout).expect("probe JSON");
    assert_eq!(probe_json["value"], json!(41.0));
    assert_eq!(probe_json["patient_mm"], json!([11.0, 23.0, 35.0]));

    let axial_out = dir.path().join("axial.png");
    let axial_output = trasluz(&[
        s("slice"),
        dir_arg(dir.path()),
        s("--series"),
        s(uid),
        s("--plane"),
        s("axial"),
        s("--index"),
        s("1"),
        s("--window"),
        s("127.5,255"),
        s("--out"),
        path_arg(&axial_out),
    ]);
    assert!(
        axial_output.status.success(),
        "slice stderr: {}",
        String::from_utf8_lossy(&axial_output.stderr)
    );
    let axial_stderr = String::from_utf8_lossy(&axial_output.stderr).to_lowercase();
    assert!(
        axial_stderr.contains("warning")
            && axial_stderr.contains("gantry tilt")
            && axial_stderr.contains("21.801"),
        "slice stderr should carry gantry tilt warning: {axial_stderr}"
    );
    let (width, height, _, _, pixels) = decode_png(&std::fs::read(&axial_out).expect("axial PNG"));
    assert_eq!((width, height), (3, 2));
    assert_eq!(
        pixels,
        vec![30, 31, 32, 40, 41, 42],
        "native axial slice must be acquired pixels untouched"
    );

    let mip_out = dir.path().join("mip.png");
    let mip_output = trasluz(&[
        s("mip"),
        dir_arg(dir.path()),
        s("--series"),
        s(uid),
        s("--plane"),
        s("axial"),
        s("--window"),
        s("127.5,255"),
        s("--out"),
        path_arg(&mip_out),
    ]);
    assert!(
        mip_output.status.success(),
        "mip stderr: {}",
        String::from_utf8_lossy(&mip_output.stderr)
    );
    let mip_stderr = String::from_utf8_lossy(&mip_output.stderr).to_lowercase();
    assert!(mip_stderr.contains("gantry tilt") && mip_stderr.contains("21.801"));
    let (width, height, _, _, _) = decode_png(&std::fs::read(&mip_out).expect("mip PNG"));
    assert_eq!(
        (width, height),
        (3, 6),
        "corrected axial MIP extent includes all shifted slice footprints"
    );

    for plane in ["coronal", "sagittal"] {
        let out = dir.path().join(format!("{plane}.png"));
        let output = trasluz(&[
            s("slice"),
            dir_arg(dir.path()),
            s("--series"),
            s(uid),
            s("--plane"),
            s(plane),
            s("--index"),
            s("0"),
            s("--window"),
            s("127.5,255"),
            s("--out"),
            path_arg(&out),
        ]);
        assert!(
            output.status.success(),
            "{plane} stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .to_lowercase()
                .contains("gantry tilt")
        );
    }
}

#[test]
fn the_program_says_its_name() {
    for args in [["--version"], ["-V"]] {
        let output = trasluz(&args.map(s));
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            concat!("trasluz ", env!("CARGO_PKG_VERSION"), "\n")
        );
    }
    let output = trasluz(&[s("--help")]);
    let help = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(help.starts_with("Trasluz: "), "{help}");
    assert!(!help.replace("--voxel", "").contains("voxel"), "{help}");
}

#[test]
fn cli_applies_total_volume_memory_budget() {
    let dir = TempDir::new("cli_total_budget");
    let uid = "1.2.3.7001.5";
    let rows = 256usize;
    let cols = 256usize;
    for slice in 0..9usize {
        let mut spec = ImageSpec::new(
            uid,
            rows as u16,
            cols as u16,
            vec![(slice % 200) as i32; rows * cols],
        );
        spec.ipp = [0.0, 0.0, slice as f64];
        spec.slice_spacing_hint = Some(1.0);
        dir.write(&format!("slice_{slice}.dcm"), &image_bytes(&spec));
    }
    let out = dir.path().join("mip.png");
    let output = trasluz_with_env(
        &[
            "mip".to_string(),
            dir_arg(dir.path()),
            "--series".to_string(),
            uid.to_string(),
            "--plane".to_string(),
            "axial".to_string(),
            "--window".to_string(),
            "127.5,255".to_string(),
            "--out".to_string(),
            dir_arg(&out),
        ],
        "TRASLUZ_DECODE_MEMORY_MB",
        "1",
    );
    assert!(
        !output.status.success(),
        "CLI must reject a multi-file volume exceeding the total memory budget"
    );
    let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
    assert!(
        stderr.contains("memory") && (stderr.contains("budget") || stderr.contains("limit")),
        "budget error message: {stderr}"
    );
    assert!(
        !out.exists(),
        "failed CLI command must not create an output PNG"
    );
}
