//! What is tried with the spoilt files, from the smallest part of the program to the
//! largest one. Any answer is good, also that it cannot be done: a `panic`, not.

use std::ffi::OsString;
use std::path::Path;

use trasluz::dicom::parse_dicom_with_memory_limit;
use trasluz::doctor::{DoctorOptions, Language, diagnose_path, render_html_report, to_json};
use trasluz::volume::scan_directory;

use crate::asking::{ask_server, ask_viewer, some_messages, some_requests};
use crate::chance::Chance;
use crate::change::{a_file, a_frame, a_size, a_zip, an_element, anywhere, times};
use crate::common::doctor::*;
use crate::common::facts::{USUAL, dosed};
use crate::common::gunzip::gunzip;
use crate::common::pack::Packer;
use crate::common::viewer::image;
use crate::common::*;
use crate::counting::MB;
use crate::seeds::{DEFLATED, Seeds};

/// Their names and what they have. Those that are not of the folder start with `#`.
pub type Files = Vec<(String, Vec<u8>)>;

pub struct Target {
    pub name: &'static str,
    /// Of memory in a case, over that of the files.
    pub most: usize,
    /// How many cases have to be tried always, without a long run.
    pub few: u64,
    pub make: fn(&mut Chance, &Seeds) -> Files,
    /// The folder is empty, and it is emptied after it.
    pub run: fn(&Path, &Files),
}

/// The memory that the program may take to decode, of all its limits the one that
/// can be set.
pub const DECODING_MB: usize = 64;

pub const ALL: [Target; 8] = [
    Target {
        name: "headers",
        most: 3 * DECODING_MB * MB,
        few: 6000,
        make: a_header,
        run: parse,
    },
    Target {
        name: "codecs",
        most: 3 * DECODING_MB * MB,
        few: 6000,
        make: a_codec,
        run: parse,
    },
    Target {
        name: "deflated",
        most: 3 * DECODING_MB * MB,
        few: 3000,
        make: a_deflated,
        run: parse,
    },
    Target {
        name: "folder",
        most: 4 * DECODING_MB * MB,
        few: 60,
        make: a_folder,
        run: check_folder,
    },
    Target {
        name: "disc",
        most: 4 * DECODING_MB * MB,
        few: 150,
        make: a_disc,
        run: check_disc,
    },
    Target {
        name: "zip",
        most: 4 * DECODING_MB * MB,
        few: 150,
        make: an_archive,
        run: check_archive,
    },
    Target {
        name: "viewer",
        most: 4 * DECODING_MB * MB,
        few: 40,
        make: some_requests,
        run: ask_viewer,
    },
    Target {
        name: "mcp",
        most: 4 * DECODING_MB * MB,
        few: 30,
        make: some_messages,
        run: ask_server,
    },
];

/// One that goes wrong in all the ways that can be waited for in a test, to know that
/// they are seen.
pub const WRONG: Target = Target {
    name: "wrong",
    most: 10 * MB,
    few: 12,
    make: |chance, _| vec![(String::new(), chance.next().to_le_bytes().to_vec())],
    run: go_wrong,
};

fn go_wrong(folder: &Path, _: &Files) {
    let now = std::fs::read(folder.with_file_name("now")).expect("its number");
    match now[0] {
        2 => panic!("on purpose"),
        4 => {
            let thread = std::thread::Builder::new().spawn(|| panic!("in a thread"));
            let _ = thread.expect("a thread").join();
        }
        5 => assert_ne!(deeper(1), 0),
        7 => drop(std::hint::black_box(vec![1_u8; 20 * MB])),
        8 => {
            let all: Vec<Vec<u8>> = (0..).map(|_| vec![1_u8; 50 * MB]).take(100).collect();
            std::hint::black_box(all);
        }
        9 => std::process::exit(0),
        _ => {}
    }
}

fn deeper(level: u64) -> u64 {
    let room = std::hint::black_box([level; 64]);
    match level {
        u64::MAX => 0,
        _ => deeper(level + 1) + room[(level % 64) as usize],
    }
}

