mod common;

use common::*;
use trasluz::dicom::{DicomImage, parse_dicom};
use trasluz::error::Error;
use trasluz::volume::{
    ProbeResult, Volume, assemble_series, group_by_series, load_images_from_dir, load_volumes,
    scan_directory,
};

fn base_spec(
    series: &str,
    rows: u16,
    cols: u16,
    samples: Vec<i32>,
    spacing: [f64; 2],
    ipp: [f64; 3],
) -> ImageSpec {
    let mut spec = ImageSpec::new(series, rows, cols, samples);
    spec.spacing = spacing;
    spec.ipp = ipp;
    spec
}

fn parse_specs(specs: &[ImageSpec]) -> Vec<DicomImage> {
    specs
        .iter()
        .map(|spec| parse_dicom(&image_bytes(spec)).expect("parse synthetic slice"))
        .collect()
}

fn assemble_specs(specs: &[ImageSpec]) -> Result<Volume, Error> {
    let images = parse_specs(specs);
    assemble_series(&images)
}

fn assert_approx(actual: f64, expected: f64, tolerance: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{label}: expected {expected}, got {actual}"
    );
}

const SERIES_A: &str = "1.2.826.0.1.3680043.8.498.200.1";
const SERIES_B: &str = "1.2.826.0.1.3680043.8.498.200.2";

#[test]
fn groups_by_series_uid_and_summarizes() {
    let dir = TempDir::new("grouping");
    let a0 = base_spec(
        SERIES_A,
        2,
        2,
        vec![1, 2, 3, 4],
        [0.5, 0.25],
        [0.0, 0.0, 0.0],
    );
    let a1 = base_spec(
        SERIES_A,
        2,
        2,
        vec![5, 6, 7, 8],
        [0.5, 0.25],
        [0.0, 0.0, 2.0],
    );
    let b0 = base_spec(SERIES_B, 1, 2, vec![9, 10], [1.0, 1.0], [0.0, 0.0, 0.0]);
    let mut b1 = base_spec(SERIES_B, 1, 2, vec![11, 12], [1.0, 1.0], [0.0, 0.0, 1.0]);
    b1.modality = "MR".to_string();
    let mut b0 = b0;
    b0.modality = "MR".to_string();

    dir.write("z_file.dcm", &image_bytes(&a1));
    dir.write("other.dcm", &image_bytes(&b0));
    dir.write("a_file.dcm", &image_bytes(&a0));
    dir.write("b_file.dcm", &image_bytes(&b1));

    let images = load_images_from_dir(dir.path()).expect("load directory");
    assert_eq!(images.len(), 4);
    let grouped = group_by_series(images);
    assert_eq!(grouped.len(), 2);
    assert_eq!(grouped[SERIES_A].len(), 2);
    assert_eq!(grouped[SERIES_B].len(), 2);

    let volumes = load_volumes(dir.path()).expect("assemble volumes");
    assert_eq!(volumes.len(), 2);
    assert!(volumes[0].series_uid < volumes[1].series_uid);

    let summary_a = volumes
        .iter()
        .find(|v| v.series_uid == SERIES_A)
        .expect("series A")
        .summary();
    assert_eq!(summary_a.uid, SERIES_A);
    assert_eq!(summary_a.modality, "CT");
    assert_eq!(summary_a.rows, 2);
    assert_eq!(summary_a.cols, 2);
    assert_eq!(summary_a.slices, 2);
    assert_eq!(summary_a.spacing_mm, [2.0, 0.5, 0.25]);
    assert!(summary_a.warnings.is_empty());

    let summary_b = volumes
        .iter()
        .find(|v| v.series_uid == SERIES_B)
        .expect("series B")
        .summary();
    assert_eq!(summary_b.uid, SERIES_B);
    assert_eq!(summary_b.modality, "MR");
    assert_eq!(summary_b.rows, 1);
    assert_eq!(summary_b.cols, 2);
    assert_eq!(summary_b.slices, 2);
    assert_eq!(summary_b.spacing_mm, [1.0, 1.0, 1.0]);
    assert!(summary_b.warnings.is_empty());
}

