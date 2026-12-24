mod common;

use std::io::Cursor;

use common::*;
use voxel::dicom::{DicomImage, parse_dicom};
use voxel::error::Error;
use voxel::render::{
    Plane, RenderedImage, Window, encode_png, render_mip, render_slice, write_png,
};
use voxel::volume::{Volume, assemble_series};

const SERIES: &str = "1.2.826.0.1.3680043.8.498.300.1";

fn spec(rows: u16, cols: u16, samples: Vec<i32>, spacing: [f64; 2], ipp: [f64; 3]) -> ImageSpec {
    let mut s = ImageSpec::new(SERIES, rows, cols, samples);
    s.spacing = spacing;
    s.ipp = ipp;
    s
}

fn volume_from(specs: &[ImageSpec]) -> Volume {
    let images: Vec<DicomImage> = specs
        .iter()
        .map(|s| parse_dicom(&image_bytes(s)).expect("parse synthetic slice"))
        .collect();
    assemble_series(&images).expect("assemble synthetic volume")
}

fn identity_window() -> Window {
    Window::parse("127.5,255").expect("identity window")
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

fn plane_index_limit(plane: Plane, volume: &Volume) -> usize {
    match plane {
        Plane::Axial => volume.slices,
        Plane::Coronal | Plane::Sagittal => volume.slices.max(volume.rows).max(volume.cols),
    }
}

fn assert_all_planes_equal(a: &Volume, b: &Volume, label: &str) {
    let w = identity_window();
    for plane in [Plane::Axial, Plane::Coronal, Plane::Sagittal] {
        let limit = plane_index_limit(plane, a).min(plane_index_limit(plane, b));
        for index in 0..limit {
            let left = render_slice(a, plane, index, w);
            let right = render_slice(b, plane, index, w);
            match (left, right) {
                (Ok(left), Ok(right)) => {
                    assert_eq!(left, right, "{label}: {plane} slice {index}");
                }
                (Err(_), Err(_)) => {}
                (left, right) => panic!(
                    "{label}: {plane} slice {index} differs in success: left={left:?} right={right:?}"
                ),
            }
        }
        let left = render_mip(a, plane, w);
        let right = render_mip(b, plane, w);
        match (left, right) {
            (Ok(left), Ok(right)) => assert_eq!(left, right, "{label}: {plane} MIP"),
            (Err(_), Err(_)) => {}
            (left, right) => {
                panic!("{label}: {plane} MIP differs in success: left={left:?} right={right:?}")
            }
        }
    }
}

fn tilted_axial_volume(iop: [f64; 6]) -> Volume {
    let s0 = {
        let mut s = spec(
            2,
            3,
            vec![10, 20, 30, 40, 50, 60],
            [1.0, 1.0],
            [0.0, 0.0, 0.0],
        );
        s.iop = iop;
        s
    };
    let s1 = {
        let mut s = spec(
            2,
            3,
            vec![110, 120, 130, 140, 150, 160],
            [1.0, 1.0],
            [0.0, 0.0, 1.0],
        );
        s.iop = iop;
        s
    };
    volume_from(&[s0, s1])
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
fn review2_sheared_slice_index_range_covers_drift_axis_extent() {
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
