mod common;

use common::cli::series_json;
use common::*;
use trasluz::dicom::parse_dicom;
use trasluz::volume::{assemble_series, load_volume, scan_directory};

const UID: &str = "1.2.826.0.1.3680043.8.498.1200.1";
const TAG_TRIGGER_TIME: Tag = (0x0018, 0x1060);
const TAG_ACQUISITION_NUMBER: Tag = (0x0020, 0x0012);
const TAG_TEMPORAL_POSITION_IDENTIFIER: Tag = (0x0020, 0x0100);
const TAG_CARDIAC_CYCLE_POSITION: Tag = (0x0018, 0x9236);
const TAG_ACQUISITION_TIME: Tag = (0x0008, 0x0032);
const TAG_CONTENT_TIME: Tag = (0x0008, 0x0033);
#[test]
fn positions_within_hundredth_mm_are_same_slice_and_split() {
    let dir = TempDir::new("near_duplicate_positions");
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
fn dynamic_per_image_trigger_time_splits_by_temporal_order() {
    let dir = TempDir::new("dynamic_trigger");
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
fn two_passes_across_two_beds_join_by_position_and_temporal_order() {
    let dir = TempDir::new("two_pass_two_bed");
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
fn classic_three_plane_localizer_splits_by_orientation() {
    let dir = TempDir::new("localizer_split");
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
fn cardiac_cycle_position_uses_ps36_tag_0018_9236() {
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

#[test]
fn blank_slices_at_different_time_points_are_not_dropped_as_duplicates() {
    let dir = TempDir::new("blank_timepoints");
    let uid = "1.2.3.9904.1";
    for phase in 0..3usize {
        for slice in 0..4usize {
            let value = if slice == 0 {
                0
            } else {
                (phase * 10 + slice) as i32
            };
            let mut spec = ImageSpec::new(uid, 1, 1, vec![value]);
            spec.ipp = [0.0, 0.0, slice as f64 * 2.0];
            spec.slice_spacing_hint = Some(2.0);
            spec.instance_number = (phase * 100 + slice + 1) as i32;
            dir.write(&format!("blank/p{phase}_s{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let scan = scan_directory(&dir.path().join("blank")).expect("scan time points");
    assert_eq!(scan.volumes.len(), 3, "skipped: {:?}", scan.skipped);
    assert!(
        scan.volumes.iter().all(|volume| volume.slices == 4),
        "blank slices must stay in every time point: {:?}",
        scan.volumes.iter().map(|v| v.slices).collect::<Vec<_>>()
    );
}

#[test]
fn duplicate_filter_requires_identical_full_position() {
    let dir = TempDir::new("full_position_duplicate");
    let uid = "1.2.3.9904.2";
    for (name, x) in [("a", 0.0), ("b", 200.0)] {
        let mut spec = ImageSpec::new(uid, 1, 1, vec![7]);
        spec.ipp = [x, 0.0, 0.0];
        dir.write(&format!("far/{name}.dcm"), &image_bytes(&spec));
    }
    let scan = scan_directory(&dir.path().join("far")).expect("scan in-plane-separated slices");
    assert!(
        scan.volumes.is_empty(),
        "slices 200 mm apart in-plane must not be dropped as one duplicate: {:?}",
        scan.volumes
    );
    assert!(
        !scan.skipped.is_empty(),
        "the inconsistent series must be reported skipped"
    );
}

fn dynamic_spec(uid: &str, phase: usize, slice: usize, tag: Tag, time: &str) -> ImageSpec {
    let mut spec = ImageSpec::new(uid, 1, 1, vec![(phase * 100 + slice * 10) as i32]);
    spec.ipp = [0.0, 0.0, slice as f64 * 2.0];
    spec.slice_spacing_hint = Some(2.0);
    spec.instance_number = (phase * 10 + slice + 1) as i32;
    spec.extra_elements = vec![explicit_elem(tag, "TM", time.as_bytes())];
    spec
}

fn check_dynamic_times(tag: Tag, phase_times: [[&str; 3]; 2]) {
    let dir = TempDir::new("dynamic_times");
    let uid = "1.2.3.9941.1";
    for (phase, times) in phase_times.iter().enumerate() {
        for (slice, time) in times.iter().enumerate() {
            let spec = dynamic_spec(uid, phase, slice, tag, time);
            dir.write(&format!("p{phase}_s{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let scan = scan_directory(dir.path()).expect("scan dynamic series");
    assert_eq!(
        scan.volumes.len(),
        2,
        "expected two phase volumes: {:?}",
        scan.skipped
    );
    for volume in &scan.volumes {
        assert_eq!(volume.slices, 3);
        let loaded = load_volume(dir.path(), &volume.series_uid).expect("load phase volume");
        let values: Vec<i32> = (0..3)
            .map(|z| loaded.probe(0, 0, z).unwrap().value as i32)
            .collect();
        assert!(
            values == vec![0, 10, 20] || values == vec![100, 110, 120],
            "slices were swapped between phases by time ordering: {values:?} (desc: {:?})",
            volume.description
        );
    }
}

#[test]
fn dynamic_series_ignores_unsorted_acquisition_and_content_times() {
    check_dynamic_times(
        TAG_ACQUISITION_TIME,
        [
            ["100000", "100400", "100200"],
            ["100100", "100300", "100500"],
        ],
    );
    check_dynamic_times(
        TAG_CONTENT_TIME,
        [
            ["235950", "000050", "235958"],
            ["235955", "000010", "000020"],
        ],
    );
}

#[test]
fn acquisition_and_content_time_still_distinguish_duplicates() {
    let dir = TempDir::new("duplicate_time");
    let uid = "1.2.3.9941.2";
    for (index, time) in ["100000", "100001"].into_iter().enumerate() {
        let mut spec = ImageSpec::new(uid, 1, 1, vec![7]);
        spec.ipp = [0.0, 0.0, 0.0];
        spec.instance_number = 1;
        spec.extra_elements = vec![explicit_elem(TAG_CONTENT_TIME, "TM", time.as_bytes())];
        dir.write(&format!("d{index}.dcm"), &image_bytes(&spec));
    }
    let scan = scan_directory(dir.path()).expect("scan duplicate time");
    assert!(
        scan.volumes.iter().all(|volume| !volume
            .warnings
            .iter()
            .any(|w| w.contains("dropped duplicate"))),
        "time points must not be dropped as exact duplicates: {:?}",
        scan.volumes
    );
    assert!(
        !scan.skipped.is_empty() || scan.volumes.len() == 2,
        "different content times must not be silently collapsed: volumes={:?} skipped={:?}",
        scan.volumes.len(),
        scan.skipped
    );
}

#[test]
fn exact_duplicate_slice_is_dropped_with_warning_but_differing_pixels_refused() {
    let dir = TempDir::new("duplicate");
    let mut specs = vec![
        slice_spec(UID, 1, 1, vec![11], [0.0, 0.0, 0.0]),
        slice_spec(UID, 1, 1, vec![22], [0.0, 0.0, 2.0]),
        slice_spec(UID, 1, 1, vec![33], [0.0, 0.0, 4.0]),
    ];
    let duplicate = slice_spec(UID, 1, 1, vec![22], [0.0, 0.0, 2.0]);
    specs.push(duplicate);
    for (index, spec) in specs.iter().enumerate() {
        dir.write(&format!("slice_{index}.dcm"), &image_bytes(spec));
    }

    let parsed = series_json(dir.path());
    let series = parsed["series"].as_array().expect("series");
    assert_eq!(
        series.len(),
        1,
        "duplicate slice must not reject series: {parsed}"
    );
    assert_eq!(series[0]["slices"], 3);
    let warnings = series[0]["warnings"].as_array().expect("warnings");
    assert!(
        warnings.iter().any(|warning| {
            let text = warning.as_str().unwrap().to_lowercase();
            text.contains("duplicate") && (text.contains("drop") || text.contains("identical"))
        }),
        "warnings should mention dropped identical duplicate: {warnings:?}"
    );
    let scan = scan_directory(dir.path()).expect("scan directory");
    let volume = &scan.volumes[0];
    assert_eq!(volume.slices, 3);
    assert_eq!(volume.probe(0, 0, 0).unwrap().value, 11.0);
    assert_eq!(volume.probe(0, 0, 1).unwrap().value, 22.0);
    assert_eq!(volume.probe(0, 0, 2).unwrap().value, 33.0);

    let a = parse_dicom(&image_bytes(&slice_spec(
        UID,
        1,
        1,
        vec![1],
        [0.0, 0.0, 0.0],
    )))
    .expect("parse a");
    let b = parse_dicom(&image_bytes(&slice_spec(
        UID,
        1,
        1,
        vec![2],
        [0.0, 0.0, 0.0],
    )))
    .expect("parse b");
    let err = assemble_series(&[a, b]).expect_err("differing pixels must not be merged");
    assert!(
        err.to_string().to_lowercase().contains("duplicate"),
        "{err}"
    );
}

#[test]
fn series_with_different_image_sizes_splits_by_size() {
    let dir = TempDir::new("sizes");
    let mut small0 = slice_spec(UID, 2, 2, vec![1, 2, 3, 4], [0.0, 0.0, 0.0]);
    let mut small1 = slice_spec(UID, 2, 2, vec![5, 6, 7, 8], [0.0, 0.0, 2.0]);
    small0.ipp = [0.0, 0.0, 0.0];
    small1.ipp = [0.0, 0.0, 2.0];
    let big0 = slice_spec(UID, 3, 3, (1..=9).collect(), [0.0, 0.0, 0.0]);
    let big1 = slice_spec(UID, 3, 3, (10..=18).collect(), [0.0, 0.0, 2.0]);
    for (name, spec) in [
        ("small0.dcm", &small0),
        ("small1.dcm", &small1),
        ("big0.dcm", &big0),
        ("big1.dcm", &big1),
    ] {
        dir.write(name, &image_bytes(spec));
    }

    let parsed = series_json(dir.path());
    let series = parsed["series"].as_array().expect("series");
    assert_eq!(
        series.len(),
        2,
        "sizes must split into two volumes: {parsed}"
    );
    let mut seen_sizes = Vec::new();
    for entry in series {
        let rows = entry["rows"].as_u64().unwrap();
        let cols = entry["cols"].as_u64().unwrap();
        assert_eq!(rows, cols);
        assert_eq!(entry["slices"], 2);
        let uid = entry["uid"].as_str().unwrap();
        assert!(uid.starts_with(&format!("{UID}#")), "{uid}");
        let description = entry["description"].as_str().unwrap_or("").to_lowercase();
        assert!(
            description.contains("dimension") || description.contains("size"),
            "description should name size: {entry}"
        );
        seen_sizes.push(rows);
    }
    seen_sizes.sort_unstable();
    assert_eq!(seen_sizes, vec![2, 3]);

    let images = [
        parse_dicom(&image_bytes(&small0)).unwrap(),
        parse_dicom(&image_bytes(&small1)).unwrap(),
        parse_dicom(&image_bytes(&big0)).unwrap(),
        parse_dicom(&image_bytes(&big1)).unwrap(),
    ];
    let err = assemble_series(&images).expect_err("direct API reports multiple volumes");
    assert!(
        err.to_string().to_lowercase().contains("dimension"),
        "{err}"
    );
}

#[test]
fn mixed_4mm_and_7mm_slice_intervals_assemble_at_true_positions_with_warning() {
    let z_positions = [0.0, 4.0, 8.0, 15.0, 19.0, 23.0];
    let images: Vec<_> = z_positions
        .iter()
        .enumerate()
        .map(|(index, &z)| {
            let mut spec = slice_spec(UID, 1, 1, vec![index as i32 + 1], [0.0, 0.0, z]);
            let hint = if z < 15.0 { 4.0 } else { 7.0 };
            spec.slice_spacing_hint = Some(hint);
            spec.slice_thickness = Some(hint);
            parse_dicom(&image_bytes(&spec)).expect("parse mixed interval slice")
        })
        .collect();
    let volume = assemble_series(&images).expect("mixed 4/7 mm intervals must assemble");
    assert_eq!(volume.slices, 6);
    assert_eq!(volume.z_positions_mm, z_positions);
    assert!(
        volume.warnings.iter().any(|warning| {
            let text = warning.to_lowercase();
            text.contains("spacing")
                && (text.contains("inconsistent") || text.contains("non-uniform"))
        }),
        "warnings should report mixed spacing: {:?}",
        volume.warnings
    );
    for (z, &expected_z) in z_positions.iter().enumerate() {
        let probe = volume.probe(0, 0, z).unwrap();
        assert!((probe.patient_mm[2] - expected_z).abs() < 1e-9);
    }
}