#[test]
fn orders_by_position_not_filename_or_instance_number() {
    let dir = TempDir::new("ordering");
    // Filename order and InstanceNumber order both put z=4 first.
    let mut s4 = base_spec(
        SERIES_A,
        2,
        2,
        vec![40, 41, 42, 43],
        [1.0, 0.5],
        [1.0, 2.0, 4.0],
    );
    s4.instance_number = 1;
    let mut s2 = base_spec(
        SERIES_A,
        2,
        2,
        vec![20, 21, 22, 23],
        [1.0, 0.5],
        [1.0, 2.0, 2.0],
    );
    s2.instance_number = 2;
    let mut s0 = base_spec(
        SERIES_A,
        2,
        2,
        vec![10, 11, 12, 13],
        [1.0, 0.5],
        [1.0, 2.0, 0.0],
    );
    s0.instance_number = 3;

    dir.write("a_z4.dcm", &image_bytes(&s4));
    dir.write("b_z2.dcm", &image_bytes(&s2));
    dir.write("c_z0.dcm", &image_bytes(&s0));

    let volumes = load_volumes(dir.path()).expect("assemble");
    assert_eq!(volumes.len(), 1);
    let volume = &volumes[0];
    assert_eq!(volume.spacing_mm, [2.0, 1.0, 0.5]);
    assert!(volume.warnings.is_empty());

    let d = volume.probe(0, 0, 0).unwrap();
    assert_eq!(d.value, 10.0);
    assert_eq!(d.patient_mm[2], 0.0);
    assert_eq!(volume.probe(1, 1, 0).unwrap().value, 13.0);
    assert_eq!(volume.probe(1, 1, 1).unwrap().value, 23.0);
    assert_eq!(volume.probe(1, 1, 2).unwrap().value, 43.0);

    let p = volume.probe(1, 1, 2).unwrap();
    assert_approx(p.patient_mm[0], 1.5, 1e-9, "patient x");
    assert_approx(p.patient_mm[1], 3.0, 1e-9, "patient y");
    assert_approx(p.patient_mm[2], 4.0, 1e-9, "patient z");
}

#[test]
fn flipped_normal_axial_index_zero_is_most_inferior() {
    // Row direction +X, column direction -Y gives cross-product normal -Z.
    let flipped_iop = [1.0, 0.0, 0.0, 0.0, -1.0, 0.0];
    let make = |z: f64, value: i32| {
        let mut spec = base_spec(SERIES_A, 1, 1, vec![value], [1.0, 1.0], [0.0, 0.0, z]);
        spec.iop = flipped_iop;
        spec
    };
    let images = parse_specs(&[make(2.0, 7), make(0.0, 5), make(1.0, 6)]);
    let volume = assemble_series(&images).expect("assemble flipped-normal stack");

    assert_eq!(volume.normal, [0.0, 0.0, 1.0]);
    assert_eq!(volume.slices, 3);
    let p0 = volume.probe(0, 0, 0).unwrap();
    let p1 = volume.probe(0, 0, 1).unwrap();
    let p2 = volume.probe(0, 0, 2).unwrap();
    assert_eq!(p0.value, 5.0);
    assert_eq!(p1.value, 6.0);
    assert_eq!(p2.value, 7.0);
    assert_approx(p0.patient_mm[2], 0.0, 1e-9, "z0");
    assert_approx(p1.patient_mm[2], 1.0, 1e-9, "z1");
    assert_approx(p2.patient_mm[2], 2.0, 1e-9, "z2");
}

#[test]
fn probe_rescales_signed_pixels_and_reports_patient_mm() {
    let mut s0 = base_spec(
        SERIES_A,
        2,
        2,
        vec![-100, 0, 50, 100],
        [0.75, 0.5],
        [10.0, 20.0, 5.0],
    );
    s0.pixel_representation = 1;
    s0.slope = 2.0;
    s0.intercept = -50.0;

    let mut s1 = base_spec(
        SERIES_A,
        2,
        2,
        vec![-2048, 10, 20, 30],
        [0.75, 0.5],
        [10.0, 20.0, 7.0],
    );
    s1.pixel_representation = 1;
    s1.slope = 0.5;
    s1.intercept = 100.0;

    let volume = assemble_specs(&[s1, s0]).expect("assemble signed series");

    let p_neg = volume.probe(0, 0, 0).unwrap();
    assert_eq!(
        p_neg,
        ProbeResult {
            value: -250.0,
            patient_mm: [10.0, 20.0, 5.0],
            channels: None,
        }
    );
    let p_mid = volume.probe(1, 0, 0).unwrap();
    assert_eq!(p_mid.value, -50.0);
    assert_approx(p_mid.patient_mm[0], 10.5, 1e-9, "x");
    assert_approx(p_mid.patient_mm[1], 20.0, 1e-9, "y");
    assert_approx(p_mid.patient_mm[2], 5.0, 1e-9, "z");

    // Slice 1 has its own slope/intercept.
    let p_s1 = volume.probe(0, 1, 1).unwrap();
    assert_eq!(p_s1.value, 110.0);
    assert_approx(p_s1.patient_mm[0], 10.0, 1e-9, "x1");
    assert_approx(p_s1.patient_mm[1], 20.75, 1e-9, "y1");
    assert_approx(p_s1.patient_mm[2], 7.0, 1e-9, "z1");
    let p_s1_corner = volume.probe(1, 1, 1).unwrap();
    assert_eq!(p_s1_corner.value, 115.0);
    assert_approx(p_s1_corner.patient_mm[0], 10.5, 1e-9, "x2");
    assert_approx(p_s1_corner.patient_mm[1], 20.75, 1e-9, "y2");

    assert!(volume.probe(2, 0, 0).is_err());
    assert!(volume.probe(0, 2, 0).is_err());
    assert!(volume.probe(0, 0, 2).is_err());
}