pub fn named(name: &str) -> &'static Target {
    let all = const { &ALL }.iter().chain([const { &WRONG }]);
    let found = { all }.find(|one| one.name == name);
    found.unwrap_or_else(|| panic!("no target is called {name}"))
}

fn a_header(chance: &mut Chance, seeds: &Seeds) -> Files {
    let all = seeds.all();
    let (seed, other) = (*chance.pick(&all), *chance.pick(&all));
    let mut bytes = seed.bytes.clone();
    a_file(chance, &mut bytes, &other.bytes);
    vec![(seed.name.clone(), bytes)]
}

fn a_codec(chance: &mut Chance, seeds: &Seeds) -> Files {
    let made = &seeds.files[seeds.compressed.clone()];
    let seed = match !seeds.public.is_empty() && chance.one_in(8) {
        true => chance.pick(&seeds.public),
        false => chance.pick(made),
    };
    let other = chance.pick(made);
    let mut bytes = seed.bytes.clone();
    if chance.one_in(8) {
        a_size(chance, &mut bytes);
        if chance.one_in(2) {
            return vec![(seed.name.clone(), bytes)];
        }
    }
    for _ in 0..times(chance).min(4) {
        a_frame(chance, &mut bytes, &other.bytes);
    }
    vec![(seed.name.clone(), bytes)]
}

/// A data set that is wrong and then compressed as it should be: it is read by a parser
/// of its own, that a broken stream would not get to. Now and then it is very large.
fn a_deflated(chance: &mut Chance, seeds: &Seeds) -> Files {
    let head = file_meta(TS_EXPLICIT_LE);
    let plain: Vec<(&str, &[u8])> = seeds.files[..seeds.compressed.start]
        .iter()
        .filter_map(|one| Some((one.name.as_str(), one.bytes.strip_prefix(&head[..])?)))
        .collect();
    let (name, data) = *chance.pick(&plain);
    let mut data = data.to_vec();
    for _ in 0..times(chance) {
        match chance.one_in(4) {
            true => anywhere(chance, &mut data, seeds.files[0].bytes.as_slice()),
            false => an_element(chance, &mut data),
        }
    }
    let mut stream = match chance.below(12) {
        0..4 => deflate_stored(&data),
        4 => {
            let at = chance.below(data.len() + 1);
            let end = (at + 1 + chance.below(300)).min(data.len());
            let mut packer = Packer::new();
            packer.bytes(&data[..at]);
            if at < end {
                packer.fill(&data[at..end], 1 << (10 + chance.below(17)));
            }
            packer.bytes(&data[at..]);
            packer.finish()
        }
        _ => {
            let mut packer = Packer::new();
            packer.bytes(&data);
            packer.finish()
        }
    };
    if chance.one_in(6) {
        anywhere(chance, &mut stream, &data);
    }
    vec![(name.to_string(), [file_meta(DEFLATED), stream].concat())]
}

fn parse(_: &Path, files: &Files) {
    for (_, bytes) in files {
        let Ok(image) = parse_dicom_with_memory_limit(bytes, DECODING_MB * MB) else {
            continue;
        };
        // What it says that there is, is there.
        let channels = if image.is_color() { 3 } else { 1 };
        for frame in &image.frames {
            assert_eq!(frame.samples.len(), image.rows * image.cols * channels);
        }
    }
}

/// The slices of a series. With 8 or more it can be cut in other directions, and a PET
/// measured.
fn a_series(chance: &mut Chance, count: usize) -> Vec<Vec<u8>> {
    let kind = chance.below(6);
    of_a_series(kind, count)
}

pub fn of_a_series(kind: usize, count: usize) -> Vec<Vec<u8>> {
    let slice = |at: usize| {
        let mut spec = image("1", at);
        match kind {
            0 | 1 => dosed(&mut spec, at, &USUAL),
            2 => spec.syntax = TestSyntax::Rle,
            // From a scanner that leans, and with one missing.
            3 => spec.ipp[1] = 0.3 * at as f64,
            4 => spec.ipp[2] += if at > 2 { 1.0 } else { 0.0 },
            _ => {}
        }
        extra_text(&mut spec, TAG_REFERENCE, "UI", REFERENCE);
        image_bytes(&spec)
    };
    (0..count).map(slice).collect()
}

