use super::*;

#[test]
fn enhanced_ct_reads_shared_and_per_frame_functional_groups() {
    for syntax in [TestSyntax::Explicit, TestSyntax::Implicit, TestSyntax::Rle] {
        let mut spec = EnhancedSpec::new(syntax, "CT", 2, 3);
        spec.frames = vec![
            vec![1, 2, 3, 4, 5, 6],
            vec![10, 11, 12, 13, 14, 15],
            vec![20, 21, 22, 23, 24, 25],
        ];
        spec.shared_parts = vec![
            pixel_measures(syntax, [0.5, 0.8], Some(2.0), Some(2.0)),
            plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
            pixel_value_transformation(syntax, 1.0, -1000.0),
            frame_voi_lut(syntax, 40.0, 400.0),
        ];
        spec.per_frame_parts = vec![
            vec![plane_position(syntax, [10.0, 20.0, 30.0])],
            vec![
                plane_position(syntax, [10.0, 20.0, 32.0]),
                pixel_value_transformation(syntax, 2.0, 10.0),
                frame_voi_lut(syntax, 100.0, 200.0),
            ],
            vec![plane_position(syntax, [10.0, 20.0, 34.0])],
        ];
        let bytes = spec.build();
        let image =
            parse_dicom(&bytes).unwrap_or_else(|err| panic!("{syntax:?} enhanced CT parse: {err}"));
        assert_eq!(image.frames.len(), 3);
        assert_eq!(image.frame_metadata.len(), 3);
        assert_eq!(image.frame_metadata[0].image_position, [10.0, 20.0, 30.0]);
        assert_eq!(image.frame_metadata[1].image_position, [10.0, 20.0, 32.0]);
        assert_eq!(image.frame_metadata[2].image_position, [10.0, 20.0, 34.0]);
        assert_eq!(image.frame_metadata[1].pixel_spacing_mm, [0.5, 0.8]);
        assert_eq!(image.frame_metadata[1].rescale_slope, 2.0);
        assert_eq!(image.frame_metadata[1].rescale_intercept, 10.0);
        assert_eq!(image.frame_metadata[0].rescale_slope, 1.0);
        assert_eq!(image.frame_metadata[0].rescale_intercept, -1000.0);
        assert_eq!(image.frame_metadata[2].rescale_slope, 1.0);
        assert_eq!(image.frame_metadata[1].window_center, Some(100.0));
        assert_eq!(image.frame_metadata[1].window_width, Some(200.0));
        assert_eq!(image.frame_metadata[0].window_center, Some(40.0));
        assert_eq!(image.frame_metadata[2].window_width, Some(400.0));
        assert_eq!(image.frames[1].samples[0], 10);

        let dir = TempDir::new("enhanced_ct_probe");
        dir.write("enh.dcm", &bytes);
        let series = series_json(&dir);
        assert_eq!(series["series"].as_array().unwrap().len(), 1);
        assert_eq!(series["series"][0]["slices"], json!(3));
        // Frame 1 (frame index 1) voxel (x=1,y=1) is at row-major index
        // y*cols+x = 4, raw 14: 14 * per-frame slope 2 + intercept 10 = 38.
        let probe = probe_json(&dir, &spec.series_uid, "1,1,1");
        assert_eq!(probe["value"], json!(38.0));
        assert_eq!(
            probe["patient_mm"],
            json!([10.0 + 1.0 * 0.8, 20.0 + 1.0 * 0.5, 32.0])
        );
        let transfer = match syntax {
            TestSyntax::Explicit => TransferSyntax::ExplicitVrLittleEndian,
            TestSyntax::Implicit => TransferSyntax::ImplicitVrLittleEndian,
            TestSyntax::Rle => TransferSyntax::RleLossless,
        };
        assert_eq!(image.transfer_syntax, transfer);
    }
}

#[test]
fn enhanced_mr_effective_echo_time_fd_parses_in_supported_syntaxes() {
    for syntax in [TestSyntax::Explicit, TestSyntax::Implicit, TestSyntax::Rle] {
        let mut spec = EnhancedSpec::new(syntax, "MR", 1, 1);
        spec.frames = vec![vec![5]];
        spec.shared_parts = vec![
            pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
            plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
            pixel_value_transformation(syntax, 1.0, 0.0),
        ];
        spec.per_frame_parts = vec![vec![
            plane_position(syntax, [0.0, 0.0, 0.0]),
            mr_echo(syntax, 15.5),
        ]];
        let image = parse_dicom(&spec.build())
            .unwrap_or_else(|err| panic!("{syntax:?} enhanced MR FD: {err}"));
        assert_eq!(image.frame_metadata.len(), 1);
        assert_eq!(image.frame_metadata[0].effective_echo_time, Some(15.5));
    }
}