#[test]
fn duplicate_slice_is_refused() {
    let s0 = base_spec(SERIES_A, 1, 1, vec![1], [1.0, 1.0], [0.0, 0.0, 0.0]);
    let s1 = base_spec(SERIES_A, 1, 1, vec![2], [1.0, 1.0], [0.0, 0.0, 0.0]);
    let err = assemble_specs(&[s0, s1]).expect_err("duplicate must be refused");
    assert!(matches!(err, Error::Geometry(_)));
    let message = err.to_string().to_lowercase();
    assert!(message.contains("duplicate"), "message: {err}");
}

#[test]
fn gantry_tilt_is_refused() {
    let s0 = base_spec(SERIES_A, 1, 1, vec![1], [1.0, 1.0], [0.0, 0.0, 0.0]);
    let s1 = base_spec(SERIES_A, 1, 1, vec![2], [1.0, 1.0], [0.0, 1.0, 1.0]);
    let s2 = base_spec(SERIES_A, 1, 1, vec![3], [1.0, 1.0], [0.0, 0.0, 2.0]);
    let err = assemble_specs(&[s0, s1, s2]).expect_err("gantry tilt must be refused");
    assert!(matches!(err, Error::Geometry(_)));
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("gantry tilt") || message.contains("in-plane"),
        "message: {err}"
    );
}

#[test]
fn missing_slice_is_warned_and_gap_preserved() {
    let s0 = base_spec(SERIES_A, 1, 1, vec![10], [1.0, 1.0], [0.0, 0.0, 0.0]);
    let s1 = base_spec(SERIES_A, 1, 1, vec![20], [1.0, 1.0], [0.0, 0.0, 2.0]);
    let s2 = base_spec(SERIES_A, 1, 1, vec![30], [1.0, 1.0], [0.0, 0.0, 6.0]);
    let s3 = base_spec(SERIES_A, 1, 1, vec![40], [1.0, 1.0], [0.0, 0.0, 8.0]);
    let volume = assemble_specs(&[s2, s0, s3, s1]).expect("assemble with gap");

    assert_eq!(volume.spacing_mm, [2.0, 1.0, 1.0]);
    assert_eq!(volume.z_positions_mm, vec![0.0, 2.0, 6.0, 8.0]);
    assert_eq!(volume.warnings.len(), 1, "warnings: {:?}", volume.warnings);
    assert!(
        volume.warnings[0].to_lowercase().contains("missing"),
        "warning: {}",
        volume.warnings[0]
    );
    assert_eq!(volume.probe(0, 0, 2).unwrap().value, 30.0);
    assert_approx(
        volume.probe(0, 0, 2).unwrap().patient_mm[2],
        6.0,
        1e-9,
        "z2",
    );
    assert_approx(
        volume.probe(0, 0, 3).unwrap().patient_mm[2],
        8.0,
        1e-9,
        "z3",
    );
}

#[test]
fn spacing_hint_detects_missing_slice() {
    let mut s0 = base_spec(SERIES_A, 1, 1, vec![1], [1.0, 1.0], [0.0, 0.0, 0.0]);
    let mut s1 = base_spec(SERIES_A, 1, 1, vec![2], [1.0, 1.0], [0.0, 0.0, 4.0]);
    s0.slice_spacing_hint = Some(2.0);
    s1.slice_spacing_hint = Some(2.0);
    let volume = assemble_specs(&[s0, s1]).expect("assemble hinted gap");

    assert_eq!(volume.spacing_mm[0], 2.0);
    assert_eq!(volume.z_positions_mm, vec![0.0, 4.0]);
    assert_eq!(volume.warnings.len(), 1);
    assert!(volume.warnings[0].to_lowercase().contains("missing"));
    assert_approx(
        volume.probe(0, 0, 1).unwrap().patient_mm[2],
        4.0,
        1e-9,
        "z1",
    );
}

