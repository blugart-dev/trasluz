#[path = "../common/mod.rs"]
mod common;
mod errors;
mod images;
mod kinds;
mod series;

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

fn part10_without_pixel_data(spec: &ImageSpec) -> Vec<u8> {
    let mut bytes = file_meta(TS_EXPLICIT_LE);
    bytes.extend_from_slice(&metadata_dataset_bytes(spec));
    bytes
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
