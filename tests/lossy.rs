mod common;

use std::process::Command;

use common::jpeg::jpeg_dicom_file;
use common::jpeg_dct::*;
use common::*;
use serde_json::Value;
use trasluz::volume::{load_volume, scan_directory};

fn dct_slice_bytes(uid: &str, z: f64, value: u16, ts_uid: &str, precision: u8) -> Vec<u8> {
    let mut spec = ImageSpec::new(uid, 8, 8, Vec::new());
    spec.modality = "CT".to_string();
    spec.bits_allocated = if precision == 8 { 8 } else { 16 };
    spec.bits_stored = Some(u16::from(precision));
    spec.high_bit = Some(u16::from(precision) - 1);
    spec.pixel_representation = 0;
    spec.ipp = [0.0, 0.0, z];
    let samples = vec![value; 64];
    let encoded = encode_dct_jpeg(&DctJpegSpec {
        width: 8,
        height: 8,
        precision,
        restart_interval: 0,
        samples: &samples,
        quant: &flat_quant_table(),
    });
    jpeg_dicom_file(&spec, ts_uid, &[], &[encoded.stream])
}

fn run_trasluz(args: &[String]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_trasluz"))
        .args(args)
        .args(["--lang", "en"])
        .output()
        .expect("run trasluz")
}

fn arg(value: impl std::fmt::Display) -> String {
    value.to_string()
}

#[test]
fn lossy_syntaxes_add_warning_to_series_summary_and_volume() {
    for (ts_uid, precision, expected_fragment) in [
        (TS_JPEG_BASELINE, 8u8, "baseline"),
        (TS_JPEG_EXTENDED, 12, "extended"),
        (TS_JPEG_LS_NEAR, 8, "near-lossless"),
    ] {
        let dir = TempDir::new(&format!(
            "lossy_{precision}_{}",
            expected_fragment.replace('-', "_")
        ));
        let uid = "1.2.3.500";
        for (k, z) in (0..2).map(|k| (k, k as f64)) {
            let value = 100 + k as u16 * 10;
            let bytes = if ts_uid == TS_JPEG_LS_NEAR {
                let mut spec = ImageSpec::new(uid, 8, 8, Vec::new());
                spec.modality = "CT".to_string();
                spec.bits_allocated = 8;
                spec.bits_stored = Some(8);
                spec.high_bit = Some(7);
                spec.ipp = [0.0, 0.0, z];
                let samples = vec![value; 64];
                let stream = common::jpeg_ls::encode_jpegls_jpeg(&common::jpeg_ls::JlsJpegSpec {
                    width: 8,
                    height: 8,
                    precision: 8,
                    near: 1,
                    samples: &samples,
                });
                jpeg_dicom_file(&spec, ts_uid, &[], &[stream])
            } else {
                dct_slice_bytes(uid, z, value, ts_uid, precision)
            };
            dir.write(&format!("{k}.dcm"), &bytes);
        }
        let scan = scan_directory(dir.path()).expect("scan lossy series");
        assert_eq!(scan.volumes.len(), 1);
        let warning = scan.volumes[0]
            .warnings
            .iter()
            .find(|warning| warning.to_lowercase().contains("lossy"))
            .unwrap_or_else(|| panic!("{ts_uid} warnings: {:?}", scan.volumes[0].warnings));
        let lower = warning.to_lowercase();
        assert!(lower.contains("lossy compressed"), "warning: {warning}");
        assert!(
            lower.contains(expected_fragment) || warning.contains(ts_uid),
            "warning: {warning}"
        );
        let volume = load_volume(dir.path(), uid).expect("load lossy volume");
        assert!(
            volume
                .warnings
                .iter()
                .any(|warning| warning.to_lowercase().contains("lossy compressed")),
            "volume warnings: {:?}",
            volume.warnings
        );

        let output = run_trasluz(&[arg("series"), arg(dir.path().display())]);
        assert!(
            output.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let parsed: Value = serde_json::from_slice(&output.stdout).expect("series JSON");
        let warnings = parsed["series"][0]["warnings"]
            .as_array()
            .expect("warnings");
        assert!(
            warnings.iter().any(|warning| warning
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("lossy compressed")),
            "series warnings: {warnings:?}"
        );
        let out_png = dir.path().join("slice.png");
        let slice = run_trasluz(&[
            arg("slice"),
            arg(dir.path().display()),
            arg("--series"),
            arg(uid),
            arg("--plane"),
            arg("axial"),
            arg("--index"),
            arg("0"),
            arg("--window"),
            arg("127.5,255"),
            arg("--out"),
            arg(out_png.display()),
        ]);
        assert!(
            slice.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&slice.stderr)
        );
        assert!(
            String::from_utf8_lossy(&slice.stderr)
                .to_lowercase()
                .contains("lossy compressed"),
            "slice stderr: {}",
            String::from_utf8_lossy(&slice.stderr)
        );
    }
}

#[test]
fn lossy_image_compression_tag_is_honoured_for_lossless_syntax() {
    let dir = TempDir::new("lossy_tag");
    let uid = "1.2.3.501";
    for (k, z) in (0..2).map(|k| (k, k as f64)) {
        let mut spec = ImageSpec::new(uid, 8, 8, vec![42; 64]);
        spec.bits_allocated = 8;
        spec.bits_stored = Some(8);
        spec.high_bit = Some(7);
        spec.ipp = [0.0, 0.0, z];
        spec.extra_elements
            .push(explicit_elem((0x0028, 0x2110), "CS", b"01"));
        dir.write(&format!("tagged_{k}.dcm"), &image_bytes(&spec));
    }
    let scan = scan_directory(dir.path()).expect("scan tagged series");
    assert_eq!(scan.volumes.len(), 1);
    let warnings = &scan.volumes[0].warnings;
    assert!(
        warnings.iter().any(|warning| {
            let lower = warning.to_lowercase();
            lower.contains("lossy compressed") && lower.contains("lossyimagecompression")
        }),
        "warnings: {warnings:?}"
    );

    let clean_dir = TempDir::new("lossless_tag_00");
    let mut spec = ImageSpec::new("1.2.3.502", 8, 8, vec![42; 64]);
    spec.bits_allocated = 8;
    spec.bits_stored = Some(8);
    spec.high_bit = Some(7);
    spec.extra_elements
        .push(explicit_elem((0x0028, 0x2110), "CS", b"00"));
    clean_dir.write("clean.dcm", &image_bytes(&spec));
    let scan = scan_directory(clean_dir.path()).expect("scan untagged series");
    assert_eq!(scan.volumes.len(), 1);
    assert!(
        scan.volumes[0]
            .warnings
            .iter()
            .all(|warning| !warning.to_lowercase().contains("lossy")),
        "warnings: {:?}",
        scan.volumes[0].warnings
    );
}
