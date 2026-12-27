//! Many files at once, not deflated or not even readable, take little memory.

mod common;
#[path = "common/counting.rs"]
mod counting;

use std::path::Path;
use std::time::{Duration, Instant};

use common::doctor::*;
use common::pack::Packer;
use common::*;
use counting::{MB, alone, asked_for, within};
use trasluz::doctor::{DoctorOptions, DoctorReport, Language, diagnose_path};

fn check(path: &Path) -> DoctorReport {
    diagnose_path(path, &DoctorOptions::new(Language::En, false)).expect("a report")
}

/// As it is, not compressed.
fn packed(name: &str, data: &[u8]) -> PackedEntry {
    let mut packer = Packer::for_zip();
    packer.bytes(data);
    PackedEntry {
        name: name.to_string(),
        method: 0,
        crc: packer.crc32(),
        len: packer.len,
        payload: data.to_vec(),
    }
}

const PER_FRAME_GROUPS: Tag = (0x5200, 0x9230);
const OPEN: u32 = 0xFFFF_FFFF;

/// 65,534 frames of one pixel, each with this group.
fn many_frames(number: usize, group: Option<&[u8]>) -> Vec<u8> {
    let mut data = file_meta(TS_EXPLICIT_LE);
    let uid = format!("1.2.3.920.{number}");
    data.extend(explicit_elem(TAG_MODALITY, "CS", b"US"));
    data.extend(explicit_elem(TAG_SERIES_UID, "UI", uid.as_bytes()));
    data.extend(explicit_elem(TAG_SAMPLES_PER_PIXEL, "US", &[3, 0]));
    data.extend(explicit_elem((0x0028, 0x0004), "CS", b"RGB"));
    data.extend(explicit_elem(TAG_NUMBER_OF_FRAMES, "IS", b"65534"));
    data.extend(explicit_elem(TAG_ROWS, "US", &[1, 0]));
    data.extend(explicit_elem(TAG_COLS, "US", &[1, 0]));
    data.extend(explicit_elem(TAG_BITS_ALLOCATED, "US", &[8, 0]));
    if let Some(group) = group {
        data.extend(tag_bytes(PER_FRAME_GROUPS));
        data.extend(b"SQ\0\0");
        data.extend(OPEN.to_le_bytes());
        data.extend(item_defined(group).repeat(65_534));
        data.extend(tag_bytes(TAG_SEQ_DELIM));
        data.extend([0; 4]);
    }
    data.extend(explicit_elem(TAG_PIXEL_DATA, "OW", &[1; 65_534 * 3]));
    data
}

#[test]
fn plain_files_of_many_frames_wait_for_each_other() {
    // How many of them meet depends on the moment: up to 465 MB have been seen.
    // If none waited for another, it would be over 700.
    const MOST: usize = 560 * MB;
    let _alone = alone();
    // Not a double: a warning for each frame.
    let warned = explicit_elem((0x0018, 0x9087), "US", &[]);
    for (name, group) in [
        ("empty groups", Some(&[][..])),
        ("no groups", None),
        ("warnings", Some(&warned[..])),
    ] {
        let dir = TempDir::new("many-frames");
        let files: Vec<Vec<u8>> = (0..10).map(|number| many_frames(number, group)).collect();
        for (number, file) in files.iter().enumerate() {
            dir.write(&format!("IM{number:02}"), file);
        }
        let entries: Vec<PackedEntry> = files
            .iter()
            .enumerate()
            .map(|(number, file)| packed(&format!("IM{number:02}"), file))
            .collect();
        drop(files);
        let elsewhere = TempDir::new("many-frames-zip");
        let zip = elsewhere.path().join("study.zip");
        std::fs::write(&zip, zip_packed(&entries)).unwrap();
        drop(entries);

        let args = ["series", dir.path().to_str().unwrap()].map(Into::into);
        within(MOST, &format!("series, {name}"), || {
            trasluz::cli::run(&args).unwrap()
        });
        within(MOST, &format!("folder, {name}"), || check(dir.path()));
        let report = within(MOST, &format!("zip, {name}"), || check(&zip));
        // Some are over the limit, and are said to be.
        let summary = &report.summary;
        assert!(summary.image_file_count > 0, "{name}: {:?}", report.issues);
        assert_eq!(
            summary.image_file_count % 65_534,
            10 - summary.open_image_count / 65_534
        );
        assert!(summary.open_image_count >= 65_534, "{name}");
    }
}

/// What a file says once for all its frames is not copied into each of them.
#[test]
fn a_long_list_for_all_the_frames_is_kept_once() {
    let _alone = alone();
    let list = explicit_elem((0x0020, 0x9157), "UL", &[1; 4000]);
    let groups = sequence_explicit((0x0020, 0x9111), &[item_defined(&list)], true);
    let shared = sequence_explicit((0x5200, 0x9229), &[item_defined(&groups)], true);
    for (name, said) in [("shared", &shared), ("top level", &list)] {
        let dir = TempDir::new("many-frames-list");
        let meta = file_meta(TS_EXPLICIT_LE).len();
        for number in 0..4 {
            let mut file = many_frames(number, Some(&[]));
            file.splice(meta..meta, said.iter().copied());
            dir.write(&format!("IM{number}"), &file);
        }
        let report = within(420 * MB, name, || check(dir.path()));
        assert!(report.summary.open_image_count >= 65_534, "{name}");
    }
}

