use super::*;

#[test]
fn a_file_in_a_zip_takes_what_its_image_needs() {
    let _alone = alone();
    for (name, shape, opens) in SHAPES {
        let dir = TempDir::new("memory-zip");
        let mut data = Packer::for_zip();
        data.bytes(&file_meta(TS_EXPLICIT_LE));
        data.bytes(&metadata_dataset_bytes(&spec(0)));
        shape(&mut data, HUGE);
        data.bytes(&pixels(&spec(0)));
        let zip = write_zip(&dir, &[packed("IM0", data)]);
        let report = within(ENOUGH, name, || check(&zip));
        let open = report.summary.open_image_count;
        assert_eq!(open, usize::from(opens), "{name}");
    }
}

#[test]
fn the_index_of_a_zip_takes_little() {
    let _alone = alone();
    let dir = TempDir::new("memory-index");
    let index = dicomdir_bytes(&[("IM0", "IMAGE")]);
    let at = index
        .windows(4)
        .position(|bytes| bytes == tag_bytes(TAG_DIRECTORY_RECORD_SEQUENCE))
        .unwrap();
    let mut data = Packer::for_zip();
    data.bytes(&index[..at]);
    private(&mut data, HUGE);
    data.bytes(&index[at..]);
    let mut image = Packer::for_zip();
    image.bytes(&image_bytes(&spec(0)));
    let zip = write_zip(&dir, &[packed("DICOMDIR", data), packed("IM0", image)]);
    let report = within(ENOUGH, "index", || check(&zip));
    let json = serde_json::from_str(&to_json(&report).unwrap()).unwrap();
    assert_eq!(problems(&json), Vec::<String>::new());
}

/// A file read in part says the same as when it is read whole.
#[test]
fn a_zip_gives_the_same_verdict_as_a_folder() {
    let _alone = alone();
    // More than what is always read in one piece.
    let filling = 20 * MB;
    let samples: Vec<i32> = (0..256 * 256)
        .map(|at: usize| (at.wrapping_mul(2_654_435_761) >> 9) as i32 & 0xFFF | 1)
        .collect();
    let mut spec = slice_spec(UID, 256, 256, samples, [0.0; 3]);
    add_text(&mut spec, TAG_STUDY_UID, "UI", "1.2.3.911");
    add_text(&mut spec, TAG_PATIENT_NAME, "PN", "TEST^ONE");
    let explicit = |spec: &ImageSpec| Padded {
        before: [
            file_meta(spec.syntax.transfer_syntax_uid()),
            metadata_dataset_bytes(spec),
            header(PRIVATE, "OB", filling),
        ]
        .concat(),
        filling,
        after: pixels(spec),
    };
    let mut implicit = spec.clone();
    implicit.syntax = TestSyntax::Implicit;
    implicit.extra_elements = vec![
        implicit_elem(TAG_STUDY_UID, b"1.2.3.911"),
        implicit_elem(TAG_PATIENT_NAME, b"TEST^ONE"),
    ];
    let implicit_bytes = Padded {
        before: [
            file_meta(TS_IMPLICIT_LE),
            metadata_dataset_bytes(&implicit),
            tag_bytes(PRIVATE).to_vec(),
            (filling as u32).to_le_bytes().to_vec(),
        ]
        .concat(),
        filling,
        after: pixels(&implicit),
    };
    let mut rle = spec.clone();
    rle.syntax = TestSyntax::Rle;

    // A sector lost in the middle of the pixels.
    let lose = |mut file: Padded| {
        let start = file.before.len() + file.filling;
        let sector = (start + 60_000).next_multiple_of(2048) - start;
        file.after[sector..sector + 2048].fill(0);
        file
    };
    let cut = |mut file: Padded| {
        file.after.truncate(50_000);
        file
    };
    let headerless = |mut file: Padded| {
        let start = file_meta(TS_EXPLICIT_LE).len();
        let group = explicit_elem((0x0008, 0x0005), "CS", b"ISO_IR 100");
        file.before.splice(..start, group);
        file
    };
    let wrong_size = |mut file: Padded| {
        file.after.extend([7; 2000]);
        let size = (file.after.len() - 12) as u32;
        file.after[8..12].copy_from_slice(&size.to_le_bytes());
        file
    };
    let wrong_tag = |mut file: Padded| {
        file.after.splice(..0, *b"\x30\x00\x10\x00zz\x00\x00");
        file
    };
    // A sequence that says to be longer than the file.
    let wrong_length = |mut file: Padded| {
        let at = file_meta(TS_EXPLICIT_LE).len();
        let item = item_defined(&explicit_elem((0x0009, 0x1002), "LO", b"nothing "));
        let sequence = [header((0x0009, 0x1001), "SQ", 0x3033_322E), item].concat();
        file.before.splice(at..at, sequence);
        file
    };
    let wrong_item = |mut file: Padded| {
        let at = file_meta(TS_EXPLICIT_LE).len();
        let item = [tag_bytes(TAG_ITEM), 0xFFFF_FFFEu32.to_le_bytes()].concat();
        let sequence = [header((0x0009, 0x1001), "SQ", OPEN), item].concat();
        file.before.splice(at..at, sequence);
        file
    };
    let short = |mut file: Padded| {
        file.after.clear();
        file.filling -= 1000;
        file
    };
    let cases = [
        ("explicit", explicit(&spec)),
        ("implicit", implicit_bytes),
        ("rle", explicit(&rle)),
        ("lost sector", lose(explicit(&spec))),
        ("lost sector in rle", lose(explicit(&rle))),
        ("cut", cut(explicit(&spec))),
        ("cut rle", cut(explicit(&rle))),
        ("cut in the filling", short(explicit(&spec))),
        ("no header", headerless(explicit(&spec))),
        ("wrong size", wrong_size(explicit(&spec))),
        ("wrong tag", wrong_tag(explicit(&spec))),
        ("wrong length", wrong_length(explicit(&spec))),
        ("wrong item", wrong_item(explicit(&spec))),
    ];
    let mut verdicts = Vec::new();
    for (name, file) in cases {
        let mut data = Packer::for_zip();
        data.bytes(&file.before);
        data.fill(&[0], file.filling);
        data.bytes(&file.after);
        let dir = TempDir::new("memory-same");
        let zip = write_zip(&dir, &[packed("IM0", data)]);
        let folder = dir.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        let whole = [file.before, vec![0; file.filling], file.after].concat();
        std::fs::write(folder.join("IM0"), whole).unwrap();

        let from_zip = within(16 * MB, name, || check(&zip));
        let [zip, folder] = [from_zip, check(&folder)].map(|report| {
            let json: serde_json::Value = serde_json::from_str(&to_json(&report).unwrap()).unwrap();
            (
                json["verdict_code"].to_string(),
                problems(&json),
                json["studies"][0]["series"][0]["thumbnail_data_uri"].to_string(),
                json["studies"].as_array().map(Vec::len),
            )
        });
        assert_eq!(zip, folder, "{name}");
        verdicts.push((name, zip.1.join(", ")));
    }
    let of = |name| &verdicts.iter().find(|(case, _)| *case == name).unwrap().1;
    assert_eq!(of("explicit"), "");
    for damaged in ["lost sector", "cut", "cut in the filling", "wrong tag"] {
        assert!(of(damaged).contains("defect"), "{verdicts:?}");
    }
}

