use super::*;

#[test]
fn a_deflated_file_takes_what_its_image_needs() {
    let _alone = alone();
    for (name, shape, opens) in SHAPES {
        let dir = TempDir::new("memory-shape");
        let file = deflated(hostile(0, shape));
        assert!(file.len() < 2 * MB);
        dir.write("IM0", &file);

        let scan = within(ENOUGH, name, || scan_directory(dir.path()).unwrap());
        assert_eq!(scan.volumes.len(), usize::from(opens), "{name}");
        if opens {
            let raw: Vec<i32> = (0..256)
                .map(|at| scan.volumes[0].data[0].raw_value(at).unwrap())
                .collect();
            assert_eq!(raw, spec(0).samples, "{name}");
        } else {
            let reason = &scan.skipped[0].reason;
            assert!(reason.contains("a limit of Trasluz"), "{name}: {reason}");
        }

        let report = within(ENOUGH, name, || check(dir.path()));
        assert_eq!(report.summary.open_image_count, usize::from(opens));
    }
}

/// To list the elements, a value that is only counted is not held.
#[test]
fn the_elements_of_a_deflated_file_are_read_in_pieces() {
    let _alone = alone();
    for (name, shape) in [
        ("private element", private as Shape),
        ("inside a sequence", in_a_sequence),
        ("needed text", needed_text),
    ] {
        let dir = TempDir::new("memory-tags");
        let path = dir.write("IM0", &deflated(hostile(0, shape)));
        let args = ["tags".into(), path.into_os_string()];
        within(ENOUGH, name, || trasluz::cli::run(&args)).expect(name);
    }
}

#[test]
fn several_at_once_take_little_more_than_one() {
    let _alone = alone();
    let dir = TempDir::new("memory-parallel");
    for number in 0..8 {
        dir.write(&format!("IM{number}"), &deflated(hostile(number, private)));
    }
    let scan = within(ENOUGH, "scan", || scan_directory(dir.path()).unwrap());
    assert_eq!(scan.volumes.len(), 1);
    assert_eq!(scan.volumes[0].slices, 8);
    let report = within(ENOUGH, "doctor", || check(dir.path()));
    assert_eq!(report.summary.open_image_count, 8);
}

#[test]
fn pixels_that_the_image_has_no_place_for_are_not_kept() {
    let _alone = alone();
    let dir = TempDir::new("memory-surplus");
    let mut data = Packer::new();
    data.bytes(&metadata_dataset_bytes(&spec(0)));
    data.bytes(&header(TAG_PIXEL_DATA, "OW", HUGE))
        .fill(&[1], HUGE);
    dir.write("IM0", &deflated(data));
    let scan = within(ENOUGH, "scan", || scan_directory(dir.path()).unwrap());
    let reason = &scan.skipped[0].reason;
    assert!(
        reason.contains("does not match expected 512 bytes"),
        "{reason}"
    );
    let report = within(ENOUGH, "doctor", || check(dir.path()));
    assert_eq!(report.summary.open_image_count, 0);
}

#[test]
fn a_long_cine_is_read_frame_by_frame() {
    let _alone = alone();
    let dir = TempDir::new("memory-cine");
    dir.write("IM0", &deflated(large_cine()));
    let args = |args: &[&str]| args.iter().map(Into::into).collect::<Vec<_>>();
    let path = dir.path().to_str().unwrap();
    within(ENOUGH, "series", || {
        trasluz::cli::run(&args(&["series", path])).unwrap()
    });
    within(ENOUGH, "probe", || {
        trasluz::cli::run(&args(&[
            "probe", path, "--series", UID, "--voxel", "5,0,63",
        ]))
        .unwrap()
    });
    let out = dir.path().join("out.png");
    let mip = [
        &["mip", path, "--series", UID, "--plane", "axial"][..],
        &["--window", "127,255", "--out", out.to_str().unwrap()],
        &["--lang", "en"],
    ];
    let error = within(ENOUGH, "mip", || trasluz::cli::run(&args(&mip.concat())));
    let error = error.unwrap_err().to_string();
    assert!(error.contains("no MIP of a colour series"), "{error}");
    let report = within(2 * ENOUGH, "doctor", || check(dir.path()));
    assert_eq!(report.summary.open_image_count, 64);
}

/// A folder of files that say that they have a lot of frames.
#[test]
fn what_is_kept_of_each_frame_is_limited() {
    let _alone = alone();
    let dir = TempDir::new("memory-frames");
    for number in 0..12 {
        let mut data = Packer::new();
        data.bytes(&explicit_elem(
            TAG_SERIES_UID,
            "UI",
            format!("{UID}.{number}").as_bytes(),
        ));
        data.bytes(&explicit_elem(TAG_MODALITY, "CS", b"US"));
        for (tag, value) in [
            (TAG_ROWS, 1u16),
            (TAG_COLS, 1),
            (TAG_SAMPLES_PER_PIXEL, 3),
            (TAG_BITS_ALLOCATED, 8),
        ] {
            data.bytes(&explicit_elem(tag, "US", &value.to_le_bytes()));
        }
        data.bytes(&explicit_elem((0x0028, 0x0004), "CS", b"RGB"));
        data.bytes(&explicit_elem(TAG_NUMBER_OF_FRAMES, "IS", b"65534"));
        data.bytes(&header(PER_FRAME_GROUPS, "SQ", OPEN));
        let item = [tag_bytes(TAG_ITEM), [0; 4]].concat();
        data.fill(&item, 65_534 * 8);
        data.bytes(&delimiter(TAG_SEQ_DELIM));
        data.bytes(&header(TAG_PIXEL_DATA, "OW", 65_534 * 3));
        data.fill(&[1], 65_534 * 3);
        dir.write(&format!("IM{number}"), &deflated(data));
    }
    let args = ["series", dir.path().to_str().unwrap()].map(Into::into);
    within(300 * MB, "series", || trasluz::cli::run(&args).unwrap());
    within(300 * MB, "doctor", || check(dir.path()));
}

