use super::*;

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