/// The size that a file says is not reserved: it may not have it.
#[test]
fn pixels_that_a_zip_does_not_have_are_not_reserved() {
    let _alone = alone();
    let dir = TempDir::new("memory-reserve");
    let mut data = Packer::for_zip();
    data.bytes(&file_meta(TS_EXPLICIT_LE));
    data.bytes(&explicit_elem(TAG_SERIES_UID, "UI", UID.as_bytes()));
    data.bytes(&explicit_elem(TAG_MODALITY, "CS", b"US"));
    data.bytes(&explicit_elem(TAG_NUMBER_OF_FRAMES, "IS", b"30"));
    for (tag, value) in [
        (TAG_ROWS, 8192u16),
        (TAG_COLS, 8192),
        (TAG_BITS_ALLOCATED, 16),
    ] {
        data.bytes(&explicit_elem(tag, "US", &value.to_le_bytes()));
    }
    data.bytes(&header(TAG_PIXEL_DATA, "OW", 30 * 8192 * 8192 * 2));
    data.fill(&[0], 20 * MB);
    let zip = write_zip(&dir, &[packed("IM0", data)]);
    let report = within(2 * ENOUGH, "reserve", || check(&zip));
    assert_eq!(report.summary.open_image_count, 0);
    let json = serde_json::from_str(&to_json(&report).unwrap()).unwrap();
    assert_eq!(problems(&json), ["defect truncated_files"]);
}

/// It is damaged, not too large for this program.
#[test]
fn a_file_in_a_zip_larger_than_it_says_is_damaged() {
    let _alone = alone();
    let dir = TempDir::new("memory-lie");
    let mut data = Packer::for_zip();
    data.bytes(&file_meta(TS_EXPLICIT_LE));
    data.bytes(&metadata_dataset_bytes(&spec(0)));
    private(&mut data, HUGE);
    data.bytes(&pixels(&spec(0)));
    let mut entry = packed("IM0", data);
    entry.len /= 2;
    let zip = write_zip(&dir, &[entry]);
    let report = within(ENOUGH, "lie", || check(&zip));
    let json = serde_json::from_str(&to_json(&report).unwrap()).unwrap();
    assert_eq!(problems(&json), ["defect corrupt_files"]);
}

/// Deflated twice: there is no reason to do so.
#[test]
fn a_deflated_file_that_a_zip_makes_much_smaller_is_refused() {
    let _alone = alone();
    let dir = TempDir::new("memory-twice");
    let mut data = Packer::for_zip();
    data.bytes(&file_meta(DEFLATED));
    data.fill(&[0], HUGE);
    let zip = write_zip(&dir, &[packed("IM0", data)]);
    let report = within(ENOUGH, "twice", || check(&zip));
    assert_eq!(report.summary.open_image_count, 0);
}