const TAG_REFERENCE: Tag = (0x0020, 0x0052);
const REFERENCE: &str = "1.2.3.950.99";

/// A CT of the same place, for a PET to go over it.
pub fn under(at: usize) -> Vec<u8> {
    let mut spec = image("9", at);
    extra_text(&mut spec, TAG_REFERENCE, "UI", REFERENCE);
    image_bytes(&spec)
}

/// The same thing wrong in all the slices, something in one or two of them, or nothing,
/// `good` times of 8, so that what is asked of them is done. Now and then, with other
/// files next to them.
pub fn some_files(chance: &mut Chance, seeds: &Seeds, good: usize) -> Files {
    let count = 3 + chance.below(5) + 5 * chance.below(2);
    let mut slices = a_series(chance, count);
    let other = chance.pick(&seeds.files).bytes.clone();
    if chance.below(8) < good {
        // What is wrong is asked, or is next to them.
    } else if chance.one_in(2) {
        let again = chance.next();
        for slice in &mut slices {
            let mut same = Chance::of(again, "all", 0);
            for _ in 0..1 + same.below(2) {
                an_element(&mut same, slice);
            }
        }
    } else {
        for _ in 0..1 + chance.below(2) {
            let slice = chance.below(count);
            a_file(chance, &mut slices[slice], &other);
        }
    }
    let mut files: Files = slices.into_iter().enumerate().map(numbered).collect();
    if chance.one_in(3) {
        files.extend((0..count).map(|at| (format!("CT/I{at}"), under(at))));
    }
    for at in 0..chance.below(3) {
        let mut bytes = chance.pick(&seeds.all()).bytes.clone();
        if chance.one_in(2) {
            a_file(chance, &mut bytes, &other);
        }
        files.push((format!("more/M{at}"), bytes));
    }
    files
}

pub fn numbered((at, bytes): (usize, Vec<u8>)) -> (String, Vec<u8>) {
    (format!("IMAGES/I{at}"), bytes)
}

pub fn write(folder: &Path, files: &Files) {
    for (name, bytes) in files.iter().filter(|(name, _)| !name.starts_with('#')) {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, bytes).expect("a file");
    }
}

fn a_folder(chance: &mut Chance, seeds: &Seeds) -> Files {
    some_files(chance, seeds, 2)
}

fn check(path: &Path) {
    for previews in [true, false] {
        let mut options = DoctorOptions::new(Language::En, previews);
        options.show_thumbnails = previews;
        if let Ok(report) = diagnose_path(path, &options) {
            to_json(&report).expect("a report in JSON");
            assert!(render_html_report(&report).len() > 1000);
        }
    }
}

fn command(words: &[&str]) -> bool {
    let words: Vec<OsString> = words.iter().map(OsString::from).collect();
    trasluz::cli::run(&words).is_ok()
}

/// The check and every command that reads a folder.
fn check_folder(folder: &Path, files: &Files) {
    let [study, out] = ["study", "out"].map(|name| folder.join(name));
    write(&study, files);
    check(&study);
    std::fs::create_dir_all(&out).expect("a folder");
    let images = study.join("IMAGES");
    let [images_text, out_text] = [&images, &out].map(|path| path.to_str().expect("a path"));
    command(&["series", study.to_str().expect("a path")]);
    for tilt in ["resample", "matrix"] {
        let mut words = vec!["nifti", images_text, "--all", "--out", out_text, "--force"];
        words.extend(["--tilt", tilt]);
        command(&words);
    }
    // What was compressed is what it says.
    for entry in std::fs::read_dir(&out).expect("a folder").flatten() {
        let saved = gunzip(&std::fs::read(entry.path()).expect("a file"));
        assert!(saved.len() >= 352, "{:?}", entry.path());
    }
    let Ok(scan) = scan_directory(&images) else {
        return;
    };
    let picture = out.join("picture.png");
    let picture = picture.to_str().expect("a path");
    for volume in scan.volumes.iter().take(2) {
        let uid = volume.series_uid.as_str();
        let of = ["--series", uid];
        for plane in ["axial", "coronal", "sagittal"] {
            let how = ["--plane", plane, "--window", "40,400", "--out", picture];
            command(&[&["mip", images_text][..], &of, &how].concat());
            command(&[&["slice", images_text][..], &of, &["--index", "1"], &how].concat());
        }
        command(&[&["probe", images_text][..], &of, &["--voxel", "1,1,1"]].concat());
        let ball = ["--voxel", "4,3,1", "--radius", "0.7", "--percent", "41"];
        command(&[&["pet-volume", images_text][..], &of, &ball].concat());
    }
    for (name, _) in files {
        command(&["tags", study.join(name).to_str().expect("a path")]);
    }
}