#[test]
fn inconsistent_series_geometry_is_refused() {
    // Orientation mismatch.
    let mut a0 = base_spec(SERIES_A, 1, 1, vec![1], [1.0, 1.0], [0.0, 0.0, 0.0]);
    let mut a1 = base_spec(SERIES_A, 1, 1, vec![2], [1.0, 1.0], [0.0, 0.0, 1.0]);
    a1.iop = [1.0, 0.0, 0.0, 0.0, -1.0, 0.0];
    let err = assemble_specs(&[a0.clone(), a1]).expect_err("orientation mismatch");
    assert!(matches!(err, Error::Geometry(_)));
    assert!(err.to_string().to_lowercase().contains("orientation"));

    // Pixel spacing mismatch.
    let b1 = base_spec(SERIES_A, 1, 1, vec![2], [2.0, 1.0], [0.0, 0.0, 1.0]);
    let err = assemble_specs(&[a0.clone(), b1.clone()]).expect_err("spacing mismatch");
    assert!(matches!(err, Error::Geometry(_)));
    assert!(err.to_string().to_lowercase().contains("spacing"));

    // Dimension mismatch.
    let b2 = base_spec(SERIES_A, 2, 1, vec![2, 3], [1.0, 1.0], [0.0, 0.0, 1.0]);
    let err = assemble_specs(&[a0.clone(), b2]).expect_err("dimension mismatch");
    assert!(matches!(err, Error::Geometry(_)));
    assert!(err.to_string().to_lowercase().contains("dimension"));

    // Modality mismatch.
    let mut b3 = base_spec(SERIES_A, 1, 1, vec![2], [1.0, 1.0], [0.0, 0.0, 1.0]);
    b3.modality = "MR".to_string();
    let err = assemble_specs(&[a0.clone(), b3]).expect_err("modality mismatch");
    assert!(matches!(err, Error::Geometry(_)));
    assert!(err.to_string().to_lowercase().contains("modality"));

    // Non-orthonormal orientation.
    a0.iop = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let err = assemble_specs(&[a0]).expect_err("non-orthogonal orientation");
    assert!(matches!(err, Error::Geometry(_)));
}

#[test]
fn multiframe_is_refused_by_volume_assembly() {
    let mut spec = base_spec(SERIES_A, 1, 1, vec![1, 2], [1.0, 1.0], [0.0, 0.0, 0.0]);
    spec.number_of_frames = Some(2);
    let image = parse_dicom(&image_bytes(&spec)).expect("parse multiframe");
    assert_eq!(image.frames.len(), 2);
    let err = assemble_series(&[image]).expect_err("multi-frame must be refused");
    assert!(matches!(err, Error::Geometry(_)));
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("multi-frame") || message.contains("frame"),
        "message: {err}"
    );
}

#[test]
fn oblique_stack_assembles_and_probes_along_slice_normal() {
    let angle = 30.0_f64.to_radians();
    let (sin, cos) = angle.sin_cos();
    // row = +X, col = [0, cos, sin] => normal = cross(row,col) = [0,-sin,cos]
    let iop = [1.0, 0.0, 0.0, 0.0, cos, sin];
    let normal = [0.0, -sin, cos];
    let s0 = {
        let mut s = base_spec(SERIES_A, 1, 1, vec![10], [1.0, 1.0], [0.0, 0.0, 0.0]);
        s.iop = iop;
        s
    };
    let s1 = {
        let mut s = base_spec(SERIES_A, 1, 1, vec![20], [1.0, 1.0], normal);
        s.iop = iop;
        s
    };
    let volume = assemble_specs(&[s1, s0]).expect("assemble oblique stack");
    assert_eq!(volume.warnings.len(), 1, "{:?}", volume.warnings);
    assert!(
        volume.warnings[0].to_lowercase().contains("tilted"),
        "warning: {}",
        volume.warnings[0]
    );
    assert!(
        volume.warnings[0].contains("30.000"),
        "warning should include angle: {}",
        volume.warnings[0]
    );
    assert_eq!(volume.spacing_mm, [1.0, 1.0, 1.0]);
    let p = volume.probe(0, 0, 1).unwrap();
    assert_eq!(p.value, 20.0);
    assert_approx(p.patient_mm[0], 0.0, 1e-9, "x");
    assert_approx(p.patient_mm[1], -sin, 1e-9, "y");
    assert_approx(p.patient_mm[2], cos, 1e-9, "z");
    assert_approx(volume.normal[1], -sin, 1e-9, "normal y");
    assert_approx(volume.normal[2], cos, 1e-9, "normal z");
}

