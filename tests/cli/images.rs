use super::*;

#[test]
fn slice_and_mip_write_deterministic_png() {
    let dir = TempDir::new("cli_png");
    dir.write("b.dcm", &image_bytes(&mip_volume_second()));
    dir.write("a.dcm", &image_bytes(&mip_volume()));
    let series_uid = "1.2.3.10";
    let slice1 = dir.path().join("slice1.png");
    let slice2 = dir.path().join("slice2.png");
    let axial = dir.path().join("axial.png");
    let mip = dir.path().join("mip.png");

    // Options in a non-contract order are still accepted.
    let output = trasluz(&[
        s("slice"),
        dir_arg(dir.path()),
        s("--out"),
        path_arg(&slice1),
        s("--window"),
        s("100,100"),
        s("--index"),
        s("0"),
        s("--plane"),
        s("coronal"),
        s("--series"),
        s(series_uid),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());

    // `--flag=value` forms and contract order.
    let output = trasluz(&[
        s("slice"),
        dir_arg(dir.path()),
        format!("--series={series_uid}"),
        s("--plane=coronal"),
        s("--index=0"),
        s("--window=100,100"),
        format!("--out={}", path_arg(&slice2)),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    let png1 = std::fs::read(&slice1).expect("slice1.png");
    let png2 = std::fs::read(&slice2).expect("slice2.png");
    assert_eq!(png1, png2, "PNG bytes must be deterministic");
    let (width, height, color, depth, pixels) = decode_png(&png1);
    assert_eq!((width, height), (3, 2));
    assert_eq!(color, png::ColorType::Grayscale);
    assert_eq!(depth, png::BitDepth::Eight);
    assert_eq!(pixels, vec![102, 0, 255, 0, 179, 0]);

    let output = trasluz(&[
        s("slice"),
        dir_arg(dir.path()),
        s("--series"),
        s(series_uid),
        s("--plane"),
        s("axial"),
        s("--index"),
        s("1"),
        s("--window"),
        s("100,100"),
        s("--out"),
        path_arg(&axial),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    let (_, _, _, _, axial_pixels) = decode_png(&std::fs::read(&axial).unwrap());
    assert_eq!(axial_pixels, vec![102, 0, 255, 51, 153, 77]);

    let output = trasluz(&[
        s("mip"),
        dir_arg(dir.path()),
        s("--series"),
        s(series_uid),
        s("--plane"),
        s("axial"),
        s("--window"),
        s("100,100"),
        s("--out"),
        path_arg(&mip),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    let (width, height, color, depth, mip_pixels) = decode_png(&std::fs::read(&mip).unwrap());
    assert_eq!((width, height), (3, 2));
    assert_eq!(color, png::ColorType::Grayscale);
    assert_eq!(depth, png::BitDepth::Eight);
    assert_eq!(mip_pixels, vec![102, 179, 255, 51, 153, 77]);
}

#[test]
fn tilted_mr_series_warns_over_half_degree_and_renders_slice_and_mip() {
    let dir = TempDir::new("cli_tilt");
    let small_uid = "1.2.3.95";
    let small_iop = [1.0, -0.002, 0.0, 0.002, 1.0, 0.0];
    let big_uid = "1.2.3.96";
    let angle = 2.0_f64.to_radians();
    let (sin, cos) = angle.sin_cos();
    let big_iop = [cos, sin, 0.0, -sin, cos, 0.0];

    let make_pair = |uid: &str, iop: [f64; 6]| {
        let mut s0 = spec(
            uid,
            "MR",
            2,
            3,
            vec![10, 20, 30, 40, 50, 60],
            [1.0, 1.0],
            [0.0, 0.0, 0.0],
        );
        s0.iop = iop;
        let mut s1 = spec(
            uid,
            "MR",
            2,
            3,
            vec![110, 120, 130, 140, 150, 160],
            [1.0, 1.0],
            [0.0, 0.0, 1.0],
        );
        s1.iop = iop;
        [s0, s1]
    };
    for (prefix, uid, iop) in [("small", small_uid, small_iop), ("big", big_uid, big_iop)] {
        for (index, slice) in make_pair(uid, iop).iter().enumerate() {
            dir.write(&format!("{prefix}_{index}.dcm"), &image_bytes(slice));
        }
    }

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let series = parsed["series"].as_array().expect("series array");
    assert_eq!(series.len(), 2);
    let small = series
        .iter()
        .find(|entry| entry["uid"] == json!(small_uid))
        .unwrap();
    assert_eq!(small["warnings"], json!([]));
    let big = series
        .iter()
        .find(|entry| entry["uid"] == json!(big_uid))
        .unwrap();
    let warnings = big["warnings"].as_array().expect("warnings");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let warning = warnings[0].as_str().unwrap();
    assert!(warning.to_lowercase().contains("tilted"), "{warning}");
    assert!(warning.contains("2.000"), "{warning}");
    assert!(warning.to_lowercase().contains("degrees"), "{warning}");
    assert_eq!(parsed["skipped"], json!([]));

    for (series_uid, stem) in [(small_uid, "small"), (big_uid, "big")] {
        let slice_path = dir.path().join(format!("{stem}_axial.png"));
        let output = trasluz(&[
            s("slice"),
            dir_arg(dir.path()),
            s("--series"),
            s(series_uid),
            s("--plane"),
            s("axial"),
            s("--index"),
            s("0"),
            s("--window"),
            s("127.5,255"),
            s("--out"),
            path_arg(&slice_path),
        ]);
        assert!(
            output.status.success(),
            "{stem} slice stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty());
        let (width, height, color, depth, pixels) =
            decode_png(&std::fs::read(&slice_path).unwrap());
        assert_eq!((width, height), (3, 2));
        assert_eq!(color, png::ColorType::Grayscale);
        assert_eq!(depth, png::BitDepth::Eight);
        assert_eq!(pixels, vec![10, 20, 30, 40, 50, 60]);

        let mip_path = dir.path().join(format!("{stem}_mip.png"));
        let output = trasluz(&[
            s("mip"),
            dir_arg(dir.path()),
            s("--series"),
            s(series_uid),
            s("--plane"),
            s("axial"),
            s("--window"),
            s("127.5,255"),
            s("--out"),
            path_arg(&mip_path),
        ]);
        assert!(
            output.status.success(),
            "{stem} mip stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty());
        let (_, _, _, _, mip_pixels) = decode_png(&std::fs::read(&mip_path).unwrap());
        assert_eq!(mip_pixels, vec![110, 120, 130, 140, 150, 160]);
    }
}

#[test]
fn cli_png_bytes_are_pinned_for_all_planes_and_orientations() {
    let dir = TempDir::new("cli_png_pin");
    let out_dir = TempDir::new("cli_png_pin_out");
    let angle = 30.0_f64.to_radians();
    let (sin, cos) = angle.sin_cos();
    let orientations = [
        PinOrientation {
            name: "standard",
            uid: "1.2.3.910.1",
            iop: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            origin: [1.25, -2.5, 0.75],
            spacing: [0.85, 0.7],
            normal: [0.0, 0.0, 1.0],
        },
        PinOrientation {
            name: "oblique",
            uid: "1.2.3.910.2",
            iop: [1.0, 0.0, 0.0, 0.0, cos, sin],
            origin: [-0.75, 2.25, 3.5],
            spacing: [0.75, 0.9],
            normal: [0.0, -sin, cos],
        },
    ];
    let rows = 6u16;
    let cols = 7u16;
    let slices = 4usize;
    for orientation in &orientations {
        let PinOrientation {
            name,
            uid,
            iop,
            origin,
            spacing,
            normal,
        } = *orientation;
        for slice_index in 0..slices {
            let mut samples = Vec::with_capacity(usize::from(rows) * usize::from(cols));
            for y in 0..u32::from(rows) {
                for x in 0..u32::from(cols) {
                    let raw = ((slice_index as u32) * 911 + y * 47 + x * 31 + (x * y) % 73) % 4096;
                    samples.push(raw as u16);
                }
            }
            let stream = encode_lossless_jpeg(&LosslessJpegSpec {
                width: usize::from(cols),
                height: usize::from(rows),
                precision: 12,
                predictor: 4 + (slice_index as u8 % 4),
                point_transform: 0,
                restart_interval: 0,
                samples: &samples,
            });
            let mut spec = spec(
                uid,
                "CT",
                rows,
                cols,
                Vec::new(),
                spacing,
                [
                    origin[0] + normal[0] * slice_index as f64 * 1.3,
                    origin[1] + normal[1] * slice_index as f64 * 1.3,
                    origin[2] + normal[2] * slice_index as f64 * 1.3,
                ],
            );
            spec.iop = iop;
            spec.bits_allocated = 16;
            spec.bits_stored = Some(12);
            spec.high_bit = Some(11);
            spec.slope = 0.95 + 0.03 * slice_index as f64;
            spec.intercept = -30.0 + 5.0 * slice_index as f64;
            dir.write(
                &format!("{name}_{slice_index}.dcm"),
                &jpeg_dicom_file(&spec, TS_JPEG_LOSSLESS_P14, &[], &[stream]),
            );
        }
    }

    let mut failures = String::new();
    for orientation in &orientations {
        let name = orientation.name;
        let uid = orientation.uid;
        for plane in ["axial", "coronal", "sagittal"] {
            for mode in ["slice", "mip"] {
                let label = format!("{name}:{plane}:{mode}");
                let out_path = out_dir
                    .path()
                    .join(format!("{}_{}_{}.png", name, plane, mode));
                let mut args = vec![
                    s(mode),
                    dir_arg(dir.path()),
                    s("--series"),
                    s(uid),
                    s("--plane"),
                    s(plane),
                ];
                if mode == "slice" {
                    args.push(s("--index"));
                    args.push(s("0"));
                }
                args.extend([
                    s("--window"),
                    s("1500,2000"),
                    s("--out"),
                    path_arg(&out_path),
                ]);
                let output = trasluz(&args);
                assert!(
                    output.status.success(),
                    "{label} failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert!(output.stdout.is_empty(), "{label} wrote stdout");
                let bytes = std::fs::read(&out_path).expect("read pinned PNG");
                let actual = png_digest(&bytes);
                match PNG_PINS.iter().find(|(pin_label, _)| *pin_label == label) {
                    Some(&(_, expected)) if expected == actual => {}
                    Some(&(_, expected)) => failures.push_str(&format!(
                        "{label}: expected {expected:#018x}, actual {actual:#018x}\n"
                    )),
                    None => failures.push_str(&format!("    (\"{label}\", {actual:#018x}),\n")),
                }
            }
        }
    }
    assert!(failures.is_empty(), "CLI PNG pins differ:\n{failures}");
}

#[test]
fn cli_slice_and_mip_emit_missing_slice_warnings_on_stderr() {
    let dir = TempDir::new("cli_render_warning");
    let uid = "1.2.3.951.1";
    for (k, z) in [(0usize, 0.0), (1, 1.0), (2, 3.0)] {
        let mut slice = spec(
            uid,
            "CT",
            1,
            1,
            vec![10 + k as i32 * 10],
            [1.0, 1.0],
            [0.0, 0.0, z],
        );
        slice.slice_spacing_hint = Some(1.0);
        dir.write(&format!("s_{k}.dcm"), &image_bytes(&slice));
    }
    for (mode, args) in [
        (
            "slice",
            vec![
                s("slice"),
                dir_arg(dir.path()),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("0"),
                s("--window"),
                s("127.5,255"),
                s("--out"),
                path_arg(&dir.path().join("slice.png")),
            ],
        ),
        (
            "mip",
            vec![
                s("mip"),
                dir_arg(dir.path()),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--window"),
                s("127.5,255"),
                s("--out"),
                path_arg(&dir.path().join("mip.png")),
            ],
        ),
    ] {
        let output = trasluz(&args);
        assert!(
            output.status.success(),
            "{mode} stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
        assert!(
            stderr.contains("warning") && stderr.contains("missing"),
            "{mode} should warn about missing slices on stderr, got: {stderr}"
        );
    }
}

#[test]
fn cli_sheared_series_warns_probes_true_positions_and_renders() {
    let dir = TempDir::new("cli_sheared");
    let uid = "1.2.3.970.1";
    let rows = 2usize;
    let cols = 3usize;
    for k in 0..3usize {
        let samples: Vec<i32> = (0..rows * cols)
            .map(|i| (k * 30 + (i / cols) * 10 + (i % cols)) as i32)
            .collect();
        let mut slice = spec(
            uid,
            "CT",
            rows as u16,
            cols as u16,
            samples,
            [1.0, 1.0],
            [10.0, 20.0 + 2.0 * k as f64, 30.0 + 5.0 * k as f64],
        );
        slice.slice_spacing_hint = Some(5.0);
        dir.write(&format!("s_{k}.dcm"), &image_bytes(&slice));
    }
    let series_output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        series_output.status.success(),
        "series stderr: {}",
        String::from_utf8_lossy(&series_output.stderr)
    );
    let series_json: Value = serde_json::from_slice(&series_output.stdout).expect("series JSON");
    let warnings = series_json["series"][0]["warnings"]
        .as_array()
        .expect("series warnings");
    assert!(
        warnings.iter().any(|warning| {
            let lower = warning.as_str().unwrap_or("").to_lowercase();
            lower.contains("gantry tilt") && lower.contains("21.801")
        }),
        "series warnings should include gantry tilt 21.801: {warnings:?}"
    );

    let probe_output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(uid),
        s("--voxel"),
        s("1,1,1"),
    ]);
    assert!(
        probe_output.status.success(),
        "probe stderr: {}",
        String::from_utf8_lossy(&probe_output.stderr)
    );
    let probe_json: Value = serde_json::from_slice(&probe_output.stdout).expect("probe JSON");
    assert_eq!(probe_json["value"], json!(41.0));
    assert_eq!(probe_json["patient_mm"], json!([11.0, 23.0, 35.0]));

    let axial_out = dir.path().join("axial.png");
    let axial_output = trasluz(&[
        s("slice"),
        dir_arg(dir.path()),
        s("--series"),
        s(uid),
        s("--plane"),
        s("axial"),
        s("--index"),
        s("1"),
        s("--window"),
        s("127.5,255"),
        s("--out"),
        path_arg(&axial_out),
    ]);
    assert!(
        axial_output.status.success(),
        "slice stderr: {}",
        String::from_utf8_lossy(&axial_output.stderr)
    );
    let axial_stderr = String::from_utf8_lossy(&axial_output.stderr).to_lowercase();
    assert!(
        axial_stderr.contains("warning")
            && axial_stderr.contains("gantry tilt")
            && axial_stderr.contains("21.801"),
        "slice stderr should carry gantry tilt warning: {axial_stderr}"
    );
    let (width, height, _, _, pixels) = decode_png(&std::fs::read(&axial_out).expect("axial PNG"));
    assert_eq!((width, height), (3, 2));
    assert_eq!(
        pixels,
        vec![30, 31, 32, 40, 41, 42],
        "native axial slice must be acquired pixels untouched"
    );

    let mip_out = dir.path().join("mip.png");
    let mip_output = trasluz(&[
        s("mip"),
        dir_arg(dir.path()),
        s("--series"),
        s(uid),
        s("--plane"),
        s("axial"),
        s("--window"),
        s("127.5,255"),
        s("--out"),
        path_arg(&mip_out),
    ]);
    assert!(
        mip_output.status.success(),
        "mip stderr: {}",
        String::from_utf8_lossy(&mip_output.stderr)
    );
    let mip_stderr = String::from_utf8_lossy(&mip_output.stderr).to_lowercase();
    assert!(mip_stderr.contains("gantry tilt") && mip_stderr.contains("21.801"));
    let (width, height, _, _, _) = decode_png(&std::fs::read(&mip_out).expect("mip PNG"));
    assert_eq!(
        (width, height),
        (3, 6),
        "corrected axial MIP extent includes all shifted slice footprints"
    );

    for plane in ["coronal", "sagittal"] {
        let out = dir.path().join(format!("{plane}.png"));
        let output = trasluz(&[
            s("slice"),
            dir_arg(dir.path()),
            s("--series"),
            s(uid),
            s("--plane"),
            s(plane),
            s("--index"),
            s("0"),
            s("--window"),
            s("127.5,255"),
            s("--out"),
            path_arg(&out),
        ]);
        assert!(
            output.status.success(),
            "{plane} stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .to_lowercase()
                .contains("gantry tilt")
        );
    }
}