/// Says who it is, in texts as long as they may be, and is cut.
fn broken_file(number: usize, study: &str) -> Vec<u8> {
    let long = |letter: &str| format!("{number:06}{}", letter.repeat(1018)).into_bytes();
    let mut data = file_meta(TS_EXPLICIT_LE);
    let mut put = |tag, vr, value: &[u8]| data.extend(explicit_elem(tag, vr, value));
    put(TAG_IMAGE_TYPE, "CS", &b"AB\\".repeat(256));
    put((0x0008, 0x0050), "SH", &long("A"));
    put(TAG_MODALITY, "CS", b"CT");
    put(TAG_PATIENT_NAME, "PN", &long("N"));
    put(TAG_PATIENT_ID, "LO", &long("I"));
    put((0x0010, 0x0030), "DA", &long("1"));
    put(TAG_STUDY_UID, "UI", study.as_bytes());
    put(TAG_SERIES_UID, "UI", format!("1.2.3.{number}").as_bytes());
    put((0x0020, 0x0013), "IS", (number + 1).to_string().as_bytes());
    data.extend(tag_bytes(TAG_PIXEL_DATA));
    data.extend(b"OW\0\0");
    data.extend(512u32.to_le_bytes());
    data.extend([1; 9]);
    data
}

#[test]
fn thousands_of_broken_files_take_little_memory_and_time() {
    let _alone = alone();
    const FILES: usize = 12_000;
    for (name, several) in [("one study", false), ("many studies", true)] {
        let entries: Vec<PackedEntry> = (0..FILES)
            .map(|number| {
                let study = if several { number } else { 0 };
                let data = broken_file(number, &format!("1.2.4.{study}"));
                packed(&format!("IM{number}"), &data)
            })
            .collect();
        let dir = TempDir::new("many-broken");
        let zip = dir.path().join("study.zip");
        std::fs::write(&zip, zip_packed(&entries)).unwrap();
        drop(entries);
        let start = Instant::now();
        let report = within(200 * MB, name, || check(&zip));
        let took = start.elapsed();
        assert!(took < Duration::from_secs(30), "{name}: {took:?}");
        assert_eq!(report.summary.image_file_count, FILES, "{name}");
        assert_eq!(report.summary.open_image_count, 0);
    }
}

/// One deflated file of 2,400 frames, a stack at this many moments.
fn stacks_in_one_file(stacks: usize) -> Vec<u8> {
    const FRAMES: usize = 2400;
    let sequence = |tag, inner: Vec<u8>| sequence_explicit(tag, &[item_defined(&inner)], true);
    let text = |tag, vr, text: String| explicit_elem(tag, vr, text.as_bytes());
    let mut data = [
        text((0x0008, 0x0016), "UI", "1.2.840.10008.5.1.4.1.1.4.1".into()),
        text(TAG_MODALITY, "CS", "MR".into()),
        text(TAG_STUDY_UID, "UI", "1.2.3.930".into()),
        text(TAG_SERIES_UID, "UI", "1.2.3.931".into()),
        explicit_elem(TAG_SAMPLES_PER_PIXEL, "US", &[1, 0]),
        text(TAG_NUMBER_OF_FRAMES, "IS", FRAMES.to_string()),
        explicit_elem(TAG_ROWS, "US", &[8, 0]),
        explicit_elem(TAG_COLS, "US", &[8, 0]),
        explicit_elem(TAG_BITS_ALLOCATED, "US", &[16, 0]),
    ]
    .concat();
    let direction = text((0x0020, 0x0037), "DS", "1\\0\\0\\0\\1\\0".into());
    let spacing = text((0x0028, 0x0030), "DS", "1\\1".into());
    let shared = [
        sequence((0x0020, 0x9116), direction),
        sequence((0x0028, 0x9110), spacing),
    ];
    data.extend(sequence((0x5200, 0x9229), shared.concat()));
    let groups: Vec<Vec<u8>> = (0..FRAMES)
        .map(|frame| {
            let stack = frame * stacks / FRAMES;
            let (stack, slice) = ((stack + 1) as u32, frame % (FRAMES / stacks));
            let number = slice as u32 + 1;
            let content = [
                text((0x0020, 0x9056), "SH", "1".into()),
                explicit_elem((0x0020, 0x9057), "UL", &number.to_le_bytes()),
                explicit_elem((0x0020, 0x9128), "UL", &stack.to_le_bytes()),
            ];
            let position = text((0x0020, 0x0032), "DS", format!("0\\0\\{slice}"));
            let groups = [
                sequence((0x0020, 0x9111), content.concat()),
                sequence((0x0020, 0x9113), position),
            ];
            item_defined(&groups.concat())
        })
        .collect();
    data.extend(sequence_explicit(PER_FRAME_GROUPS, &groups, true));
    let pixels: Vec<u8> = (0..FRAMES * 64)
        .flat_map(|at| ((at * 7919 % 4000) as u16).to_le_bytes())
        .collect();
    data.extend(explicit_elem(TAG_PIXEL_DATA, "OW", &pixels));
    let packed = pad_even(deflate_stored(&data), 0);
    [file_meta("1.2.840.10008.1.2.1.99"), packed].concat()
}

/// The previews of all the series of a file are made in one go.
#[test]
fn a_file_is_not_read_again_for_each_of_its_series() {
    let _alone = alone();
    let [few, many] = [2, 60].map(|stacks| {
        let dir = TempDir::new("many-stacks");
        dir.write("IM0", &stacks_in_one_file(stacks));
        let (bytes, report) = asked_for(|| check(dir.path()));
        let series = &report.studies[0].series;
        assert_eq!(series.len(), stacks);
        assert!(series.iter().all(|one| one.thumbnail_data_uri.is_some()));
        bytes
    });
    assert!(many < 2 * few, "{few} and {many} bytes");
}
