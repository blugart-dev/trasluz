use super::*;

#[test]
fn axial_orientation_survives_flipped_iop() {
    // Physical slab: cols 3 along patient X (right -> left), rows 2 along
    // patient Y (anterior -> posterior), single inferred 1 mm slice.
    let expected = vec![10, 20, 30, 40, 50, 60];

    let standard = {
        let mut s = spec(
            2,
            3,
            expected.iter().map(|&v| v as i32).collect(),
            [1.0, 1.0],
            [0.0, 0.0, 0.0],
        );
        s.slice_spacing_hint = Some(1.0);
        s
    };
    let v = volume_from(&[standard]);
    let img = render_slice(&v, Plane::Axial, 0, identity_window()).expect("standard axial");
    assert_eq!((img.width, img.height), (3, 2));
    assert_eq!(img.pixels, expected);

    // Rotated 180 degrees in-plane: row_dir=-X, col_dir=-Y, normal=+Z.
    // Native sample order is reversed; display must still be radiological.
    let rotated = {
        let mut s = spec(
            2,
            3,
            vec![60, 50, 40, 30, 20, 10],
            [1.0, 1.0],
            [2.0, 1.0, 0.0],
        );
        s.iop = [-1.0, 0.0, 0.0, 0.0, -1.0, 0.0];
        s.slice_spacing_hint = Some(1.0);
        s
    };
    let v = volume_from(&[rotated]);
    let img = render_slice(&v, Plane::Axial, 0, identity_window()).expect("rotated axial");
    assert_eq!((img.width, img.height), (3, 2));
    assert_eq!(img.pixels, expected);

    // Vertically flipped IOP: col_dir=-Y, normal=-Z. Ordering normal becomes
    // +Z and display still has anterior at the top.
    let vertical_flip = {
        let mut s = spec(
            2,
            3,
            vec![40, 50, 60, 10, 20, 30],
            [1.0, 1.0],
            [0.0, 1.0, 0.0],
        );
        s.iop = [1.0, 0.0, 0.0, 0.0, -1.0, 0.0];
        s.slice_spacing_hint = Some(1.0);
        s
    };
    let v = volume_from(&[vertical_flip]);
    let img = render_slice(&v, Plane::Axial, 0, identity_window()).expect("vertical flip axial");
    assert_eq!((img.width, img.height), (3, 2));
    assert_eq!(img.pixels, expected);
}