#[test]
fn enhanced_large_multiframe_over_old_limit_is_listed_and_probed() {
    let rows = 512usize;
    let cols = 512usize;
    let frames = 65usize;
    assert!(rows * cols * frames > 16_777_216);
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "CT", rows as u16, cols as u16);
    spec.series_uid = "1.2.3.enhanced.large".to_string();
    spec.frames = (0..frames)
        .map(|index| vec![(index % 60000) as i32; rows * cols])
        .collect();
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(2.0), Some(2.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..frames)
        .map(|index| vec![plane_position(syntax, [0.0, 0.0, index as f64 * 2.0])])
        .collect();
    let dir = TempDir::new("enhanced_large_multiframe");
    dir.write("large.dcm", &spec.build());

    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(
        volumes.len(),
        1,
        "large enhanced file must be listed: {series}"
    );
    assert_eq!(volumes[0]["uid"], json!(spec.series_uid));
    assert_eq!(volumes[0]["slices"], json!(frames));
    assert!(volumes[0].get("description").is_none());

    let probe = probe_json(&dir, &spec.series_uid, "0,0,64");
    assert_eq!(probe["value"], json!(64.0));
}

#[test]
fn enhanced_decode_memory_budget_is_configurable_and_rejects_oversized_files() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "CT", 512, 512);
    spec.series_uid = "1.2.3.enhanced.budget".to_string();
    spec.frames = vec![vec![1; 512 * 512]; 3];
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..3)
        .map(|index| vec![plane_position(syntax, [0.0, 0.0, index as f64])])
        .collect();
    let dir = TempDir::new("enhanced_budget");
    dir.write("budget.dcm", &spec.build());
    let output = cli_trasluz_with_env(
        &["series".to_string(), dir_arg(dir.path())],
        "TRASLUZ_DECODE_MEMORY_MB",
        "1",
    );
    assert!(
        was_done(&output),
        "series failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("series JSON");
    assert_eq!(parsed["series"], json!([]));
    let skipped = parsed["skipped"].as_array().expect("skipped");
    assert_eq!(skipped.len(), 1);
    let reason = skipped[0]["reason"].as_str().unwrap().to_lowercase();
    assert!(
        reason.contains("memory") && reason.contains("limit"),
        "budget skip reason: {reason}"
    );
}

#[test]
fn enhanced_selected_frame_does_not_decode_corrupt_unrequested_rle_frames() {
    let syntax = TestSyntax::Rle;
    let mut spec = EnhancedSpec::new(syntax, "CT", 1, 1);
    spec.series_uid = "1.2.3.enhanced.selective".to_string();
    spec.frames = vec![vec![7], vec![8], vec![9]];
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..3)
        .map(|index| vec![plane_position(syntax, [0.0, 0.0, index as f64])])
        .collect();
    let mut bytes = spec.build();
    let pixel_tag = tag_bytes(TAG_PIXEL_DATA);
    let pixel_pos = bytes
        .windows(pixel_tag.len())
        .rposition(|window| window == pixel_tag)
        .expect("PixelData tag");
    let mut item_pos = pixel_pos + 12;
    let bot_len = u32::from_le_bytes([
        bytes[item_pos + 4],
        bytes[item_pos + 5],
        bytes[item_pos + 6],
        bytes[item_pos + 7],
    ]) as usize;
    item_pos += 8 + bot_len;
    let first_len = u32::from_le_bytes([
        bytes[item_pos + 4],
        bytes[item_pos + 5],
        bytes[item_pos + 6],
        bytes[item_pos + 7],
    ]) as usize;
    item_pos += 8 + first_len;
    // Corrupt the second frame's RLE header (declared segment count = 0).
    bytes[item_pos + 8..item_pos + 12].copy_from_slice(&0u32.to_le_bytes());

    let dir = TempDir::new("enhanced_selective_rle");
    dir.write("selective.dcm", &bytes);
    let series = series_json(&dir);
    assert_eq!(series["series"][0]["slices"], json!(3));
    let probe = probe_json(&dir, &spec.series_uid, "0,0,0");
    assert_eq!(probe["value"], json!(7.0));
}

