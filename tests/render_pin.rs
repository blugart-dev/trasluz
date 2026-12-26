mod common;

use common::*;
use trasluz::dicom::{DicomImage, parse_dicom};
use trasluz::render::{Plane, RenderedImage, Window, render_mip, render_slice};
use trasluz::volume::{Volume, assemble_series};

const ROWS: u16 = 8;
const COLS: u16 = 9;

fn digest(image: &RenderedImage) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut feed = |byte: u8| {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    };
    for byte in (image.width as u64).to_le_bytes() {
        feed(byte);
    }
    for byte in (image.height as u64).to_le_bytes() {
        feed(byte);
    }
    for &pixel in &image.pixels {
        feed(pixel);
    }
    hash
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn scaled(v: [f64; 3], factor: f64) -> [f64; 3] {
    [v[0] * factor, v[1] * factor, v[2] * factor]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn fixture_volume(
    uid: &str,
    iop: [f64; 6],
    origin: [f64; 3],
    spacing: [f64; 2],
    slice_offsets: &[f64],
) -> Volume {
    fixture_volume_dims(uid, ROWS, COLS, iop, origin, spacing, slice_offsets)
}

fn fixture_volume_dims(
    uid: &str,
    rows: u16,
    cols: u16,
    iop: [f64; 6],
    origin: [f64; 3],
    spacing: [f64; 2],
    slice_offsets: &[f64],
) -> Volume {
    let row_dir = [iop[0], iop[1], iop[2]];
    let col_dir = [iop[3], iop[4], iop[5]];
    let normal = cross(row_dir, col_dir);
    assert!(
        (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2] - 1.0).abs() < 1e-4
    );
    let specs: Vec<ImageSpec> = slice_offsets
        .iter()
        .enumerate()
        .map(|(slice_index, &offset)| {
            let z = slice_index as u32;
            let mut samples = Vec::with_capacity(usize::from(rows) * usize::from(cols));
            for y in 0..u32::from(rows) {
                for x in 0..u32::from(cols) {
                    let raw = (z * 977 + y * 53 + x * 29 + (x * y * 11) % 97) % 4096;
                    samples.push(raw as i32);
                }
            }
            let mut spec = ImageSpec::new(uid, rows, cols, samples);
            spec.spacing = spacing;
            spec.iop = iop;
            spec.ipp = add(origin, scaled(normal, offset));
            spec.slope = 0.9 + 0.05 * slice_index as f64;
            spec.intercept = -40.0 + 7.5 * slice_index as f64;
            spec
        })
        .collect();
    let images: Vec<DicomImage> = specs
        .iter()
        .map(|spec| parse_dicom(&image_bytes(spec)).expect("parse pin slice"))
        .collect();
    assemble_series(&images).expect("assemble pin volume")
}

