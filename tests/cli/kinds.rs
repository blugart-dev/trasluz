use super::*;

#[test]
fn jpeg_lossless_series_renders_and_skips_color_and_truncated_files() {
    let dir = TempDir::new("cli_jpeg");
    let good_uid = "1.2.3.110";
    let make_slice = |z: f64, samples: &[u16]| {
        let mut spec = spec(good_uid, "CT", 2, 2, Vec::new(), [1.0, 1.0], [0.0, 0.0, z]);
        spec.bits_allocated = 8;
        spec.bits_stored = Some(8);
        spec.high_bit = Some(7);
        let stream = encode_lossless_jpeg(&LosslessJpegSpec {
            width: 2,
            height: 2,
            precision: 8,
            predictor: 6,
            point_transform: 0,
            restart_interval: 0,
            samples,
        });
        let fragments = vec![
            stream[..stream.len() / 2].to_vec(),
            stream[stream.len() / 2..].to_vec(),
        ];
        let bytes = jpeg_dicom_file(&spec, TS_JPEG_LOSSLESS_P14, &[], &fragments);
        (spec, bytes)
    };
    let (_, slice0) = make_slice(0.0, &[10, 20, 30, 40]);
    let (_, slice1) = make_slice(1.0, &[50, 60, 70, 80]);
    dir.write("jpeg_0.dcm", &slice0);
    dir.write("jpeg_1.dcm", &slice1);

    // Colour/multi-sample secondary capture with JPEG Lossless syntax.
    let color_uid = "1.2.3.111";
    let mut color = spec(
        color_uid,
        "OT",
        2,
        2,
        Vec::new(),
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    color.bits_allocated = 8;
    color.bits_stored = Some(8);
    color.high_bit = Some(7);
    color.samples_per_pixel = 3;
    let color_stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width: 2,
        height: 2,
        precision: 8,
        predictor: 1,
        point_transform: 0,
        restart_interval: 0,
        samples: &[1, 2, 3, 4],
    });
    dir.write(
        "color_jpeg.dcm",
        &jpeg_dicom_file(&color, TS_JPEG_LOSSLESS_P14, &[], &[color_stream]),
    );

    // Corrupt JPEG scan in its own series: must be skipped, not abort.
    let broken_uid = "1.2.3.112";
    let mut broken = spec(
        broken_uid,
        "CT",
        2,
        2,
        Vec::new(),
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    broken.bits_allocated = 8;
    broken.bits_stored = Some(8);
    broken.high_bit = Some(7);
    let good_stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width: 2,
        height: 2,
        precision: 8,
        predictor: 1,
        point_transform: 0,
        restart_interval: 0,
        samples: &[1, 2, 3, 4],
    });
    let broken_stream = good_stream[..good_stream.len() - 3].to_vec();
    dir.write(
        "broken_jpeg.dcm",
        &jpeg_dicom_file(&broken, TS_JPEG_LOSSLESS_SV1, &[], &[broken_stream]),
    );

    // DICOM says single-sample, but the JPEG SOF3 frame has 3 components.
    let multi_uid = "1.2.3.113";
    let mut multi_spec = spec(
        multi_uid,
        "CT",
        2,
        2,
        Vec::new(),
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    multi_spec.bits_allocated = 8;
    multi_spec.bits_stored = Some(8);
    multi_spec.high_bit = Some(7);
    let mut multi_stream = vec![0xFF, 0xD8];
    let sof3 = common::jpeg::jpeg_segment(
        0xC3,
        &common::jpeg::sof3_payload(2, 2, 8, &[(1, 0x11), (2, 0x11), (3, 0x11)]),
    );
    multi_stream.extend_from_slice(&sof3);
    multi_stream.extend_from_slice(&[0xFF, 0xD9]);
    dir.write(
        "multi_component_jpeg.dcm",
        &jpeg_dicom_file(&multi_spec, TS_JPEG_LOSSLESS_P14, &[], &[multi_stream]),
    );

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let series = parsed["series"].as_array().expect("series array");
    assert_eq!(series.len(), 1);
    assert_eq!(series[0]["uid"], json!(good_uid));
    assert_eq!(series[0]["warnings"], json!([]));
    let skipped = parsed["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 3, "skipped: {skipped:?}");
    let color_entry = find_skipped(&parsed, "file", "color_jpeg.dcm");
    let color_reason = color_entry["reason"].as_str().unwrap().to_lowercase();
    assert!(
        color_reason.contains("color")
            || color_reason.contains("samplesperpixel")
            || color_reason.contains("multi-component"),
        "color reason: {color_reason}"
    );
    let broken_entry = find_skipped(&parsed, "file", "broken_jpeg.dcm");
    let broken_reason = broken_entry["reason"].as_str().unwrap().to_lowercase();
    assert!(
        broken_reason.contains("jpeg") || broken_reason.contains("truncated"),
        "broken reason: {broken_reason}"
    );
    let multi_entry = find_skipped(&parsed, "file", "multi_component_jpeg.dcm");
    let multi_reason = multi_entry["reason"].as_str().unwrap().to_lowercase();
    assert!(
        (multi_reason.contains("multi-component") || multi_reason.contains("color"))
            && multi_reason.contains("not supported"),
        "multi-component reason: {multi_reason}"
    );

    let slice_path = dir.path().join("jpeg_axial.png");
    let output = trasluz(&[
        s("slice"),
        dir_arg(dir.path()),
        s("--series"),
        s(good_uid),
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
        "slice stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (width, height, color, depth, pixels) = decode_png(&std::fs::read(&slice_path).unwrap());
    assert_eq!((width, height), (2, 2));
    assert_eq!(color, png::ColorType::Grayscale);
    assert_eq!(depth, png::BitDepth::Eight);
    assert_eq!(pixels, vec![10, 20, 30, 40]);

    let mip_path = dir.path().join("jpeg_mip.png");
    let output = trasluz(&[
        s("mip"),
        dir_arg(dir.path()),
        s("--series"),
        s(good_uid),
        s("--plane"),
        s("axial"),
        s("--window"),
        s("127.5,255"),
        s("--out"),
        path_arg(&mip_path),
    ]);
    assert!(
        output.status.success(),
        "mip stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (_, _, _, _, mip_pixels) = decode_png(&std::fs::read(&mip_path).unwrap());
    assert_eq!(mip_pixels, vec![50, 60, 70, 80]);

    let output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(good_uid),
        s("--voxel"),
        s("1,1,1"),
    ]);
    assert!(output.status.success());
    let probe: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(probe["value"].as_f64(), Some(80.0));
}

#[test]
fn cli_skips_palette_color_and_modality_lut_with_clear_reasons() {
    let dir = TempDir::new("cli_unsupported_photometric");
    let palette_uid = "1.2.3.952.1";
    let mut palette = spec(
        palette_uid,
        "OT",
        1,
        1,
        vec![1],
        [1.0, 1.0],
        [0.0, 0.0, 0.0],
    );
    palette.extra_elements = vec![explicit_elem((0x0028, 0x0004), "CS", b"PALETTE COLOR")];
    dir.write("palette.dcm", &image_bytes(&palette));

    let lut_uid = "1.2.3.952.2";
    let mut lut = spec(lut_uid, "CT", 1, 1, vec![1], [1.0, 1.0], [0.0, 0.0, 0.0]);
    lut.extra_elements = vec![sequence_explicit(
        (0x0028, 0x3000),
        &[item_defined(&explicit_elem(
            (0x0028, 0x3002),
            "US",
            &0u16.to_le_bytes(),
        ))],
        false,
    )];
    dir.write("modality_lut.dcm", &image_bytes(&lut));

    let output = trasluz(&[s("series"), dir_arg(dir.path())]);
    assert!(was_done(&output));
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(parsed["series"], json!([]));
    let skipped = parsed["skipped"].as_array().expect("skipped");
    assert_eq!(skipped.len(), 2, "skipped: {skipped:?}");
    let palette_reason = find_skipped(&parsed, "file", "palette.dcm")["reason"]
        .as_str()
        .unwrap()
        .to_lowercase();
    assert!(
        palette_reason.contains("palette") && palette_reason.contains("not supported"),
        "palette reason: {palette_reason}"
    );
    let lut_reason = find_skipped(&parsed, "file", "modality_lut.dcm")["reason"]
        .as_str()
        .unwrap()
        .to_lowercase();
    assert!(
        lut_reason.contains("modality lut") && lut_reason.contains("not supported"),
        "LUT reason: {lut_reason}"
    );
    for uid in [palette_uid, lut_uid] {
        let probe = trasluz(&[
            s("probe"),
            dir_arg(dir.path()),
            s("--series"),
            s(uid),
            s("--voxel"),
            s("0,0,0"),
        ]);
        assert!(!probe.status.success());
        assert!(String::from_utf8_lossy(&probe.stderr).contains("skipped"));
    }
}