/// A disc whose index is wrong, or does not go with its files.
fn a_disc(chance: &mut Chance, seeds: &Seeds) -> Files {
    let count = 2 + chance.below(4);
    let mut files: Files = a_series(chance, count)
        .into_iter()
        .enumerate()
        .map(numbered)
        .collect();
    let mut names: Vec<String> = (0..count + chance.below(2))
        .map(|at| format!("IMAGES\\I{at}"))
        .collect();
    if chance.one_in(3) {
        let wrong = [
            "..\\..\\X",
            "\\",
            "C:\\X",
            "IMAGES",
            "",
            "CON",
            "IMAGES\\I0\\",
        ];
        names.push(chance.pick(&wrong).to_string());
    }
    let kinds = ["IMAGE", "PATIENT", "STUDY", "SERIES", "PRIVATE"];
    let records: Vec<(&str, &str)> = names
        .iter()
        .map(|name| match chance.one_in(4) {
            true => (name.as_str(), *chance.pick(&kinds)),
            false => (name.as_str(), "IMAGE"),
        })
        .collect();
    let mut index = dicomdir_bytes(&records);
    let other = chance.pick(&seeds.files);
    for _ in 0..times(chance) {
        match chance.one_in(3) {
            true => anywhere(chance, &mut index, &other.bytes),
            false => an_element(chance, &mut index),
        }
    }
    files.push(("DICOMDIR".to_string(), index));
    files
}

fn check_disc(folder: &Path, files: &Files) {
    write(folder, files);
    check(folder);
    command(&["tags", folder.join("DICOMDIR").to_str().expect("a path")]);
}

fn an_archive(chance: &mut Chance, seeds: &Seeds) -> Files {
    let mut files = match chance.one_in(2) {
        true => a_disc(chance, seeds),
        false => some_files(chance, seeds, 2),
    };
    if chance.one_in(4) {
        let inside: Vec<PackedEntry> = files.drain(..2).map(|one| packed(chance, one)).collect();
        files.push(("inside.zip".to_string(), zip_packed(&inside)));
    }
    let entries: Vec<PackedEntry> = files.into_iter().map(|one| packed(chance, one)).collect();
    let mut bytes = match chance.one_in(3) {
        true => zip_wide(&entries),
        false => zip_packed(&entries),
    };
    let other = chance.pick(&seeds.files);
    if !chance.one_in(4) {
        for _ in 0..times(chance) {
            a_zip(chance, &mut bytes, &other.bytes);
        }
    }
    vec![("copy.zip".to_string(), bytes)]
}

/// As it is or compressed, and what is compressed may be wrong.
fn packed(chance: &mut Chance, (name, data): (String, Vec<u8>)) -> PackedEntry {
    let mut packer = Packer::for_zip();
    packer.bytes(&data);
    let crc = packer.crc32();
    let (method, mut payload) = match chance.below(3) {
        0 => (0, data.clone()),
        1 => (8, deflate_stored(&data)),
        _ => (8, packer.finish()),
    };
    if method == 8 && chance.one_in(4) {
        anywhere(chance, &mut payload, &data);
    }
    PackedEntry {
        name,
        method,
        payload,
        crc,
        len: data.len(),
    }
}

fn check_archive(folder: &Path, files: &Files) {
    write(folder, files);
    check(&folder.join(&files[0].0));
}
