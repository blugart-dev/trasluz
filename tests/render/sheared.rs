use super::*;

#[test]
fn sheared_native_axial_slices_keep_acquired_pixels_untouched() {
    let rows = 3usize;
    let cols = 4usize;
    let mut specs = Vec::new();
    for k in 0..3usize {
        let samples: Vec<i32> = (0..rows * cols)
            .map(|i| (k * 60 + (i / cols) * 10 + (i % cols)) as i32)
            .collect();
        let mut slice = spec(
            rows as u16,
            cols as u16,
            samples,
            [1.0, 1.0],
            [0.0, k as f64, k as f64 * 2.0],
        );
        slice.slice_spacing_hint = Some(2.0);
        specs.push(slice);
    }
    let volume = volume_from(&specs);
    for (k, slice_spec) in specs.iter().enumerate() {
        let expected: Vec<u8> = slice_spec.samples.iter().map(|&v| v as u8).collect();
        let image = render_slice(&volume, Plane::Axial, k, identity_window())
            .expect("tilted native axial slice");
        assert_eq!((image.width, image.height), (cols, rows), "slice {k}");
        assert_eq!(image.pixels, expected, "slice {k} must be acquired pixels");
    }
    let mip = render_mip(&volume, Plane::Axial, identity_window()).expect("tilted axial mip");
    assert_eq!(
        (mip.width, mip.height),
        (cols, rows + 2),
        "axial MIP extent covers the shifted slice footprints"
    );
}

#[test]
fn sheared_sagittal_interpolates_in_plane_and_masks_outside_acquired_data() {
    let rows = 3usize;
    let cols = 3usize;
    let rows_values = [20, 100, 200];
    let make_slice = |drift_y: f64, z: f64| {
        let mut samples = Vec::with_capacity(rows * cols);
        for &value in &rows_values {
            for _ in 0..cols {
                samples.push(value);
            }
        }
        spec(
            rows as u16,
            cols as u16,
            samples,
            [1.0, 1.0],
            [0.0, drift_y, z],
        )
    };
    let s0 = make_slice(0.0, 0.0);
    let mut s1 = make_slice(0.5, 2.0);
    s1.slice_spacing_hint = Some(2.0);
    let volume = volume_from(&[s0, s1]);

    let image = render_slice(&volume, Plane::Sagittal, 1, identity_window())
        .expect("shear-corrected sagittal slice");
    assert_eq!((image.width, image.height), (4, 4));
    let row0 = &image.pixels[0..4];
    assert_eq!(
        row0,
        &[20, 60, 150, 200],
        "top row is slice 1 with fractional in-plane (row) interpolation"
    );
    let row3 = &image.pixels[12..16];
    assert_eq!(
        row3,
        &[20, 100, 200, 0],
        "bottom row is slice 0; column 3 is outside acquired data background"
    );
}