#[test]
fn single_slice_spacing_falls_back_in_order() {
    let mut with_thickness = base_spec(SERIES_A, 1, 1, vec![1], [1.0, 1.0], [0.0, 0.0, 0.0]);
    with_thickness.slice_thickness = Some(2.5);
    let volume = assemble_specs(&[with_thickness]).expect("single slice");
    assert_eq!(volume.spacing_mm, [2.5, 1.0, 1.0]);

    let plain = base_spec(SERIES_A, 1, 1, vec![1], [0.5, 0.75], [0.0, 0.0, 0.0]);
    let volume = assemble_specs(&[plain]).expect("single slice plain");
    assert_eq!(volume.spacing_mm, [1.0, 0.5, 0.75]);
}

#[test]
fn directory_scan_reports_skipped_files_and_keeps_good_series() {
    let dir = TempDir::new("non_dicom");
    dir.write("not_dicom.txt", b"this is not a DICOM file");
    let scan = scan_directory(dir.path()).expect("scan directory");
    assert!(scan.volumes.is_empty());
    assert_eq!(scan.skipped.len(), 1);
    let entry = &scan.skipped[0];
    assert_eq!(entry.file.as_deref(), Some("not_dicom.txt"));
    assert_eq!(entry.uid, None);
    let message = entry.reason.to_lowercase();
    assert!(
        message.contains("dicm") || message.contains("part 10"),
        "reason: {}",
        entry.reason
    );
    assert!(
        load_images_from_dir(dir.path())
            .expect("tolerant image load")
            .is_empty()
    );

    let empty = TempDir::new("empty_dir");
    let scan = scan_directory(empty.path()).expect("scan empty directory");
    assert!(scan.volumes.is_empty());
    assert!(scan.skipped.is_empty());
    assert!(load_images_from_dir(empty.path()).unwrap().is_empty());
    assert!(load_volumes(empty.path()).unwrap().is_empty());
    let missing = empty.path().join("does_not_exist");
    assert!(load_images_from_dir(&missing).is_err());
    assert!(scan_directory(&missing).is_err());

    let mixed = TempDir::new("mixed_scan");
    mixed.write(
        "g0.dcm",
        &image_bytes(&base_spec(
            SERIES_A,
            1,
            1,
            vec![1],
            [1.0, 1.0],
            [0.0, 0.0, 0.0],
        )),
    );
    mixed.write(
        "g1.dcm",
        &image_bytes(&base_spec(
            SERIES_A,
            1,
            1,
            vec![2],
            [1.0, 1.0],
            [0.0, 0.0, 1.0],
        )),
    );
    mixed.write("notes.txt", b"notes");
    let scan = scan_directory(mixed.path()).expect("scan mixed directory");
    assert_eq!(scan.volumes.len(), 1);
    assert_eq!(scan.volumes[0].series_uid, SERIES_A);
    assert_eq!(scan.skipped.len(), 1);
    assert_eq!(scan.skipped[0].file.as_deref(), Some("notes.txt"));
}

#[test]
fn tilt_warning_threshold_is_about_half_a_degree() {
    let make_rotated_about_z = |angle_degrees: f64| {
        let angle = angle_degrees.to_radians();
        let (sin, cos) = angle.sin_cos();
        let iop = [cos, sin, 0.0, -sin, cos, 0.0];
        let mut s0 = base_spec(SERIES_A, 1, 1, vec![1], [1.0, 1.0], [0.0, 0.0, 0.0]);
        s0.iop = iop;
        let mut s1 = base_spec(SERIES_A, 1, 1, vec![2], [1.0, 1.0], [0.0, 0.0, 1.0]);
        s1.iop = iop;
        assemble_specs(&[s0, s1]).expect("assemble rotated stack")
    };

    let below = make_rotated_about_z(0.4);
    assert!(
        !below
            .warnings
            .iter()
            .any(|warning| warning.to_lowercase().contains("tilt")),
        "0.4 degrees should not trigger tilt warning: {:?}",
        below.warnings
    );

    let above = make_rotated_about_z(0.6);
    assert_eq!(above.warnings.len(), 1, "{:?}", above.warnings);
    let warning = &above.warnings[0];
    assert!(
        warning.to_lowercase().contains("tilted"),
        "warning: {warning}"
    );
    assert!(warning.contains("0.600"), "warning: {warning}");
    assert!(
        warning.to_lowercase().contains("degrees"),
        "warning: {warning}"
    );
}