fn fixtures() -> Vec<(&'static str, Volume)> {
    let angle30 = 30.0_f64.to_radians();
    let (sin30, cos30) = angle30.sin_cos();
    let angle45 = 45.0_f64.to_radians();
    let (sin45, cos45) = angle45.sin_cos();
    vec![
        (
            "axial_standard_anisotropic_nonuniform_z",
            fixture_volume(
                "1.2.3.900.1",
                [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
                [3.5, -4.25, 1.75],
                [0.85, 0.7],
                &[0.0, 1.4, 2.8, 4.5, 5.9],
            ),
        ),
        (
            "axial_flipped_iop",
            fixture_volume(
                "1.2.3.900.2",
                [1.0, 0.0, 0.0, 0.0, -1.0, 0.0],
                [-2.0, 6.5, -3.25],
                [0.75, 0.9],
                &[0.0, 1.3, 2.6, 4.05, 5.2],
            ),
        ),
        (
            "coronal_acquisition",
            fixture_volume(
                "1.2.3.900.3",
                [1.0, 0.0, 0.0, 0.0, 0.0, -1.0],
                [0.4, 2.2, 7.5],
                [0.8, 0.65],
                &[0.0, 1.25, 2.5, 3.75, 5.0],
            ),
        ),
        (
            "sagittal_acquisition",
            fixture_volume(
                "1.2.3.900.4",
                [0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                [-5.0, 1.5, 2.75],
                [0.7, 0.95],
                &[0.0, 1.35, 2.7, 4.05, 5.4],
            ),
        ),
        (
            "oblique_30deg",
            fixture_volume(
                "1.2.3.900.5",
                [1.0, 0.0, 0.0, 0.0, cos30, sin30],
                [0.25, -1.75, 4.5],
                [0.8, 0.9],
                &[0.0, 1.15, 2.3, 3.45, 4.6],
            ),
        ),
        (
            "in_plane_45deg_tie",
            fixture_volume(
                "1.2.3.900.6",
                [cos45, sin45, 0.0, -sin45, cos45, 0.0],
                [1.5, 2.5, -3.5],
                [0.75, 0.85],
                &[0.0, 1.45, 2.9, 4.35, 5.8],
            ),
        ),
    ]
}

const PINS: &[(&str, usize, usize, u64)] = &[
    (
        "axial_standard_anisotropic_nonuniform_z:axial:slice0",
        9,
        10,
        0xee12_46ec_3043_dcfb,
    ),
    (
        "axial_standard_anisotropic_nonuniform_z:axial:slice4",
        9,
        10,
        0x0479_675d_6102_8e0e,
    ),
    (
        "axial_standard_anisotropic_nonuniform_z:axial:mip",
        9,
        10,
        0xa479_30c3_5447_5374,
    ),
    (
        "axial_standard_anisotropic_nonuniform_z:coronal:slice0",
        9,
        11,
        0x709f_97f2_11ce_934c,
    ),
    (
        "axial_standard_anisotropic_nonuniform_z:coronal:slice7",
        9,
        11,
        0x5bf0_7bb4_8218_7fae,
    ),
    (
        "axial_standard_anisotropic_nonuniform_z:coronal:mip",
        9,
        11,
        0x3783_df63_95ff_0f81,
    ),
    (
        "axial_standard_anisotropic_nonuniform_z:sagittal:slice0",
        10,
        11,
        0x6099_7da3_cb3e_426d,
    ),
    (
        "axial_standard_anisotropic_nonuniform_z:sagittal:slice8",
        10,
        11,
        0xc5fe_16aa_2077_6af1,
    ),
    (
        "axial_standard_anisotropic_nonuniform_z:sagittal:mip",
        10,
        11,
        0x6027_2f95_c8be_b941,
    ),
    (
        "axial_flipped_iop:axial:slice0",
        11,
        8,
        0x9dac_c8f5_aafa_d7bc,
    ),
    (
        "axial_flipped_iop:axial:slice4",
        11,
        8,
        0x89b3_6faa_1930_024b,
    ),
    ("axial_flipped_iop:axial:mip", 11, 8, 0xfe1c_3a38_ee25_f40e),
    (
        "axial_flipped_iop:coronal:slice0",
        11,
        9,
        0xe47c_c15f_1a26_a04c,
    ),
    (
        "axial_flipped_iop:coronal:slice7",
        11,
        9,
        0x53da_9d70_01b5_7211,
    ),
    (
        "axial_flipped_iop:coronal:mip",
        11,
        9,
        0xd08b_abb1_3c5b_1d50,
    ),
    (
        "axial_flipped_iop:sagittal:slice0",
        8,
        9,
        0x74ce_5869_0880_3040,
    ),
    (
        "axial_flipped_iop:sagittal:slice8",
        8,
        9,
        0x86ef_bb11_354d_6700,
    ),
    (
        "axial_flipped_iop:sagittal:mip",
        8,
        9,
        0x65a7_260e_4bac_d1eb,
    ),
    (
        "coronal_acquisition:axial:slice0",
        9,
        10,
        0x40a7_d011_894d_370a,
    ),
    (
        "coronal_acquisition:axial:slice7",
        9,
        10,
        0x74ab_ea59_3d95_ad7f,
    ),
    (
        "coronal_acquisition:axial:mip",
        9,
        10,
        0xcd18_6475_4bec_6503,
    ),
    (
        "coronal_acquisition:coronal:slice0",
        9,
        10,
        0xe403_dff2_52ad_a9e4,
    ),
    (
        "coronal_acquisition:coronal:slice4",
        9,
        10,
        0xd898_ec9e_3580_f07d,
    ),
    (
        "coronal_acquisition:coronal:mip",
        9,
        10,
        0xa479_30c3_5447_5374,
    ),
    (
        "coronal_acquisition:sagittal:slice0",
        10,
        10,
        0x7d42_b7fe_f44b_6ffb,
    ),
    (
        "coronal_acquisition:sagittal:slice8",
        10,
        10,
        0x5b2f_dd9b_0d38_2480,
    ),
    (
        "coronal_acquisition:sagittal:mip",
        10,
        10,
        0xa629_d176_4c93_197e,
    ),
    (
        "sagittal_acquisition:axial:slice0",
        10,
        13,
        0x1125_5353_a84f_62d4,
    ),
    (
        "sagittal_acquisition:axial:slice7",
        10,
        13,
        0xc9d3_63df_d99c_a500,
    ),
    (
        "sagittal_acquisition:axial:mip",
        10,
        13,
        0x7ddc_4f58_9edc_7bc7,
    ),
    (
        "sagittal_acquisition:coronal:slice0",
        10,
        8,
        0xded8_3b15_a476_fdba,
    ),
    (
        "sagittal_acquisition:coronal:slice8",
        10,
        8,
        0xf0db_61e3_1b9c_da4c,
    ),
    (
        "sagittal_acquisition:coronal:mip",
        10,
        8,
        0x948f_39ae_16ec_2ce5,
    ),
    (
        "sagittal_acquisition:sagittal:slice0",
        13,
        8,
        0xf5ba_1bc2_e2c7_a773,
    ),
    (
        "sagittal_acquisition:sagittal:slice4",
        13,
        8,
        0x50c6_389f_9a2a_34d6,
    ),
    (
        "sagittal_acquisition:sagittal:mip",
        13,
        8,
        0x91ed_191a_d15e_7038,
    ),
    ("oblique_30deg:axial:slice0", 11, 8, 0x87e7_80ed_367f_7ca6),
    ("oblique_30deg:axial:slice4", 11, 8, 0xa582_c2f4_b297_7785),
    ("oblique_30deg:axial:mip", 11, 8, 0xfe1c_3a38_ee25_f40e),
    ("oblique_30deg:coronal:slice0", 11, 8, 0xd5bc_9998_963a_7ecb),
    ("oblique_30deg:coronal:slice7", 11, 8, 0x2eff_9c70_5afc_7ac4),
    ("oblique_30deg:coronal:mip", 11, 8, 0xb3fd_df04_2c71_c782),
    ("oblique_30deg:sagittal:slice0", 8, 8, 0x46b3_2b62_a82f_a8d7),
    ("oblique_30deg:sagittal:slice8", 8, 8, 0x7853_552d_683f_4d0d),
    ("oblique_30deg:sagittal:mip", 8, 8, 0xd2f1_2988_b424_6667),
    (
        "in_plane_45deg_tie:axial:slice0",
        11,
        8,
        0x87e7_80ed_367f_7ca6,
    ),
    (
        "in_plane_45deg_tie:axial:slice4",
        11,
        8,
        0xffd4_cb22_97cc_bd3b,
    ),
    ("in_plane_45deg_tie:axial:mip", 11, 8, 0xfe1c_3a38_ee25_f40e),
    (
        "in_plane_45deg_tie:coronal:slice0",
        11,
        10,
        0x4ed9_e83d_d1f6_ee06,
    ),
    (
        "in_plane_45deg_tie:coronal:slice7",
        11,
        10,
        0xdc19_be5d_ad98_a798,
    ),
    (
        "in_plane_45deg_tie:coronal:mip",
        11,
        10,
        0x3013_22d4_91c0_d67e,
    ),
    (
        "in_plane_45deg_tie:sagittal:slice0",
        8,
        10,
        0x8a70_5645_a307_09c5,
    ),
    (
        "in_plane_45deg_tie:sagittal:slice8",
        8,
        10,
        0xa9c5_5752_6b3f_1d24,
    ),
    (
        "in_plane_45deg_tie:sagittal:mip",
        8,
        10,
        0x921c_9ab9_2dcd_a933,
    ),
];

#[test]
fn render_outputs_are_pinned_across_planes_and_orientations() {
    let window = Window::parse("1500,2000").expect("pin window");
    let mut cases: Vec<(String, RenderedImage)> = Vec::new();
    for (name, volume) in fixtures() {
        for plane in [Plane::Axial, Plane::Coronal, Plane::Sagittal] {
            let mut valid_slices: Vec<(usize, RenderedImage)> = Vec::new();
            for index in 0..=20 {
                match render_slice(&volume, plane, index, window) {
                    Ok(image) => valid_slices.push((index, image)),
                    Err(_) => break,
                }
            }
            assert!(
                !valid_slices.is_empty(),
                "{name} {plane}: expected at least one valid slice"
            );
            let (first_index, first_image) = &valid_slices[0];
            cases.push((
                format!("{name}:{plane}:slice{first_index}"),
                first_image.clone(),
            ));
            let (last_index, last_image) = valid_slices.last().expect("non-empty");
            if last_index != first_index {
                cases.push((
                    format!("{name}:{plane}:slice{last_index}"),
                    last_image.clone(),
                ));
            }
            let mip = render_mip(&volume, plane, window).expect("pin mip");
            cases.push((format!("{name}:{plane}:mip"), mip));
        }
    }

    let mut failures = String::new();
    for (label, image) in &cases {
        let actual = (image.width, image.height, digest(image));
        match PINS.iter().find(|(name, _, _, _)| *name == label) {
            Some(&(_, width, height, hash)) if (width, height, hash) == actual => {}
            Some(&(_, width, height, hash)) => {
                failures.push_str(&format!(
                    "{label}: expected ({width}, {height}, {hash:#018x}), actual ({}, {}, {:#018x})\n",
                    actual.0, actual.1, actual.2
                ));
            }
            None => {
                failures.push_str(&format!(
                    "    (\"{label}\", {}, {}, {:#018x}),\n",
                    actual.0, actual.1, actual.2
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} pin cases differ; update PINS only after verifying against pre-change output:\n{failures}",
        failures.lines().count()
    );
}

const LARGE_PINS: &[(&str, usize, usize, u64)] = &[
    ("large_standard:axial:mip", 32, 32, 0xfe77_4233_67f4_8c25),
    ("large_standard:coronal:mip", 32, 38, 0x1a80_5a90_a7f6_5a2d),
    ("large_standard:sagittal:mip", 32, 38, 0x3dfd_859e_61d8_3524),
    ("large_oblique:axial:mip", 32, 37, 0x3d34_57b2_093c_26e0),
    ("large_oblique:coronal:mip", 32, 40, 0x352f_dcc8_3bb2_4ae5),
    ("large_oblique:sagittal:mip", 37, 40, 0x1341_adec_c5c9_bf4d),
];

#[test]
fn large_mip_outputs_are_pinned_before_parallel_changes() {
    let angle = 30.0_f64.to_radians();
    let (sin, cos) = angle.sin_cos();
    let offsets: Vec<f64> = (0..20).map(|z| z as f64 * 1.5).collect();
    let large_standard = fixture_volume_dims(
        "1.2.3.901.1",
        32,
        32,
        [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        [0.5, -0.75, 1.25],
        [0.8, 0.8],
        &offsets,
    );
    let large_oblique = fixture_volume_dims(
        "1.2.3.901.2",
        32,
        32,
        [1.0, 0.0, 0.0, 0.0, cos, sin],
        [-1.5, 0.25, 2.5],
        [0.85, 0.75],
        &offsets,
    );
    let window = Window::parse("1500,2000").expect("pin window");
    let mut failures = String::new();
    for (name, volume) in [
        ("large_standard", large_standard),
        ("large_oblique", large_oblique),
    ] {
        for plane in [Plane::Axial, Plane::Coronal, Plane::Sagittal] {
            let label = format!("{name}:{plane}:mip");
            let image = render_mip(&volume, plane, window).expect("large pin mip");
            let actual = (image.width, image.height, digest(&image));
            match LARGE_PINS.iter().find(|(pin, _, _, _)| *pin == label) {
                Some(&(_, width, height, hash)) if (width, height, hash) == actual => {}
                Some(&(_, width, height, hash)) => failures.push_str(&format!(
                    "{label}: expected ({width}, {height}, {hash:#018x}), actual ({}, {}, {:#018x})\n",
                    actual.0, actual.1, actual.2
                )),
                None => failures.push_str(&format!(
                    "    (\"{label}\", {}, {}, {:#018x}),\n",
                    actual.0, actual.1, actual.2
                )),
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} large pin cases differ:\n{failures}",
        failures.lines().count()
    );
}