/// Small files whose texts are as long as they may be.
#[test]
fn the_texts_of_many_files_are_limited() {
    let _alone = alone();
    let write = |name: &str, broken: bool| {
        let dir = TempDir::new(name);
        for number in 0..250 {
            let mut data = Packer::new();
            data.bytes(&metadata_dataset_bytes(&spec(number)));
            for tag in [
                TAG_SERIES_DESCRIPTION,
                TAG_STUDY_UID,
                TAG_PATIENT_ID,
                TAG_IMAGE_TYPE,
                (0x0008, 0x0050),
                (0x0008, 0x1030),
                (0x0018, 0x0015),
                (0x0010, 0x0030),
            ] {
                data.bytes(&header(tag, "UN", 65_536));
                data.bytes(format!("{number:06}").as_bytes());
                data.fill(b"B", 65_530);
            }
            if broken {
                // The spacing, not a number: the error repeats it.
                data.bytes(&header((0x0028, 0x0030), "UN", 65_536));
                data.fill(b"X", 65_536);
            }
            data.bytes(&pixels(&spec(number)));
            dir.write(&format!("IM{number:03}"), &deflated(data));
        }
        dir
    };
    let fine = write("memory-texts", false);
    let broken = write("memory-broken-texts", true);
    let args = |dir: &TempDir| ["series", dir.path().to_str().unwrap()].map(Into::into);
    within(120 * MB, "series", || {
        trasluz::cli::run(&args(&fine)).unwrap()
    });
    let report = within(200 * MB, "doctor", || check(fine.path()));
    assert!(report.summary.open_image_count > 50);
    within(ENOUGH, "series, broken", || {
        trasluz::cli::run(&args(&broken)).unwrap()
    });
    let report = within(ENOUGH, "doctor, broken", || check(broken.path()));
    assert_eq!(report.summary.open_image_count, 0);
}

#[test]
fn a_deflated_file_reads_like_a_plain_one() {
    let _alone = alone();
    for undefined in [false, true] {
        let dataset = rich_dataset(undefined);
        let plain = [file_meta(TS_EXPLICIT_LE), dataset.clone()].concat();
        let plain = parse_dicom(&plain).expect("plain");
        assert_eq!(plain.warnings.len(), 2, "{:?}", plain.warnings);
        assert_eq!(plain.frames.len(), 2);
        let mut data = Packer::new();
        data.bytes(&dataset);
        for file in [
            deflated(data),
            [file_meta(DEFLATED), deflate_stored(&dataset)].concat(),
        ] {
            let read = format!("{:?}", parse_dicom(&file).expect("deflated"));
            let read = read.replace("DeflatedExplicitVr", "ExplicitVr");
            assert_eq!(read, format!("{plain:?}"));
        }
    }
}

/// Real content, that deflate cannot make small.
#[test]
fn a_large_deflated_study_loads_whole() {
    let _alone = alone();
    let noise = |seed: usize| -> Vec<i32> {
        (0..256 * 256)
            .map(|at: usize| ((at.wrapping_mul(2_654_435_761) >> 7) ^ (seed * 977)) as i32 & 0xFFF)
            .collect()
    };
    let [plain, packed] = ["plain", "deflated"].map(|name| {
        let dir = TempDir::new(&format!("memory-{name}"));
        for number in 0..24 {
            let mut spec = slice_spec(UID, 256, 256, noise(number), [0.0, 0.0, number as f64]);
            spec.instance_number = number as i32 + 1;
            let file = if name == "plain" {
                image_bytes(&spec)
            } else {
                let data = deflate_stored(&image_dataset_bytes(&spec));
                [file_meta(DEFLATED), pad_even(data, 0)].concat()
            };
            dir.write(&format!("IM{number:02}"), &file);
        }
        dir
    });
    let volumes = [&plain, &packed].map(|dir| scan_directory(dir.path()).unwrap().volumes);
    assert_eq!(volumes[0][0].slices, 24);
    for (plain, packed) in volumes[0][0].data.iter().zip(&volumes[1][0].data) {
        for at in 0..256 * 256 {
            assert_eq!(plain.raw_value(at), packed.raw_value(at));
        }
    }
    let healthy = |dir: &TempDir| {
        let report = check(dir.path());
        (report.verdict_code, report.summary.open_image_count)
    };
    assert_eq!(healthy(&plain), healthy(&packed));
}