#[test]
fn prompt_small_tilt_is_below_warning_threshold() {
    let iop = [1.0, -0.002, 0.0, 0.002, 1.0, 0.0];
    let mut s0 = base_spec(SERIES_A, 1, 1, vec![1], [1.0, 1.0], [0.0, 0.0, 0.0]);
    s0.iop = iop;
    let mut s1 = base_spec(SERIES_A, 1, 1, vec![2], [1.0, 1.0], [0.0, 0.0, 1.0]);
    s1.iop = iop;
    let volume = assemble_specs(&[s0, s1]).expect("assemble 0.1 degree tilted stack");
    assert!(
        !volume
            .warnings
            .iter()
            .any(|warning| warning.to_lowercase().contains("tilt")),
        "{:?}",
        volume.warnings
    );
}

#[test]
fn flipped_sagittal_slice_axis_is_canonically_ordered_for_probe() {
    // row=-Y, col=+Z gives raw normal -X; canonical ordering flips the slice
    // axis to +X so z index 0 is the most patient-right slice (minimum X).
    let iop = [0.0, -1.0, 0.0, 0.0, 0.0, 1.0];
    let mut right = base_spec(SERIES_A, 1, 1, vec![7], [1.0, 1.0], [-1.0, 0.0, 0.0]);
    right.iop = iop;
    let mut left = base_spec(SERIES_A, 1, 1, vec![9], [1.0, 1.0], [0.0, 0.0, 0.0]);
    left.iop = iop;
    let volume = assemble_specs(&[left, right]).expect("assemble flipped sagittal stack");

    assert_eq!(volume.normal, [1.0, 0.0, 0.0]);
    assert!(volume.warnings.is_empty(), "{:?}", volume.warnings);
    let p0 = volume.probe(0, 0, 0).unwrap();
    assert_eq!(p0.value, 7.0);
    assert_eq!(p0.patient_mm, [-1.0, 0.0, 0.0]);
    let p1 = volume.probe(0, 0, 1).unwrap();
    assert_eq!(p1.value, 9.0);
    assert_eq!(p1.patient_mm, [0.0, 0.0, 0.0]);
}

#[test]
fn rounded_oblique_and_real_world_ipp_tolerances_assemble_but_real_shear_is_refused() {
    let round2 = |value: f64| (value * 100.0).round() / 100.0;
    let angle = 20.0_f64.to_radians();
    let (sin, cos) = angle.sin_cos();
    let iop = [1.0, 0.0, 0.0, 0.0, cos, sin];
    let normal = [0.0, -sin, cos];
    let origin = [10.0, 20.0, 30.0];
    let mut specs = Vec::new();
    for slice in 0..3 {
        let offset = slice as f64 * 3.0;
        let ipp = [
            round2(origin[0] + normal[0] * offset),
            round2(origin[1] + normal[1] * offset),
            round2(origin[2] + normal[2] * offset),
        ];
        let mut spec = base_spec(SERIES_A, 1, 1, vec![slice + 1], [0.47, 0.47], ipp);
        spec.iop = iop;
        specs.push(spec);
    }
    let rounded_stack =
        assemble_specs(&specs).expect("2-decimal-rounded 20 degree oblique stack is valid");
    assert_eq!(rounded_stack.slices, 3);

    // Real-world GE coronal MR: 0.0012 mm rounding residual on 0.47 mm pixels.
    let ge = |z: f64, x: f64, value: i32| {
        base_spec(SERIES_A, 1, 1, vec![value], [0.47, 0.47], [x, 0.0, z])
    };
    let ge_volume = assemble_specs(&[ge(0.0, 0.0, 1), ge(2.0, 0.0012, 2), ge(4.0, 0.0024, 3)])
        .expect("tiny rounding residual on sub-mm pixels must assemble");
    assert_eq!(ge_volume.slices, 3);

    // A genuine linear shear is now assembled as gantry tilt.
    let shear = |z: f64, x: f64, value: i32| {
        base_spec(SERIES_A, 1, 1, vec![value], [0.47, 0.47], [x, 0.0, z])
    };
    let tilted = assemble_specs(&[shear(0.0, 0.0, 1), shear(2.0, 0.4, 2), shear(4.0, 0.8, 3)])
        .expect("linear shear is gantry tilt");
    assert!(
        tilted
            .warnings
            .iter()
            .any(|warning| warning.to_lowercase().contains("gantry tilt")),
        "warnings: {:?}",
        tilted.warnings
    );

    // Irregular offsets that no single shear explains are still refused.
    let err = assemble_specs(&[shear(0.0, 0.0, 1), shear(2.0, 0.4, 2), shear(4.0, 0.4, 3)])
        .expect_err("irregular in-plane offsets must remain refused");
    assert!(matches!(err, Error::Geometry(_)));
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("gantry tilt")
            && message.contains("in-plane")
            && (message.contains("irregular") || message.contains("single")),
        "message: {err}"
    );
}

