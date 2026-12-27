use super::*;

#[test]
fn enhanced_mr_multidimension_file_splits_into_selectable_volumes() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "MR", 1, 2);
    spec.series_uid = "1.2.3.enhanced.mr.1".to_string();
    spec.top_level_extra.push(dimension_index_sequence(
        syntax,
        &[
            ("Echo", TAG_EFFECTIVE_ECHO_TIME, Some(TAG_MR_ECHO)),
            ("BValue", TAG_DIFFUSION_B_VALUE, Some(TAG_MR_DIFFUSION)),
            ("Slice", TAG_IN_STACK_POSITION, Some(TAG_FRAME_CONTENT)),
        ],
    ));
    spec.top_level_extra
        .push(dimension_organization_sequence(syntax));
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(2.0), Some(2.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    let echoes = [10.0, 20.0];
    let b_values = [0.0, 1000.0];
    let mut frame_index = 0usize;
    for (echo_index, &echo) in echoes.iter().enumerate() {
        for (b_index, &b_value) in b_values.iter().enumerate() {
            for slice in 0..2usize {
                let volume = echo_index * 2 + b_index;
                let value = (volume * 100 + slice * 10) as i32;
                spec.frames.push(vec![value, value + 1]);
                spec.per_frame_parts.push(vec![
                    plane_position(syntax, [0.0, 0.0, slice as f64 * 2.0]),
                    frame_content(
                        syntax,
                        &[echo_index as u32, b_index as u32, slice as u32],
                        Some(&format!("e{echo_index}_b{b_index}")),
                        Some(slice as u32 + 1),
                    ),
                    mr_echo(syntax, echo),
                    mr_diffusion(syntax, b_value),
                ]);
                frame_index += 1;
            }
        }
    }
    assert_eq!(frame_index, 8);
    let bytes = spec.build();
    let image = parse_dicom(&bytes).expect("enhanced MR parse");
    assert_eq!(image.frames.len(), 8);
    assert_eq!(image.frame_metadata.len(), 8);
    assert_eq!(image.frame_metadata[0].effective_echo_time, Some(10.0));
    assert_eq!(image.frame_metadata[1].diffusion_b_value, Some(0.0));
    assert_eq!(image.frame_metadata[2].effective_echo_time, Some(10.0));
    assert_eq!(image.frame_metadata[2].diffusion_b_value, Some(1000.0));
    assert_eq!(image.frame_metadata[6].effective_echo_time, Some(20.0));

    let dir = TempDir::new("enhanced_mr_split");
    dir.write("mr.dcm", &bytes);
    let first = series_json(&dir);
    let second = series_json(&dir);
    assert_eq!(first, second, "split ids/descriptions must be stable");
    let volumes = first["series"].as_array().expect("series array");
    assert_eq!(volumes.len(), 4, "expected 4 echo/b-value volumes: {first}");
    let mut uids: Vec<String> = Vec::new();
    for volume in volumes {
        let uid = volume["uid"].as_str().expect("uid").to_string();
        assert_ne!(uid, spec.series_uid, "split volume needs a derived id");
        assert!(uid.starts_with(&spec.series_uid), "uid {uid}");
        assert!(!uids.contains(&uid));
        uids.push(uid);
        assert_eq!(volume["slices"], json!(2));
        let description = volume["description"]
            .as_str()
            .expect("description of distinguishing fields")
            .to_lowercase();
        assert!(
            description.contains("echo") && description.contains("b"),
            "description: {description}"
        );
    }
    // Each volume selects its own two slices; no volume mixes values from
    // another echo/b-value combination.
    let mut seen_pairs = std::collections::BTreeSet::new();
    for uid in &uids {
        let slice0 = probe_json(&dir, uid, "0,0,0")["value"].as_f64().unwrap() as i32;
        let slice1 = probe_json(&dir, uid, "0,0,1")["value"].as_f64().unwrap() as i32;
        assert_eq!(slice1 - slice0, 10, "volume {uid} mixed slices");
        assert_eq!(slice0 % 100, 0, "unexpected value {slice0}");
        assert!(seen_pairs.insert((slice0, slice1)));
    }
    assert_eq!(seen_pairs.len(), 4);
    // Later slices carry the same slice-local pattern; probes work for
    // both slices because every split volume retains true geometry.
    for uid in &uids {
        let output = cli_trasluz(&[
            "slice".to_string(),
            dir_arg(dir.path()),
            "--series".to_string(),
            uid.clone(),
            "--plane".to_string(),
            "axial".to_string(),
            "--index".to_string(),
            "1".to_string(),
            "--window".to_string(),
            "127.5,255".to_string(),
            "--out".to_string(),
            dir.path()
                .join(format!("{}.png", uid.replace('#', "_")))
                .to_str()
                .unwrap()
                .to_string(),
        ]);
        assert!(
            output.status.success(),
            "slice failed for {uid}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn enhanced_mr_splits_different_orientation_and_frame_type() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "MR", 1, 1);
    spec.series_uid = "1.2.3.enhanced.mr.orient".to_string();
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    let axial_iop = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let coronal_iop = [1.0, 0.0, 0.0, 0.0, 0.0, -1.0];
    for slice in 0..2usize {
        spec.frames.push(vec![10 + slice as i32]);
        spec.per_frame_parts.push(vec![
            plane_position(syntax, [0.0, 0.0, slice as f64 * 2.0]),
            plane_orientation(syntax, axial_iop),
            mr_image_frame_type(syntax, &["ORIGINAL", "PRIMARY", "M", "SE", "M", "FFE", "M"]),
        ]);
        spec.frames.push(vec![100 + slice as i32]);
        spec.per_frame_parts.push(vec![
            plane_position(syntax, [0.0, slice as f64 * 2.0, 0.0]),
            plane_orientation(syntax, coronal_iop),
            mr_image_frame_type(syntax, &["ORIGINAL", "PRIMARY", "M", "SE", "M", "FFE", "P"]),
        ]);
    }
    let bytes = spec.build();
    let dir = TempDir::new("enhanced_orientation_split");
    dir.write("orient.dcm", &bytes);
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 2, "orientation/type volumes: {series}");
    for volume in volumes {
        assert_eq!(volume["slices"], json!(2));
        let description = volume["description"].as_str().unwrap().to_lowercase();
        assert!(
            description.contains("orientation") || description.contains("frame_type"),
            "description: {description}"
        );
    }
    let uid_a = volumes
        .iter()
        .find(|volume| {
            probe_json(&dir, volume["uid"].as_str().unwrap(), "0,0,0")["value"] == json!(10.0)
        })
        .expect("axial magnitude volume")
        .clone();
    let uid_b = volumes
        .iter()
        .find(|volume| {
            probe_json(&dir, volume["uid"].as_str().unwrap(), "0,0,0")["value"] == json!(100.0)
        })
        .expect("coronal phase volume")
        .clone();
    assert_ne!(uid_a["uid"], uid_b["uid"]);
    assert_eq!(
        probe_json(&dir, uid_a["uid"].as_str().unwrap(), "0,0,1")["value"],
        json!(11.0)
    );
    assert_eq!(
        probe_json(&dir, uid_b["uid"].as_str().unwrap(), "0,0,1")["value"],
        json!(101.0)
    );
}

#[test]
fn classic_interleaved_multi_echo_volumes_are_split() {
    let dir = TempDir::new("classic_multi_echo");
    let uid = "1.2.3.classic.echo";
    for echo_index in 0..2usize {
        for slice in 0..2usize {
            let value = (echo_index * 50 + slice * 10) as i32;
            let mut spec = ImageSpec::new(uid, 1, 1, vec![value]);
            spec.ipp = [0.0, 0.0, slice as f64 * 2.0];
            spec.slice_spacing_hint = Some(2.0);
            spec.instance_number = (echo_index * 10 + slice + 1) as i32;
            spec.extra_elements = vec![
                explicit_elem(
                    TAG_ECHO_TIME,
                    "DS",
                    (10.0 * (echo_index + 1) as f64).to_string().as_bytes(),
                ),
                explicit_elem(
                    TAG_ECHO_NUMBERS,
                    "IS",
                    (echo_index + 1).to_string().as_bytes(),
                ),
            ];
            dir.write(&format!("e{echo_index}_s{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 2, "expected two echo volumes: {series}");
    for volume in volumes {
        assert_eq!(volume["slices"], json!(2));
        let description = volume["description"].as_str().unwrap().to_lowercase();
        assert!(
            description.contains("echo")
                && (description.contains("10") || description.contains("20")),
            "description: {description}"
        );
    }
    let mut values = Vec::new();
    for volume in volumes {
        let uid = volume["uid"].as_str().unwrap();
        assert_ne!(uid, "1.2.3.classic.echo");
        values.push((
            probe_json(&dir, uid, "0,0,0")["value"].as_f64().unwrap() as i32,
            probe_json(&dir, uid, "0,0,1")["value"].as_f64().unwrap() as i32,
        ));
    }
    values.sort();
    assert_eq!(values, vec![(0, 10), (50, 60)]);
    let again = series_json(&dir);
    assert_eq!(series, again, "classic split ids must be stable");
}

#[test]
fn classic_interleaved_diffusion_and_dynamic_volumes_are_split() {
    let dir = TempDir::new("classic_diffusion_dynamic");
    let uid = "1.2.3.classic.diff";
    for b_index in 0..2usize {
        for slice in 0..2usize {
            let value = (b_index * 100 + slice * 10) as i32;
            let mut spec = ImageSpec::new(uid, 1, 1, vec![value]);
            spec.ipp = [0.0, 0.0, slice as f64 * 2.0];
            spec.slice_spacing_hint = Some(2.0);
            let b_value: f64 = if b_index == 0 { 0.0 } else { 1000.0 };
            spec.extra_elements = vec![explicit_elem(
                TAG_DIFFUSION_B_VALUE,
                "FD",
                &b_value.to_le_bytes(),
            )];
            dir.write(&format!("b{b_index}_s{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 2, "expected b-value volumes: {series}");
    for volume in volumes {
        let description = volume["description"].as_str().unwrap().to_lowercase();
        assert!(description.contains("b") || description.contains("diffusion"));
        assert!(description.contains("0") || description.contains("1000"));
    }

    let dynamic_dir = TempDir::new("classic_dynamic");
    let dynamic_uid = "1.2.3.classic.dynamic";
    for phase in 0..2usize {
        for slice in 0..2usize {
            let value = (phase * 100 + slice * 10) as i32;
            let mut spec = ImageSpec::new(dynamic_uid, 1, 1, vec![value]);
            spec.ipp = [0.0, 0.0, slice as f64 * 2.0];
            spec.slice_spacing_hint = Some(2.0);
            spec.extra_elements = vec![
                explicit_elem(
                    TAG_ACQUISITION_NUMBER,
                    "IS",
                    (phase + 1).to_string().as_bytes(),
                ),
                explicit_elem(
                    TAG_TEMPORAL_POSITION_IDENTIFIER,
                    "IS",
                    (phase + 1).to_string().as_bytes(),
                ),
            ];
            dynamic_dir.write(&format!("p{phase}_s{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let series = series_json(&dynamic_dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 2, "expected dynamic phase volumes: {series}");
    for volume in volumes {
        let description = volume["description"].as_str().unwrap().to_lowercase();
        assert!(
            description.contains("phase")
                || description.contains("temporal")
                || description.contains("acquisition"),
            "description: {description}"
        );
    }
}

#[test]
fn classic_unique_positions_keep_one_volume_despite_slice_varying_attributes() {
    let dir = TempDir::new("classic_pet_unique_positions");
    let uid = "1.2.3.classic.pet.unique";
    for slice in 0..6usize {
        let mut spec = ImageSpec::new(uid, 1, 1, vec![(slice * 10) as i32]);
        spec.ipp = [0.0, 0.0, slice as f64 * 4.0];
        spec.slice_spacing_hint = Some(4.0);
        spec.extra_elements = vec![
            explicit_elem(
                TAG_ACQUISITION_NUMBER,
                "IS",
                (slice + 1).to_string().as_bytes(),
            ),
            explicit_elem(
                TAG_FRAME_REFERENCE_TIME,
                "DS",
                (slice * 100).to_string().as_bytes(),
            ),
        ];
        dir.write(&format!("pet_{slice}.dcm"), &image_bytes(&spec));
    }
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(
        volumes.len(),
        1,
        "slice-varying attributes must not split unique positions: {series}"
    );
    assert_eq!(volumes[0]["uid"], json!(uid));
    assert_eq!(volumes[0]["slices"], json!(6));
    assert!(volumes[0].get("description").is_none());
    assert_eq!(probe_json(&dir, uid, "0,0,5")["value"], json!(50.0));
}

#[test]
fn classic_tilted_unique_positions_keep_one_volume() {
    let dir = TempDir::new("classic_tilted_unique");
    let uid = "1.2.3.classic.tilt.unique";
    for slice in 0..8usize {
        let z = slice as f64 * 2.0;
        let mut spec = ImageSpec::new(uid, 1, 1, vec![slice as i32]);
        spec.ipp = [0.3 * z, 0.0, z];
        spec.slice_spacing_hint = Some(2.0);
        spec.extra_elements = vec![explicit_elem(
            TAG_ACQUISITION_NUMBER,
            "IS",
            (slice + 1).to_string().as_bytes(),
        )];
        dir.write(&format!("tilt_{slice}.dcm"), &image_bytes(&spec));
    }
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(
        volumes.len(),
        1,
        "tilted slices with unique positions must stay one volume: {series}"
    );
    assert_eq!(volumes[0]["uid"], json!(uid));
    assert_eq!(volumes[0]["slices"], json!(8));
    let warnings = volumes[0]["warnings"].as_array().expect("warnings");
    assert!(
        warnings.iter().any(|warning| warning
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("gantry tilt")),
        "expected gantry tilt warning: {series}"
    );
}

#[test]
fn classic_split_prefers_coarse_volume_attributes_over_slice_varying_ones() {
    let dir = TempDir::new("classic_coarse_split");
    let uid = "1.2.3.classic.coarse";
    let mut counter = 0usize;
    for echo_index in 0..2usize {
        for slice in 0..3usize {
            let value = (echo_index * 100 + slice * 10) as i32;
            let mut spec = ImageSpec::new(uid, 1, 1, vec![value]);
            spec.ipp = [0.0, 0.0, slice as f64 * 2.0];
            spec.slice_spacing_hint = Some(2.0);
            spec.extra_elements = vec![
                explicit_elem(
                    TAG_ECHO_TIME,
                    "DS",
                    (10.0 * (echo_index + 1) as f64).to_string().as_bytes(),
                ),
                explicit_elem(
                    TAG_ECHO_NUMBERS,
                    "IS",
                    (echo_index + 1).to_string().as_bytes(),
                ),
                explicit_elem(
                    TAG_ACQUISITION_NUMBER,
                    "IS",
                    (counter + 1).to_string().as_bytes(),
                ),
                explicit_elem(
                    TAG_FRAME_REFERENCE_TIME,
                    "DS",
                    (1000 + counter * 10).to_string().as_bytes(),
                ),
            ];
            counter += 1;
            dir.write(&format!("e{echo_index}_s{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(
        volumes.len(),
        2,
        "slice-varying attributes must not shatter echo volumes: {series}"
    );
    for volume in volumes {
        assert_eq!(volume["slices"], json!(3));
        let description = volume["description"].as_str().unwrap().to_lowercase();
        assert!(
            description.contains("echo")
                && (description.contains("10") || description.contains("20")),
            "description: {description}"
        );
    }
}

#[test]
fn enhanced_slice_varying_attributes_do_not_split_unique_positions() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "MR", 1, 1);
    spec.series_uid = "1.2.3.enhanced.unique".to_string();
    spec.frames = (0..3).map(|index| vec![index]).collect();
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(2.0), Some(2.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..3)
        .map(|index| {
            vec![
                plane_position(syntax, [0.0, 0.0, index as f64 * 2.0]),
                mr_echo(syntax, 10.0 + index as f64 * 5.0),
            ]
        })
        .collect();
    let dir = TempDir::new("enhanced_unique_positions");
    dir.write("mr.dcm", &spec.build());
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(
        volumes.len(),
        1,
        "slice-varying attributes must not split unique positions: {series}"
    );
    assert_eq!(volumes[0]["uid"], json!(spec.series_uid));
    assert_eq!(volumes[0]["slices"], json!(3));
    assert!(volumes[0].get("description").is_none());
}

#[test]
fn many_dimensions_split_cost_is_bounded() {
    let syntax = TestSyntax::Explicit;
    let dimensions: Vec<(String, Tag, Option<Tag>)> = (0..128)
        .map(|index| (format!("dim{index}"), TAG_ACQUISITION_NUMBER, None))
        .collect();
    let dimension_refs: Vec<(&str, Tag, Option<Tag>)> = dimensions
        .iter()
        .map(|(label, tag, group)| (label.as_str(), *tag, *group))
        .collect();
    let mut spec = EnhancedSpec::new(syntax, "MR", 1, 1);
    spec.series_uid = "1.2.3.7001.manydim".to_string();
    spec.top_level_extra
        .push(dimension_index_sequence(syntax, &dimension_refs));
    spec.top_level_extra
        .push(dimension_organization_sequence(syntax));
    spec.frames = (0..800).map(|index| vec![index % 200]).collect();
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..800)
        .map(|frame| {
            let values: Vec<u32> = (0..128).map(|_| frame as u32).collect();
            vec![
                plane_position(syntax, [0.0, 0.0, (frame % 8) as f64]),
                frame_content(syntax, &values, None, None),
            ]
        })
        .collect();
    let dir = TempDir::new("many_dimensions_bound");
    dir.write("manydim.dcm", &spec.build());
    let start = std::time::Instant::now();
    let series = series_json(&dir);
    let elapsed = start.elapsed();
    assert!(
        elapsed.as_secs_f64() < 8.0,
        "splitting 800 frames x 128 dimensions took {:.2}s",
        elapsed.as_secs_f64()
    );
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 800);
}