#[test]
fn legacy_multiframe_without_positions_is_skipped_clearly() {
    let mut spec = ImageSpec::new(
        "1.2.3.legacy.multiframe",
        2,
        2,
        vec![1, 2, 3, 4, 5, 6, 7, 8],
    );
    spec.modality = "US".to_string();
    spec.number_of_frames = Some(2);
    let mut bytes = file_meta(TS_EXPLICIT_LE);
    bytes.extend_from_slice(&explicit_elem(
        TAG_SERIES_UID,
        "UI",
        b"1.2.3.legacy.multiframe",
    ));
    bytes.extend_from_slice(&explicit_elem(TAG_MODALITY, "CS", b"US"));
    bytes.extend_from_slice(&explicit_elem(TAG_ROWS, "US", &2u16.to_le_bytes()));
    bytes.extend_from_slice(&explicit_elem(TAG_COLS, "US", &2u16.to_le_bytes()));
    bytes.extend_from_slice(&explicit_elem(
        TAG_BITS_ALLOCATED,
        "US",
        &16u16.to_le_bytes(),
    ));
    bytes.extend_from_slice(&explicit_elem(
        TAG_PIXEL_REPRESENTATION,
        "US",
        &0u16.to_le_bytes(),
    ));
    bytes.extend_from_slice(&explicit_elem(
        TAG_SAMPLES_PER_PIXEL,
        "US",
        &1u16.to_le_bytes(),
    ));
    bytes.extend_from_slice(&explicit_elem(TAG_NUMBER_OF_FRAMES, "IS", b"2"));
    bytes.extend_from_slice(&explicit_elem(TAG_PIXEL_DATA, "OW", &[0; 16]));
    let err = parse_dicom(&bytes).expect_err("legacy multiframe without positions must be skipped");
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("multi-frame") || message.contains("multiframe"),
        "message: {message}"
    );
    assert!(
        message.contains("position") || message.contains("ultrasound") || message.contains("xa"),
        "message: {message}"
    );
    assert!(
        message.contains("not supported") || message.contains("unsupported"),
        "message: {message}"
    );
    let dir = TempDir::new("legacy_multiframe_skipped");
    dir.write("legacy.dcm", &bytes);
    let series = series_json(&dir);
    assert_eq!(series["series"], json!([]));
    let skipped = series["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 1);
    let reason = skipped[0]["reason"].as_str().unwrap().to_lowercase();
    assert!(
        reason.contains("multi-frame") && reason.contains("position"),
        "skip reason: {reason}"
    );
}