#[test]
fn sheared_stack_assembles_with_true_probe_positions_and_tilt_warning() {
    let rows = 3u16;
    let cols = 4u16;
    let spacing_y = 1.0;
    let slice_spacing = 5.0;
    let in_plane_offset = 2.0;
    let origin = [10.0, 20.0, 30.0];
    let make = |k: usize, offset: f64| {
        let mut spec = base_spec(
            SERIES_A,
            rows,
            cols,
            (0..usize::from(rows) * usize::from(cols))
                .map(|i| (k * 10 + i) as i32)
                .collect(),
            [spacing_y, 1.0],
            [
                origin[0],
                origin[1] + offset * k as f64,
                origin[2] + slice_spacing * k as f64,
            ],
        );
        spec.slice_spacing_hint = Some(slice_spacing);
        spec
    };
    let volume = assemble_specs(&[
        make(0, in_plane_offset),
        make(1, in_plane_offset),
        make(2, in_plane_offset),
    ])
    .expect("sheared stack must assemble");
    assert_eq!(volume.slices, 3);
    assert_eq!(volume.z_positions_mm, vec![0.0, 5.0, 10.0]);
    let expected_angle = (in_plane_offset / slice_spacing).atan().to_degrees();
    assert!(
        volume.warnings.iter().any(|warning| {
            let lower = warning.to_lowercase();
            lower.contains("gantry tilt") && warning.contains(&format!("{expected_angle:.3}"))
        }),
        "warnings should include gantry tilt angle {expected_angle:.3}: {:?}",
        volume.warnings
    );

    assert_eq!(volume.probe(0, 0, 0).unwrap().patient_mm, origin);
    // Slice 1 has ImagePositionPatient [10, 22, 35]. Voxel (1, 2, 1) is at
    // x=+1 mm, y=+2 mm from that true slice origin in the acquired slice plane.
    let probe = volume.probe(1, 2, 1).unwrap();
    assert_eq!(probe.patient_mm, [11.0, 24.0, 35.0]);
    assert_eq!(probe.value, 10.0 + (2 * usize::from(cols) + 1) as f64);
    let probe2 = volume.probe(2, 1, 2).unwrap();
    assert_eq!(probe2.patient_mm, [12.0, 25.0, 40.0]);
    assert_eq!(probe2.value, 20.0 + (usize::from(cols) + 2) as f64);

    // Negative drift reports a signed negative angle as well as its magnitude.
    let volume_neg = assemble_specs(&[
        make(0, -in_plane_offset),
        make(1, -in_plane_offset),
        make(2, -in_plane_offset),
    ])
    .expect("negative sheared stack must assemble");
    assert!(
        volume_neg.warnings.iter().any(|warning| {
            warning.to_lowercase().contains("gantry tilt")
                && warning.contains(&format!("-{expected_angle:.3}"))
        }),
        "warnings should include signed negative gantry tilt: {:?}",
        volume_neg.warnings
    );
    assert_eq!(
        volume_neg.probe(0, 1, 2).unwrap().patient_mm,
        [10.0, 17.0, 40.0]
    );
}

#[test]
fn sheared_stack_with_variable_spacing_uses_true_slice_positions() {
    let in_plane_slope = 0.4;
    let z_positions = [0.0, 2.0, 5.0];
    let origin = [100.0, 200.0, 300.0];
    let specs: Vec<ImageSpec> = z_positions
        .iter()
        .enumerate()
        .map(|(k, &z)| {
            let mut spec = base_spec(
                SERIES_A,
                2,
                2,
                vec![k as i32 + 1, k as i32 + 2, k as i32 + 3, k as i32 + 4],
                [1.0, 1.0],
                [origin[0], origin[1] + in_plane_slope * z, origin[2] + z],
            );
            spec.slice_spacing_hint = Some(2.0);
            spec
        })
        .collect();
    let volume = assemble_specs(&specs).expect("variable-spacing sheared stack must assemble");
    assert_eq!(volume.z_positions_mm, vec![0.0, 2.0, 5.0]);
    assert!(
        volume
            .warnings
            .iter()
            .any(|warning| warning.to_lowercase().contains("gantry tilt")),
        "warnings: {:?}",
        volume.warnings
    );
    for (k, &z) in z_positions.iter().enumerate() {
        let expected = [
            origin[0] + 1.0,
            origin[1] + in_plane_slope * z + 1.0,
            origin[2] + z,
        ];
        let probe = volume.probe(1, 1, k).unwrap();
        for (axis, &wanted) in expected.iter().enumerate() {
            assert_approx(
                probe.patient_mm[axis],
                wanted,
                1e-9,
                "variable-spacing tilted probe axis",
            );
        }
    }
}