#[test]
fn sheared_mip_masks_gaps_and_uses_true_in_plane_positions() {
    let rows = 3usize;
    let cols = 3usize;
    let mut slice0 = vec![50; rows * cols];
    slice0[2 * cols + 1] = 200; // raw (x=1, y=2), true virtual J=2
    let slice1 = vec![80; rows * cols];
    let mut s0 = spec(
        rows as u16,
        cols as u16,
        slice0,
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    s0.slice_spacing_hint = Some(2.0);
    let s1 = spec(
        rows as u16,
        cols as u16,
        slice1,
        [1.0, 1.0],
        [0.0, 4.0, 2.0],
    );
    let volume = volume_from(&[s0, s1]);
    let image = render_mip(&volume, Plane::Axial, identity_window()).expect("sheared MIP");
    assert_eq!((image.width, image.height), (3, 7));
    let pixel = |col: usize, row: usize| image.pixels[row * image.width + col];
    assert_eq!(pixel(0, 0), 50, "slice 0 data at virtual J=0");
    assert_eq!(
        pixel(1, 2),
        200,
        "bright voxel stays at its true virtual (I=1,J=2) position"
    );
    assert_eq!(
        pixel(1, 3),
        0,
        "gap between sheared slice footprints is background, not clamped data"
    );
    assert_eq!(
        pixel(0, 6),
        80,
        "slice 1 data at virtual J=6 is not cropped"
    );
}

#[test]
fn sheared_coronal_and_sagittal_mip_apply_in_plane_interpolation() {
    let rows = 3usize;
    let cols = 3usize;
    let rows_values = [20, 100, 200];
    let make_slice = |drift_y: f64, z: f64| {
        let mut samples = Vec::with_capacity(rows * cols);
        for &value in &rows_values {
            for _ in 0..cols {
                samples.push(value);
            }
        }
        spec(
            rows as u16,
            cols as u16,
            samples,
            [1.0, 1.0],
            [0.0, drift_y, z],
        )
    };
    let s0 = make_slice(0.0, 0.0);
    let mut s1 = make_slice(0.5, 2.0);
    s1.slice_spacing_hint = Some(2.0);
    let volume = volume_from(&[s0, s1]);

    let sagittal = render_mip(&volume, Plane::Sagittal, identity_window())
        .expect("shear-corrected sagittal MIP");
    assert_eq!((sagittal.width, sagittal.height), (4, 4));
    assert_eq!(&sagittal.pixels[0..4], &[20, 60, 150, 200]);
    assert_eq!(&sagittal.pixels[12..16], &[20, 100, 200, 0]);

    let coronal = render_mip(&volume, Plane::Coronal, identity_window())
        .expect("shear-corrected coronal MIP");
    assert_eq!((coronal.width, coronal.height), (3, 4));
    assert!(
        coronal.pixels.contains(&200),
        "coronal MIP should see the shifted row-2 values"
    );
}

#[test]
fn sheared_coronal_interpolates_along_columns_and_masks_background() {
    let rows = 3usize;
    let cols = 3usize;
    let col_values = [20, 100, 200];
    let make_slice = |drift_x: f64, z: f64| {
        let mut samples = Vec::with_capacity(rows * cols);
        for _ in 0..rows {
            for &value in &col_values {
                samples.push(value);
            }
        }
        spec(
            rows as u16,
            cols as u16,
            samples,
            [1.0, 1.0],
            [drift_x, 0.0, z],
        )
    };
    let s0 = make_slice(0.0, 0.0);
    let mut s1 = make_slice(0.5, 2.0);
    s1.slice_spacing_hint = Some(2.0);
    let volume = volume_from(&[s0, s1]);

    let image = render_slice(&volume, Plane::Coronal, 1, identity_window())
        .expect("shear-corrected coronal slice");
    assert_eq!((image.width, image.height), (4, 4));
    assert_eq!(&image.pixels[0..4], &[20, 60, 150, 200]);
    assert_eq!(&image.pixels[12..16], &[20, 100, 200, 0]);
}

#[test]
fn sheared_slice_index_range_covers_drift_axis_extent() {
    for (plane, drift_row, drift_col) in [(Plane::Coronal, 0.0, 0.5), (Plane::Sagittal, 0.5, 0.0)] {
        let rows = 2usize;
        let cols = 2usize;
        let make_slice = |z: f64, bright: bool| {
            let mut samples = vec![10; rows * cols];
            if bright {
                // Raw row 1 / column 1 is the anatomy that sits furthest along
                // the drift direction at the last slice.
                samples[rows * cols - 1] = 200;
            }
            let mut slice = spec(
                rows as u16,
                cols as u16,
                samples,
                [1.0, 1.0],
                [drift_row * z, drift_col * z, z],
            );
            slice.slice_spacing_hint = Some(2.0);
            slice
        };
        let volume = volume_from(&[
            make_slice(0.0, false),
            make_slice(2.0, false),
            make_slice(4.0, true),
        ]);
        let mip = render_mip(&volume, plane, identity_window()).expect("sheared MIP");
        assert!(
            mip.pixels.contains(&200),
            "{plane:?} MIP should contain the bright anatomy"
        );
        let last_index = 3usize;
        let image =
            render_slice(&volume, plane, last_index, identity_window()).unwrap_or_else(|err| {
                panic!("{plane:?} slice index {last_index} must be in range: {err}")
            });
        assert!(
            image.pixels.contains(&200),
            "{plane:?} last slice index must reach the sheared extent anatomy visible in the MIP"
        );
        assert!(
            render_slice(&volume, plane, last_index + 1, identity_window()).is_err(),
            "{plane:?} index past the sheared extent must be out of range"
        );
    }
}