#[test]
fn enhanced_all_supported_transfer_syntaxes_parse_frames() {
    let rows = 2usize;
    let cols = 2usize;
    let frames_samples = vec![vec![1, 2, 3, 4], vec![5, 6, 7, 8]];
    for syntax in [TestSyntax::Explicit, TestSyntax::Implicit, TestSyntax::Rle] {
        let mut spec = EnhancedSpec::new(syntax, "CT", rows as u16, cols as u16);
        spec.frames = frames_samples.clone();
        spec.shared_parts = vec![
            pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
            plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
            pixel_value_transformation(syntax, 1.0, 0.0),
        ];
        spec.per_frame_parts = vec![
            vec![plane_position(syntax, [0.0, 0.0, 0.0])],
            vec![plane_position(syntax, [0.0, 0.0, 1.0])],
        ];
        let image = parse_dicom(&spec.build()).unwrap_or_else(|err| panic!("{syntax:?}: {err}"));
        assert_eq!(image.frames.len(), 2);
        assert_eq!(image.frames[0].samples, vec![1, 2, 3, 4]);
        assert_eq!(image.frames[1].samples, vec![5, 6, 7, 8]);
        assert_eq!(image.frame_metadata[1].image_position, [0.0, 0.0, 1.0]);
    }
    // JPEG Lossless Process 14 and SV1.
    for (ts_uid, expected_ts) in [
        (TS_JPEG_LOSSLESS_P14, TransferSyntax::JpegLosslessProcess14),
        (TS_JPEG_LOSSLESS_SV1, TransferSyntax::JpegLosslessSv1),
    ] {
        let syntax = TestSyntax::Explicit;
        let mut spec = ImageSpec::new("1.2.3.enhanced.jpeg", rows as u16, cols as u16, vec![]);
        spec.syntax = syntax;
        spec.number_of_frames = Some(2);
        spec.extra_elements = vec![
            seq(
                syntax,
                TAG_SHARED_FG,
                &[fg_item(
                    syntax,
                    &[
                        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
                        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
                        pixel_value_transformation(syntax, 1.0, 0.0),
                    ],
                )],
                false,
            ),
            seq(
                syntax,
                TAG_PER_FRAME_FG,
                &[
                    fg_item(syntax, &[plane_position(syntax, [0.0, 0.0, 0.0])]),
                    fg_item(syntax, &[plane_position(syntax, [0.0, 0.0, 1.0])]),
                ],
                false,
            ),
        ];
        let frames_u16 = [vec![1u16, 2, 3, 4], vec![5u16, 6, 7, 8]];
        let fragments: Vec<Vec<u8>> = frames_u16
            .iter()
            .map(|samples| {
                encode_lossless_jpeg(&LosslessJpegSpec {
                    width: cols,
                    height: rows,
                    precision: 12,
                    predictor: 1,
                    point_transform: 0,
                    restart_interval: 0,
                    samples,
                })
            })
            .collect();
        let mut bot = Vec::new();
        let mut offset = 0u32;
        for fragment in &fragments {
            bot.push(offset);
            offset += 8 + fragment.len() as u32;
        }
        let bytes = jpeg_dicom_file(&spec, ts_uid, &bot, &fragments);
        let image =
            parse_dicom(&bytes).unwrap_or_else(|err| panic!("{ts_uid} enhanced JPEG: {err}"));
        assert_eq!(image.transfer_syntax, expected_ts);
        assert_eq!(image.frames.len(), 2);
        assert_eq!(image.frames[0].samples, vec![1, 2, 3, 4]);
        assert_eq!(image.frames[1].samples, vec![5, 6, 7, 8]);
        assert_eq!(image.frame_metadata[1].image_position, [0.0, 0.0, 1.0]);
    }
}

#[test]
fn hostile_functional_group_sequences_fail_cleanly() {
    let syntax = TestSyntax::Explicit;
    // NumberOfFrames / PerFrameFunctionalGroups item count mismatch.
    let mut spec = EnhancedSpec::new(syntax, "CT", 1, 1);
    spec.frames = vec![vec![1]];
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
    ];
    spec.per_frame_parts = vec![vec![plane_position(syntax, [0.0, 0.0, 0.0])]];
    let mut mismatch = spec.build();
    // Replace NumberOfFrames "1" with "2" in the explicit dataset.
    let needle = explicit_elem(TAG_NUMBER_OF_FRAMES, "IS", b"1");
    let replacement = explicit_elem(TAG_NUMBER_OF_FRAMES, "IS", b"2");
    let pos = mismatch
        .windows(needle.len())
        .position(|window| window == needle)
        .expect("NumberOfFrames element");
    mismatch.splice(pos..pos + needle.len(), replacement);
    let err = parse_dicom(&mismatch).expect_err("mismatched frame/item count must fail");
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("frame") && message.contains("item"),
        "message: {message}"
    );

    // Deeply nested sequences inside a functional group item must be rejected
    // at the depth bound, never panic or recurse without limit.
    let mut nested = explicit_elem((0x0008, 0x0008), "CS", b"X");
    for _ in 0..80 {
        nested = seq(
            syntax,
            (0x0008, 0x1140),
            &[fg_item(syntax, &[nested])],
            false,
        );
    }
    let mut deep = EnhancedSpec::new(syntax, "CT", 1, 1);
    deep.frames = vec![vec![1]];
    deep.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        nested,
    ];
    deep.per_frame_parts = vec![vec![plane_position(syntax, [0.0, 0.0, 0.0])]];
    assert!(parse_dicom(&deep.build()).is_err());

    // Every prefix of a valid enhanced file must either parse or error
    // cleanly (no panic, no out-of-bounds).
    let mut valid = EnhancedSpec::new(syntax, "CT", 1, 1);
    valid.frames = vec![vec![7]];
    valid.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
    ];
    valid.per_frame_parts = vec![vec![plane_position(syntax, [0.0, 0.0, 0.0])]];
    let valid_bytes = valid.build();
    for cut in 0..valid_bytes.len() {
        let result = std::panic::catch_unwind(|| parse_dicom(&valid_bytes[..cut]));
        assert!(result.is_ok(), "panic on enhanced prefix {cut}");
    }
    parse_dicom(&valid_bytes).expect("full enhanced file parses");
}