#[test]
fn coronal_and_sagittal_orientation_and_indices() {
    let s0 = spec(
        2,
        3,
        vec![100, 101, 102, 110, 111, 112],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    let s1 = spec(
        2,
        3,
        vec![200, 201, 202, 210, 211, 212],
        [1.0, 1.0],
        [0.0, 0.0, 1.0],
    );
    let v = volume_from(&[s1, s0]);
    let w = identity_window();

    // Axial index 0 is the inferior (z=0) slice; index 1 is superior (z=1).
    let axial0 = render_slice(&v, Plane::Axial, 0, w).expect("axial 0");
    assert_eq!((axial0.width, axial0.height), (3, 2));
    assert_eq!(axial0.pixels, vec![100, 101, 102, 110, 111, 112]);
    let axial1 = render_slice(&v, Plane::Axial, 1, w).expect("axial 1");
    assert_eq!(axial1.pixels, vec![200, 201, 202, 210, 211, 212]);

    // Coronal index = native row (patient Y, anterior->posterior); superior up.
    let coronal0 = render_slice(&v, Plane::Coronal, 0, w).expect("coronal 0");
    assert_eq!((coronal0.width, coronal0.height), (3, 2));
    assert_eq!(coronal0.pixels, vec![200, 201, 202, 100, 101, 102]);
    let coronal1 = render_slice(&v, Plane::Coronal, 1, w).expect("coronal 1");
    assert_eq!(coronal1.pixels, vec![210, 211, 212, 110, 111, 112]);

    // Sagittal index = native column (patient X, right->left); anterior is
    // screen left, superior up.
    let sagittal0 = render_slice(&v, Plane::Sagittal, 0, w).expect("sagittal 0");
    assert_eq!((sagittal0.width, sagittal0.height), (2, 2));
    assert_eq!(sagittal0.pixels, vec![200, 210, 100, 110]);
    let sagittal2 = render_slice(&v, Plane::Sagittal, 2, w).expect("sagittal 2");
    assert_eq!(sagittal2.pixels, vec![202, 212, 102, 112]);

    assert!(render_slice(&v, Plane::Axial, 2, w).is_err());
    assert!(render_slice(&v, Plane::Coronal, 2, w).is_err());
    assert!(render_slice(&v, Plane::Sagittal, 3, w).is_err());
}

#[test]
fn small_tilt_renders_all_planes_identically_to_aligned_volume() {
    let aligned = tilted_axial_volume([1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    // The real-world ~0.1 degree head turn reported in the independent check.
    let tilted = tilted_axial_volume([1.0, -0.002, 0.0, 0.002, 1.0, 0.0]);

    assert!(
        !tilted
            .warnings
            .iter()
            .any(|warning| warning.to_lowercase().contains("tilt")),
        "0.1 degree tilt is below the warning threshold: {:?}",
        tilted.warnings
    );
    let axial0 = render_slice(&tilted, Plane::Axial, 0, identity_window()).expect("tilted axial");
    assert_eq!((axial0.width, axial0.height), (3, 2));
    assert_eq!(axial0.pixels, vec![10, 20, 30, 40, 50, 60]);
    assert_all_planes_equal(&aligned, &tilted, "small tilt");
}

#[test]
fn fully_oblique_volume_renders_all_planes_along_volume_axes() {
    let angle = 30.0_f64.to_radians();
    let (sin, cos) = angle.sin_cos();
    let oblique_iop = [1.0, 0.0, 0.0, 0.0, cos, sin];
    let normal = [0.0, -sin, cos];
    let samples0 = vec![100, 101, 102, 110, 111, 112];
    let samples1 = vec![200, 201, 202, 210, 211, 212];

    let make = |oblique: bool| {
        let mut s0 = spec(2, 3, samples0.clone(), [1.0, 1.0], [0.0, 0.0, 0.0]);
        let mut s1 = spec(
            2,
            3,
            samples1.clone(),
            [1.0, 1.0],
            if oblique { normal } else { [0.0, 0.0, 1.0] },
        );
        if oblique {
            s0.iop = oblique_iop;
            s1.iop = oblique_iop;
        }
        volume_from(&[s0, s1])
    };
    let aligned = make(false);
    let oblique = make(true);

    assert_eq!(oblique.warnings.len(), 1, "{:?}", oblique.warnings);
    let warning = &oblique.warnings[0];
    assert!(
        warning.to_lowercase().contains("tilted"),
        "warning: {warning}"
    );
    assert!(
        warning.contains("30.000"),
        "warning should include angle: {warning}"
    );
    assert!(
        warning.to_lowercase().contains("degrees"),
        "warning: {warning}"
    );

    let axial0 = render_slice(&oblique, Plane::Axial, 0, identity_window()).expect("oblique axial");
    assert_eq!((axial0.width, axial0.height), (3, 2));
    assert_eq!(axial0.pixels, vec![100, 101, 102, 110, 111, 112]);
    assert_all_planes_equal(&aligned, &oblique, "30 degree oblique");
}

#[test]
fn forty_five_degree_tie_is_deterministic_and_renders_all_planes() {
    let angle = 45.0_f64.to_radians();
    let (sin, cos) = angle.sin_cos();
    let aligned = tilted_axial_volume([1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let tie = tilted_axial_volume([cos, sin, 0.0, -sin, cos, 0.0]);
    assert_eq!(tie.warnings.len(), 1, "{:?}", tie.warnings);
    assert!(tie.warnings[0].contains("45.000"), "{:?}", tie.warnings);
    // Lexicographic tie-break assigns native columns -> patient X and native
    // rows -> patient Y, so the volume-axis rendering matches the aligned case.
    assert_all_planes_equal(&aligned, &tie, "45 degree tie");
}

#[test]
fn coronal_acquisition_renders_all_planes_and_indices() {
    // Native coronal stack: columns +X, rows -Z, slices +Y.
    // IPP z=1 on row 0 makes native row 0 superior and row 1 inferior.
    let iop = [1.0, 0.0, 0.0, 0.0, 0.0, -1.0];
    let mut s0 = spec(
        2,
        3,
        vec![10, 20, 30, 40, 50, 60],
        [1.0, 1.0],
        [0.0, 0.0, 1.0],
    );
    s0.iop = iop;
    let mut s1 = spec(
        2,
        3,
        vec![110, 120, 130, 140, 150, 160],
        [1.0, 1.0],
        [0.0, 1.0, 1.0],
    );
    s1.iop = iop;
    let v = volume_from(&[s0, s1]);
    assert!(v.warnings.is_empty(), "{:?}", v.warnings);
    let w = identity_window();

    // Coronal index 0 = most anterior (minimum patient Y).
    let coronal0 = render_slice(&v, Plane::Coronal, 0, w).expect("coronal 0");
    assert_eq!((coronal0.width, coronal0.height), (3, 2));
    assert_eq!(coronal0.pixels, vec![10, 20, 30, 40, 50, 60]);
    assert_eq!(
        render_slice(&v, Plane::Coronal, 1, w).unwrap().pixels,
        vec![110, 120, 130, 140, 150, 160]
    );

    // Sagittal index 0 = most patient-right (minimum patient X).
    let sagittal0 = render_slice(&v, Plane::Sagittal, 0, w).expect("sagittal 0");
    assert_eq!((sagittal0.width, sagittal0.height), (2, 2));
    assert_eq!(sagittal0.pixels, vec![10, 110, 40, 140]);
    assert_eq!(
        render_slice(&v, Plane::Sagittal, 2, w).unwrap().pixels,
        vec![30, 130, 60, 160]
    );

    // Axial index 0 = most inferior (minimum patient Z): native row 1 (j=1).
    let axial0 = render_slice(&v, Plane::Axial, 0, w).expect("axial 0");
    assert_eq!((axial0.width, axial0.height), (3, 2));
    assert_eq!(axial0.pixels, vec![40, 50, 60, 140, 150, 160]);
    assert_eq!(
        render_slice(&v, Plane::Axial, 1, w).unwrap().pixels,
        vec![10, 20, 30, 110, 120, 130]
    );

    assert_eq!(
        render_mip(&v, Plane::Coronal, w).unwrap().pixels,
        vec![110, 120, 130, 140, 150, 160]
    );
    assert_eq!(
        render_mip(&v, Plane::Sagittal, w).unwrap().pixels,
        vec![30, 130, 60, 160]
    );
    assert_eq!(
        render_mip(&v, Plane::Axial, w).unwrap().pixels,
        vec![40, 50, 60, 140, 150, 160]
    );
    assert!(render_slice(&v, Plane::Axial, 2, w).is_err());
    assert!(render_slice(&v, Plane::Coronal, 2, w).is_err());
    assert!(render_slice(&v, Plane::Sagittal, 3, w).is_err());
}

#[test]
fn sagittal_acquisition_renders_all_planes_and_indices() {
    // Native sagittal stack: columns +Y, rows +Z, slices +X.
    let iop = [0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let mut s0 = spec(
        2,
        3,
        vec![10, 20, 30, 40, 50, 60],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    s0.iop = iop;
    let mut s1 = spec(
        2,
        3,
        vec![110, 120, 130, 140, 150, 160],
        [1.0, 1.0],
        [1.0, 0.0, 0.0],
    );
    s1.iop = iop;
    let v = volume_from(&[s0, s1]);
    assert!(v.warnings.is_empty(), "{:?}", v.warnings);
    let w = identity_window();

    // Sagittal index 0 = most patient-right (minimum patient X): slice 0.
    let sagittal0 = render_slice(&v, Plane::Sagittal, 0, w).expect("sagittal 0");
    assert_eq!((sagittal0.width, sagittal0.height), (3, 2));
    assert_eq!(sagittal0.pixels, vec![40, 50, 60, 10, 20, 30]);
    assert_eq!(
        render_slice(&v, Plane::Sagittal, 1, w).unwrap().pixels,
        vec![140, 150, 160, 110, 120, 130]
    );

    // Coronal index 0 = most anterior (minimum patient Y): native col 0.
    let coronal0 = render_slice(&v, Plane::Coronal, 0, w).expect("coronal 0");
    assert_eq!((coronal0.width, coronal0.height), (2, 2));
    assert_eq!(coronal0.pixels, vec![40, 140, 10, 110]);
    assert_eq!(
        render_slice(&v, Plane::Coronal, 2, w).unwrap().pixels,
        vec![60, 160, 30, 130]
    );

    // Axial index 0 = most inferior (minimum patient Z): native row 0.
    let axial0 = render_slice(&v, Plane::Axial, 0, w).expect("axial 0");
    assert_eq!((axial0.width, axial0.height), (2, 3));
    assert_eq!(axial0.pixels, vec![10, 110, 20, 120, 30, 130]);
    assert_eq!(
        render_slice(&v, Plane::Axial, 1, w).unwrap().pixels,
        vec![40, 140, 50, 150, 60, 160]
    );

    assert_eq!(
        render_mip(&v, Plane::Sagittal, w).unwrap().pixels,
        vec![140, 150, 160, 110, 120, 130]
    );
    assert_eq!(
        render_mip(&v, Plane::Coronal, w).unwrap().pixels,
        vec![60, 160, 30, 130]
    );
    assert_eq!(
        render_mip(&v, Plane::Axial, w).unwrap().pixels,
        vec![40, 140, 50, 150, 60, 160]
    );
    assert!(render_slice(&v, Plane::Sagittal, 2, w).is_err());
    assert!(render_slice(&v, Plane::Coronal, 3, w).is_err());
    assert!(render_slice(&v, Plane::Axial, 2, w).is_err());
}

#[test]
fn flipped_axial_iop_coronal_and_sagittal_index_zero_rules() {
    // Row +X, column -Y: raw cross product is -Z, canonical ordering flips it
    // to +Z. Native row 0 is at y=1 (posterior); row 1 is at y=0 (anterior).
    let iop = [1.0, 0.0, 0.0, 0.0, -1.0, 0.0];
    let mut s0 = spec(2, 2, vec![10, 20, 30, 40], [1.0, 1.0], [0.0, 1.0, 0.0]);
    s0.iop = iop;
    let mut s1 = spec(2, 2, vec![110, 120, 130, 140], [1.0, 1.0], [0.0, 1.0, 1.0]);
    s1.iop = iop;
    let v = volume_from(&[s0, s1]);
    assert_eq!(v.normal, [0.0, 0.0, 1.0]);
    assert!(v.warnings.is_empty(), "{:?}", v.warnings);
    let w = identity_window();

    // Coronal index 0 = most anterior (minimum Y) = native row 1.
    let coronal0 = render_slice(&v, Plane::Coronal, 0, w).expect("coronal 0");
    assert_eq!((coronal0.width, coronal0.height), (2, 2));
    assert_eq!(coronal0.pixels, vec![130, 140, 30, 40]);
    assert_eq!(
        render_slice(&v, Plane::Coronal, 1, w).unwrap().pixels,
        vec![110, 120, 10, 20]
    );

    // Sagittal index 0 = most patient-right (minimum X) = native col 0,
    // anterior on screen left, superior at top.
    let sagittal0 = render_slice(&v, Plane::Sagittal, 0, w).expect("sagittal 0");
    assert_eq!((sagittal0.width, sagittal0.height), (2, 2));
    assert_eq!(sagittal0.pixels, vec![130, 110, 30, 10]);
    assert_eq!(
        render_slice(&v, Plane::Sagittal, 1, w).unwrap().pixels,
        vec![140, 120, 40, 20]
    );

    // Axial index 0 = most inferior = slice 0; anterior at top.
    let axial0 = render_slice(&v, Plane::Axial, 0, w).expect("axial 0");
    assert_eq!(axial0.pixels, vec![30, 40, 10, 20]);
    assert_eq!(
        render_slice(&v, Plane::Axial, 1, w).unwrap().pixels,
        vec![130, 140, 110, 120]
    );
}

#[test]
fn sagittal_acquisition_anisotropic_voxels_stay_square_in_every_plane() {
    // Native axes: I=+Y dx=2, J=+Z dy=1, K=+X dz=0.5. s = 0.5.
    // dim_I = ceil(2*2/0.5)=8, dim_J=ceil(1*1/0.5)=2, dim_K=ceil(2*0.5/0.5)=2.
    let iop = [0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let mut s0 = spec(1, 2, vec![0, 255], [1.0, 2.0], [0.0, 0.0, 0.0]);
    s0.iop = iop;
    let mut s1 = spec(1, 2, vec![255, 0], [1.0, 2.0], [0.5, 0.0, 0.0]);
    s1.iop = iop;
    let v = volume_from(&[s0, s1]);
    assert_eq!(v.spacing_mm, [0.5, 1.0, 2.0]);
    assert!(v.warnings.is_empty(), "{:?}", v.warnings);

    let sagittal = render_slice(&v, Plane::Sagittal, 0, identity_window()).unwrap();
    assert_eq!((sagittal.width, sagittal.height), (8, 2));
    let coronal = render_slice(&v, Plane::Coronal, 0, identity_window()).unwrap();
    assert_eq!((coronal.width, coronal.height), (2, 2));
    let axial = render_slice(&v, Plane::Axial, 0, identity_window()).unwrap();
    assert_eq!((axial.width, axial.height), (2, 8));

    // Physical aspect ratios from output dimensions equal the actual extents.
    let sagittal_aspect = sagittal.height as f64 / sagittal.width as f64;
    let sagittal_extent = (1.0 * 1.0) / (2.0 * 2.0);
    assert!((sagittal_aspect - sagittal_extent).abs() < 1e-12);
    let coronal_aspect = coronal.height as f64 / coronal.width as f64;
    let coronal_extent = (1.0 * 1.0) / (2.0 * 0.5);
    assert!((coronal_aspect - coronal_extent).abs() < 1e-12);
    let axial_aspect = axial.height as f64 / axial.width as f64;
    let axial_extent = (2.0 * 2.0) / (2.0 * 0.5);
    assert!((axial_aspect - axial_extent).abs() < 1e-12);
}

#[test]
fn ninety_degree_rotated_iop_renders_canonically() {
    // Native row_dir=+Y (columns run posteriorly), col_dir=+X (rows run to
    // patient left), so cross-product normal is -Z and assembly reorients it.
    // Native 2 rows x 3 cols covers patient x=0..1 (2) and y=0..2 (3).
    let mut s = spec(
        2,
        3,
        vec![10, 30, 50, 20, 40, 60],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    s.iop = [0.0, 1.0, 0.0, 1.0, 0.0, 0.0];
    s.slice_spacing_hint = Some(1.0);
    let v = volume_from(&[s]);
    assert_eq!(v.normal, [0.0, 0.0, 1.0]);
    let img = render_slice(&v, Plane::Axial, 0, identity_window()).expect("rotated 90 axial");
    // Canonical axial: width 2 (patient x 0,1), height 3 (patient y 0,1,2).
    assert_eq!((img.width, img.height), (2, 3));
    assert_eq!(img.pixels, vec![10, 20, 30, 40, 50, 60]);
}
