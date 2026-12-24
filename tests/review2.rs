mod common;

use std::path::Path;
use std::process::Command;

use common::*;
use voxel::dicom::parse_dicom;
use voxel::volume::{load_volume, scan_directory};

const TAG_TRIGGER_TIME: Tag = (0x0018, 0x1060);
const TAG_ACQUISITION_NUMBER: Tag = (0x0020, 0x0012);
const TAG_TEMPORAL_POSITION_IDENTIFIER: Tag = (0x0020, 0x0100);
const TAG_CARDIAC_CYCLE_POSITION: Tag = (0x0018, 0x9236);

fn dir_arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn cli_voxel_env(args: &[String], key: &str, value: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_voxel"))
        .args(args)
        .env(key, value)
        .output()
        .expect("run voxel binary")
}

#[test]
fn review2_positions_within_hundredth_mm_are_same_slice_and_split() {
    let dir = TempDir::new("review2_near_duplicate_positions");
    let uid = "1.2.3.7001.1";
    for phase in 0..2usize {
        for slice in 0..3usize {
            let mut spec = ImageSpec::new(uid, 1, 1, vec![(phase * 100 + slice * 10) as i32]);
            spec.ipp = [0.0, 0.0, slice as f64 * 2.0 + phase as f64 * 0.001];
            spec.slice_spacing_hint = Some(2.0);
            spec.extra_elements = vec![
                explicit_elem(
                    TAG_ACQUISITION_NUMBER,
                    "IS",
                    (phase + 1).to_string().as_bytes(),
                ),
                explicit_elem(
                    TAG_TEMPORAL_POSITION_IDENTIFIER,
                    "IS",
                    (phase + 1).to_string().as_bytes(),
                ),
            ];
            dir.write(&format!("p{phase}_s{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let scan = scan_directory(dir.path()).expect("scan series");
    assert_eq!(
        scan.volumes.len(),
        2,
        "near-identical positions must be treated as the same slice location and split: {:?}",
        scan.skipped
    );
    for volume in &scan.volumes {
        assert_eq!(volume.slices, 3, "each time point has 3 slices");
        assert!(
            (volume.spacing_mm[0] - 2.0).abs() < 0.05,
            "split spacing should be about 2 mm, not 0.001 mm: {}",
            volume.spacing_mm[0]
        );
    }
}

#[test]
fn review2_dynamic_per_image_trigger_time_splits_by_temporal_order() {
    let dir = TempDir::new("review2_dynamic_trigger");
    let uid = "1.2.3.7001.2";
    for phase in 0..2usize {
        for slice in 0..6usize {
            let mut spec = ImageSpec::new(uid, 1, 1, vec![(phase * 100 + slice) as i32]);
            spec.ipp = [0.0, 0.0, slice as f64 * 2.0];
            spec.slice_spacing_hint = Some(2.0);
            spec.extra_elements = vec![explicit_elem(
                TAG_TRIGGER_TIME,
                "DS",
                format!("{:.1}", phase as f64 * 1000.0 + slice as f64 * 10.0).as_bytes(),
            )];
            dir.write(
                &format!("phase{phase}_slice{slice}.dcm"),
                &image_bytes(&spec),
            );
        }
    }
    let scan = scan_directory(dir.path()).expect("scan dynamic series");
    assert_eq!(
        scan.volumes.len(),
        2,
        "2 phases x 6 slices must not shatter into one-slice volumes: {:?}",
        scan.skipped
    );
    for volume in &scan.volumes {
        assert_eq!(volume.slices, 6, "each phase volume has 6 slices");
    }
    let mut bases = Vec::new();
    for volume in &scan.volumes {
        let loaded = load_volume(dir.path(), &volume.series_uid).expect("load split phase");
        bases.push(loaded.probe(0, 0, 0).unwrap().value as i32);
    }
    bases.sort();
    assert_eq!(bases, vec![0, 100]);
}

#[test]
fn review2_two_passes_across_two_beds_join_by_position_and_temporal_order() {
    let dir = TempDir::new("review2_two_pass_two_bed");
    let uid = "1.2.3.7001.3";
    for pass in 0..2usize {
        for bed in 0..2usize {
            for slice in 0..4usize {
                let mut spec =
                    ImageSpec::new(uid, 1, 1, vec![(pass * 100 + bed * 10 + slice) as i32]);
                spec.ipp = [0.0, 0.0, bed as f64 * 100.0 + slice as f64 * 2.0];
                spec.slice_spacing_hint = Some(2.0);
                spec.extra_elements = vec![explicit_elem(
                    TAG_ACQUISITION_NUMBER,
                    "IS",
                    (pass * 2 + bed + 1).to_string().as_bytes(),
                )];
                dir.write(
                    &format!("pass{pass}_bed{bed}_slice{slice}.dcm"),
                    &image_bytes(&spec),
                );
            }
        }
    }
    let scan = scan_directory(dir.path()).expect("scan pass/bed series");
    assert_eq!(
        scan.volumes.len(),
        2,
        "two passes over two beds must form 2 volumes of 8, not 4 volumes of 4: {:?}",
        scan.skipped
    );
    for volume in &scan.volumes {
        assert_eq!(volume.slices, 8, "each pass covers both beds (8 slices)");
    }
    let mut bases = Vec::new();
    let mut positions = Vec::new();
    for volume in &scan.volumes {
        let loaded = load_volume(dir.path(), &volume.series_uid).expect("load split pass");
        bases.push(loaded.probe(0, 0, 0).unwrap().value as i32);
        let mut zs: Vec<f64> = (0..loaded.slices)
            .map(|z| loaded.probe(0, 0, z).unwrap().patient_mm[2])
            .collect();
        zs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        positions.push(zs);
    }
    bases.sort();
    assert_eq!(bases, vec![0, 100]);
    for zs in positions {
        assert_eq!(zs.len(), 8);
        assert!(zs.iter().any(|z| (*z - 0.0).abs() < 1e-9));
        assert!(zs.iter().any(|z| (*z - 100.0).abs() < 1e-9));
    }
}

#[test]
fn review2_classic_three_plane_localizer_splits_by_orientation() {
    let dir = TempDir::new("review2_localizer_split");
    let uid = "1.2.3.7001.4";
    let orientations = [
        ([1.0, 0.0, 0.0, 0.0, 1.0, 0.0], 10),
        ([1.0, 0.0, 0.0, 0.0, 0.0, -1.0], 20),
        ([0.0, 1.0, 0.0, 0.0, 0.0, 1.0], 30),
    ];
    for (index, (iop, value)) in orientations.into_iter().enumerate() {
        let mut spec = ImageSpec::new(uid, 1, 1, vec![value]);
        spec.iop = iop;
        spec.ipp = [0.0, 0.0, 0.0];
        dir.write(&format!("loc_{index}.dcm"), &image_bytes(&spec));
    }
    let scan = scan_directory(dir.path()).expect("scan localizer");
    assert_eq!(
        scan.volumes.len(),
        3,
        "classic 3-plane localizer must split into three orientation volumes: {:?}",
        scan.skipped
    );
    let mut values = Vec::new();
    for volume in &scan.volumes {
        assert_eq!(volume.slices, 1);
        assert!(
            volume
                .description
                .as_deref()
                .unwrap_or("")
                .to_lowercase()
                .contains("orientation"),
            "split description should mention orientation: {:?}",
            volume.description
        );
        let loaded = load_volume(dir.path(), &volume.series_uid).expect("load localizer plane");
        values.push(loaded.probe(0, 0, 0).unwrap().value as i32);
    }
    values.sort();
    assert_eq!(values, vec![10, 20, 30]);
}

#[test]
fn review2_cli_applies_total_volume_memory_budget() {
    let dir = TempDir::new("review2_cli_total_budget");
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
    let output = cli_voxel_env(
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
        "VOXEL_DECODE_MEMORY_MB",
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

#[test]
fn review2_cardiac_cycle_position_uses_ps36_tag_0018_9236() {
    let uid = "1.2.3.7001.6";
    let mut spec = ImageSpec::new(uid, 1, 1, vec![7]);
    spec.extra_elements = vec![explicit_elem(
        TAG_CARDIAC_CYCLE_POSITION,
        "CS",
        b"END_SYSTOLE",
    )];
    let image = parse_dicom(&image_bytes(&spec)).expect("parse cardiac cycle position tag");
    assert_eq!(
        image.frame_metadata[0].cardiac_cycle_position.as_deref(),
        Some("END_SYSTOLE")
    );
}
