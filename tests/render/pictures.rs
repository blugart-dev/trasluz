use super::*;

#[test]
fn window_maps_endpoints_and_rounds() {
    let w = Window::parse("0,100").expect("valid window");
    assert_eq!(w.center, 0.0);
    assert_eq!(w.width, 100.0);
    assert_eq!(w.level(-100.0), 0);
    assert_eq!(w.level(-50.0), 0);
    assert_eq!(w.level(0.0), 128); // 127.5 rounds away from zero
    assert_eq!(w.level(50.0), 255);
    assert_eq!(w.level(100.0), 255);

    let w = Window::parse("-500,1500").expect("negative center");
    assert_eq!(w.level(-1250.0), 0);
    assert_eq!(w.level(-500.0), 128);
    assert_eq!(w.level(250.0), 255);

    let w = Window::parse("127.5,255").expect("identity window");
    for v in 0..=255 {
        assert_eq!(w.level(f64::from(v)), v as u8, "identity at {v}");
    }
}

#[test]
fn rejects_nonpositive_or_nonfinite_window() {
    for bad in [
        "", "1", "1,", ",1", "1,2,3", "NaN,1", "0,inf", "0,NaN", "0,0", "0,-5", "abc,10",
    ] {
        assert!(
            Window::parse(bad).is_err(),
            "window '{bad}' should be rejected"
        );
    }
}

#[test]
fn png_is_deterministic_8bit_grayscale() {
    let image = RenderedImage {
        width: 2,
        height: 2,
        pixels: vec![0, 64, 128, 255],
    };
    let a = encode_png(&image).expect("encode PNG");
    let b = encode_png(&image).expect("encode PNG again");
    assert_eq!(a, b, "PNG encoding must be deterministic");

    let (width, height, color, depth, pixels) = decode_png(&a);
    assert_eq!((width, height), (2, 2));
    assert_eq!(color, png::ColorType::Grayscale);
    assert_eq!(depth, png::BitDepth::Eight);
    assert_eq!(pixels, vec![0, 64, 128, 255]);

    let dir = TempDir::new("png");
    let path = dir.path().join("out.png");
    write_png(&image, &path).expect("write PNG");
    let written = std::fs::read(&path).expect("read PNG");
    assert_eq!(written, a);

    let bad = RenderedImage {
        width: 2,
        height: 2,
        pixels: vec![1, 2, 3],
    };
    assert!(encode_png(&bad).is_err());
}

#[test]
fn anisotropic_spacing_resamples_to_square_pixels() {
    // spacing [z=1, y=2, x=1], grid 2 slices x 2 rows x 2 cols.
    // smallest spacing s=1: x dim=2, y dim=4, z dim=2.
    let s0 = spec(2, 2, vec![0, 100, 100, 200], [2.0, 1.0], [0.0, 0.0, 0.0]);
    let s1 = spec(2, 2, vec![10, 20, 30, 40], [2.0, 1.0], [0.0, 0.0, 1.0]);
    let v = volume_from(&[s0, s1]);
    assert_eq!(v.spacing_mm, [1.0, 2.0, 1.0]);

    let axial0 = render_slice(&v, Plane::Axial, 0, identity_window()).expect("anisotropic axial");
    assert_eq!((axial0.width, axial0.height), (2, 4));
    // y centers at -0.5 (clamp row0), 0.5, 1.5, 2.5 (clamp row1);
    // x centers align with native columns 0 and 1.
    assert_eq!(axial0.pixels, vec![0, 100, 25, 125, 75, 175, 100, 200]);

    let coronal0 = render_slice(&v, Plane::Coronal, 0, identity_window()).expect("coronal");
    assert_eq!((coronal0.width, coronal0.height), (2, 2));
    assert_eq!(coronal0.pixels, vec![10, 20, 0, 100]);

    let sagittal0 = render_slice(&v, Plane::Sagittal, 0, identity_window()).expect("sagittal");
    assert_eq!((sagittal0.width, sagittal0.height), (4, 2));

    // When z is the smallest spacing, it sets the square pixel size too.
    let a = {
        let mut s = spec(1, 1, vec![7], [1.0, 1.0], [0.0, 0.0, 0.0]);
        s.slice_spacing_hint = Some(0.5);
        s
    };
    let b = {
        let mut s = spec(1, 1, vec![9], [1.0, 1.0], [0.0, 0.0, 0.5]);
        s.slice_spacing_hint = Some(0.5);
        s
    };
    let vmin = volume_from(&[b, a]);
    assert_eq!(vmin.spacing_mm, [0.5, 1.0, 1.0]);
    let axial = render_slice(&vmin, Plane::Axial, 0, identity_window()).expect("axial z-min");
    assert_eq!((axial.width, axial.height), (2, 2));
    let coronal = render_slice(&vmin, Plane::Coronal, 0, identity_window()).expect("coronal z-min");
    assert_eq!((coronal.width, coronal.height), (2, 2));
    let sagittal =
        render_slice(&vmin, Plane::Sagittal, 0, identity_window()).expect("sagittal z-min");
    assert_eq!((sagittal.width, sagittal.height), (2, 2));
}