#[test]
fn irregular_positive_in_plane_offsets_are_refused() {
    let make = |z: f64, drift: f64, value: i32| {
        base_spec(
            SERIES_A,
            1,
            1,
            vec![value],
            [1.0, 1.0],
            [5.0, 7.0 + drift, 9.0 + z],
        )
    };
    let err = assemble_specs(&[
        make(0.0, 0.0, 1),
        make(2.0, 1.4, 2),
        make(4.0, 1.0, 3),
        make(6.0, 4.2, 4),
    ])
    .expect_err("non-linear offsets must be refused");
    assert!(matches!(err, Error::Geometry(_)));
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("gantry tilt")
            && message.contains("in-plane")
            && (message.contains("irregular") || message.contains("single")),
        "message: {err}"
    );
}

#[test]
fn typical_gap_sets_nominal_spacing_and_warnings_are_aggregated() {
    let mut gaps = vec![3.27; 261];
    gaps.extend(std::iter::repeat_n(3.29, 4));
    gaps.extend(std::iter::repeat_n(3.19, 1));
    let mut z = 0.0;
    let mut specs = Vec::with_capacity(gaps.len() + 1);
    specs.push(base_spec(
        SERIES_A,
        1,
        1,
        vec![0],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    ));
    for (index, gap) in gaps.iter().enumerate() {
        z += gap;
        specs.push(base_spec(
            SERIES_A,
            1,
            1,
            vec![index as i32 + 1],
            [1.0, 1.0],
            [0.0, 0.0, z],
        ));
    }
    let volume = assemble_specs(&specs).expect("PET stack with typical gaps assembles");
    assert_approx(volume.spacing_mm[0], 3.27, 1e-9, "typical nominal gap");
    assert_eq!(
        volume.warnings.len(),
        1,
        "warnings should be aggregated: {:?}",
        volume.warnings
    );
    let warning = volume.warnings[0].to_lowercase();
    assert!(
        warning.contains("varies slightly") && warning.contains("3.27"),
        "warning: {}",
        volume.warnings[0]
    );
}

#[test]
fn nonpositive_slice_hints_are_ignored_with_warnings() {
    let mut s0 = base_spec(SERIES_A, 1, 1, vec![1], [1.0, 1.0], [0.0, 0.0, 0.0]);
    let mut s1 = base_spec(SERIES_A, 1, 1, vec![2], [1.0, 1.0], [0.0, 0.0, 2.0]);
    s0.slice_spacing_hint = Some(-3.0);
    s1.slice_spacing_hint = Some(-3.0);
    s0.slice_thickness = Some(0.0);
    s1.slice_thickness = Some(0.0);
    let volume = assemble_specs(&[s0, s1]).expect("invalid hints must not refuse the series");
    assert_approx(volume.spacing_mm[0], 2.0, 1e-9, "spacing from positions");
    assert_eq!(volume.slices, 2);
    assert!(
        volume.warnings.iter().any(|warning| warning
            .to_lowercase()
            .contains("spacingbetweenslices")
            || warning.to_lowercase().contains("spacing between slices")),
        "warnings should mention SpacingBetweenSlices: {:?}",
        volume.warnings
    );
    assert!(
        volume
            .warnings
            .iter()
            .any(|warning| warning.to_lowercase().contains("slicethickness")
                || warning.to_lowercase().contains("slice thickness")),
        "warnings should mention SliceThickness: {:?}",
        volume.warnings
    );
}

#[test]
fn mixed_orientation_localizer_reports_orientation_not_spacing_hint() {
    let mut s0 = base_spec(SERIES_A, 1, 1, vec![1], [1.0, 1.0], [0.0, 0.0, 0.0]);
    let mut s1 = base_spec(SERIES_A, 1, 1, vec![2], [1.0, 1.0], [0.0, 1.0, 0.0]);
    let mut s2 = base_spec(SERIES_A, 1, 1, vec![3], [1.0, 1.0], [1.0, 0.0, 0.0]);
    s0.iop = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    s1.iop = [1.0, 0.0, 0.0, 0.0, 0.0, -1.0];
    s2.iop = [0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    s0.slice_spacing_hint = Some(1.0);
    s1.slice_spacing_hint = Some(2.0);
    s2.slice_spacing_hint = Some(3.0);
    let err = assemble_specs(&[s0, s1, s2]).expect_err("mixed orientation localizer refused");
    assert!(matches!(err, Error::Geometry(_)));
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("orientation") || message.contains("mixed"),
        "message should name mixed orientations: {message}"
    );
    assert!(
        !message.contains("spacingbetweenslices"),
        "message should not blame SpacingBetweenSlices: {message}"
    );
}