#[test]
fn enhanced_metadata_only_many_frames_stays_bounded() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "CT", 1, 1);
    spec.frames = (0..256).map(|index| vec![index]).collect();
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..256)
        .map(|index| vec![plane_position(syntax, [0.0, 0.0, index as f64])])
        .collect();
    let dir = TempDir::new("enhanced_many_frames");
    dir.write("many.dcm", &spec.build());
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 1);
    assert_eq!(volumes[0]["slices"], json!(256));
}

#[test]
fn dimension_description_label_uses_ps36_tag_0020_9421() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "MR", 1, 1);
    spec.series_uid = "1.2.3.7001.dimlabel".to_string();
    spec.top_level_extra.push(dimension_index_sequence(
        syntax,
        &[("PhaseName", TAG_ACQUISITION_NUMBER, None)],
    ));
    spec.top_level_extra
        .push(dimension_organization_sequence(syntax));
    spec.frames = vec![vec![10], vec![20]];
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = vec![
        vec![
            plane_position(syntax, [0.0, 0.0, 0.0]),
            frame_content(syntax, &[1], None, None),
        ],
        vec![
            plane_position(syntax, [0.0, 0.0, 0.0]),
            frame_content(syntax, &[2], None, None),
        ],
    ];
    let dir = TempDir::new("dimension_label_tag");
    dir.write("dimlabel.dcm", &spec.build());
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(
        volumes.len(),
        2,
        "duplicate positions split by dimension: {series}"
    );
    for volume in volumes {
        let description = volume["description"]
            .as_str()
            .expect("description")
            .to_lowercase();
        assert!(
            description.contains("phasename"),
            "DimensionDescriptionLabel (0020,9421) must be read: {description}"
        );
    }
}

#[test]
fn shared_large_stack_id_is_not_copied_per_frame() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "CT", 1, 1);
    spec.series_uid = "1.2.3.7001.sharedstack".to_string();
    spec.frames = vec![vec![1]; 20_000];
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
        text(syntax, TAG_STACK_ID, "SH", &"S".repeat(60_000)),
    ];
    spec.per_frame_parts = (0..20_000)
        .map(|frame| vec![plane_position(syntax, [0.0, 0.0, frame as f64])])
        .collect();
    let dir = TempDir::new("shared_large_stack");
    let bytes = spec.build();
    assert!(
        bytes.len() < 2_000_000,
        "hostile file size: {}",
        bytes.len()
    );
    dir.write("shared.dcm", &bytes);
    let start = std::time::Instant::now();
    let series = series_json(&dir);
    let elapsed = start.elapsed();
    assert!(
        elapsed.as_secs_f64() < 15.0,
        "series with shared 60 kB StackID took {:.2}s",
        elapsed.as_secs_f64()
    );
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 1, "shared StackID volume: {series}");
    assert_eq!(volumes[0]["slices"], json!(20_000));
}

#[test]
fn metadata_memory_budget_accounts_for_string_payloads() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "CT", 1, 1);
    spec.series_uid = "1.2.3.7001.stringbudget".to_string();
    spec.frames = vec![vec![1]; 128];
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..128)
        .map(|frame| {
            let stack_id = format!("{:0>40000}", frame);
            vec![
                plane_position(syntax, [0.0, 0.0, frame as f64]),
                frame_content(syntax, &[], Some(&stack_id), None),
            ]
        })
        .collect();
    let dir = TempDir::new("string_budget");
    dir.write("strings.dcm", &spec.build());
    let output = cli_trasluz_with_env(
        &["series".to_string(), dir_arg(dir.path())],
        "TRASLUZ_DECODE_MEMORY_MB",
        "4",
    );
    assert!(
        was_done(&output),
        "series failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("series JSON");
    assert_eq!(
        parsed["series"],
        json!([]),
        "metadata string payloads over budget must be rejected, not silently retained"
    );
    let skipped = parsed["skipped"].as_array().expect("skipped");
    let reason = skipped
        .iter()
        .filter_map(|entry| entry["reason"].as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let reason = reason.to_lowercase();
    assert!(
        reason.contains("memory") && reason.contains("limit"),
        "budget skip reason: {reason}"
    );
}