#[test]
fn mip_takes_max_before_windowing() {
    let s0 = spec(
        2,
        3,
        vec![10, 120, 30, 40, 50, 60],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    let s1 = spec(
        2,
        3,
        vec![90, 20, 200, 70, 110, 80],
        [1.0, 1.0],
        [0.0, 0.0, 1.0],
    );
    let v = volume_from(&[s0, s1]);
    let w = Window::parse("100,100").expect("window");

    // Raw axial maxima [90,120,200; 70,110,80], then window C=100 W=100.
    let axial = render_mip(&v, Plane::Axial, w).expect("axial MIP");
    assert_eq!((axial.width, axial.height), (3, 2));
    assert_eq!(axial.pixels, vec![102, 179, 255, 51, 153, 77]);

    // Coronal: x horizontal, superior up, max over rows (patient Y).
    let coronal = render_mip(&v, Plane::Coronal, w).expect("coronal MIP");
    assert_eq!((coronal.width, coronal.height), (3, 2));
    assert_eq!(coronal.pixels, vec![102, 153, 255, 0, 179, 26]);

    // Sagittal: anterior left, superior up, max over columns (patient X).
    let sagittal = render_mip(&v, Plane::Sagittal, w).expect("sagittal MIP");
    assert_eq!((sagittal.width, sagittal.height), (2, 2));
    assert_eq!(sagittal.pixels, vec![255, 153, 179, 26]);
}

#[test]
fn render_applies_per_slice_rescale() {
    let mut s0 = spec(1, 1, vec![-100], [1.0, 1.0], [0.0, 0.0, 0.0]);
    s0.pixel_representation = 1;
    s0.slope = 2.0;
    s0.intercept = -50.0; // -250
    let mut s1 = spec(1, 1, vec![100], [1.0, 1.0], [0.0, 0.0, 1.0]);
    s1.pixel_representation = 1;
    s1.slope = 2.0;
    s1.intercept = -50.0; // 150
    let v = volume_from(&[s1, s0]);
    let w = Window::parse("0,500").expect("window"); // low -250, high 250
    assert_eq!(
        render_slice(&v, Plane::Axial, 0, w).unwrap().pixels,
        vec![0]
    );
    assert_eq!(
        render_slice(&v, Plane::Axial, 1, w).unwrap().pixels,
        vec![204]
    );
    assert_eq!(render_mip(&v, Plane::Axial, w).unwrap().pixels, vec![204]);
}

#[test]
fn oversized_render_is_refused() {
    // Large physical y extent at 0.0001 mm smallest spacing => >16384 px.
    let tall0 = spec(2, 2, vec![1, 2, 3, 4], [100.0, 0.0001], [0.0, 0.0, 0.0]);
    let tall1 = spec(2, 2, vec![5, 6, 7, 8], [100.0, 0.0001], [0.0, 0.0, 1.0]);
    let tall = volume_from(&[tall0, tall1]);
    let err = render_slice(&tall, Plane::Axial, 0, identity_window())
        .expect_err("dimension cap must reject");
    assert!(matches!(err, Error::Render(_)));

    // 8000 x 8000 output pixels without exceeding either dimension cap.
    let wide0 = spec(2, 2, vec![1, 2, 3, 4], [4000.0, 4000.0], [0.0, 0.0, 0.0]);
    let wide1 = spec(2, 2, vec![5, 6, 7, 8], [4000.0, 4000.0], [0.0, 0.0, 1.0]);
    let wide = volume_from(&[wide0, wide1]);
    let err = render_slice(&wide, Plane::Axial, 0, identity_window())
        .expect_err("pixel-count cap must reject");
    assert!(matches!(err, Error::Render(_)));
    assert!(
        err.to_string().to_lowercase().contains("limit")
            || err.to_string().to_lowercase().contains("exceed")
            || err.to_string().to_lowercase().contains("maximum"),
        "message: {err}"
    );
}

#[test]
fn plane_parse_accepts_contract_names() {
    assert_eq!(Plane::parse("axial").unwrap(), Plane::Axial);
    assert_eq!(Plane::parse("coronal").unwrap(), Plane::Coronal);
    assert_eq!(Plane::parse("sagittal").unwrap(), Plane::Sagittal);
    for bad in ["Axial", "axial ", "mip", ""] {
        assert!(
            Plane::parse(bad).is_err(),
            "plane '{bad}' should be rejected"
        );
    }
}

#[test]
fn monochrome1_inverts_rendered_slice_and_mip_after_windowing() {
    let make = |z: f64, samples: Vec<i32>| {
        let mut s = spec(2, 2, samples, [1.0, 1.0], [0.0, 0.0, z]);
        s.extra_elements = vec![explicit_elem((0x0028, 0x0004), "CS", b"MONOCHROME1")];
        s
    };
    let volume = volume_from(&[
        make(0.0, vec![0, 64, 128, 255]),
        make(1.0, vec![255, 128, 64, 0]),
    ]);
    let window = identity_window();
    let slice = render_slice(&volume, Plane::Axial, 0, window).expect("monochrome1 slice");
    assert_eq!(slice.pixels, vec![255, 191, 127, 0]);
    let mip = render_mip(&volume, Plane::Axial, window).expect("monochrome1 mip");
    assert_eq!(mip.pixels, vec![0, 127, 127, 0]);
}
