//! What is tried with the spoilt files, from the smallest part of the program to the
//! largest one. Any answer is good, also that it cannot be done: a `panic`, not.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};
use trasluz::dicom::parse_dicom_with_memory_limit;
use trasluz::doctor::{DoctorOptions, Language, diagnose_path, render_html_report, to_json};
use trasluz::viewer::Viewer;
use trasluz::volume::scan_directory;

use crate::chance::Chance;
use crate::change::{a_file, a_frame, a_zip, an_element, anywhere, times};
use crate::common::doctor::*;
use crate::common::facts::{USUAL, dosed};
use crate::common::gunzip::gunzip;
use crate::common::pack::Packer;
use crate::common::viewer::{image, parts};
use crate::common::*;
use crate::counting::MB;
use crate::seeds::{DEFLATED, Seeds};
use crate::work;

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

/// The slices of a series.
fn a_series(chance: &mut Chance, count: usize) -> Vec<Vec<u8>> {
    let kind = chance.below(6);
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
        image_bytes(&spec)
    };
    (0..count).map(slice).collect()
}

/// The same thing wrong in all the slices, or something in one or two of them. Now and
/// then, with other files next to them.
fn some_files(chance: &mut Chance, seeds: &Seeds) -> Files {
    let count = 3 + chance.below(5);
    let mut slices = a_series(chance, count);
    let other = chance.pick(&seeds.files).bytes.clone();
    if chance.one_in(2) {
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
    for at in 0..chance.below(3) {
        let mut bytes = chance.pick(&seeds.all()).bytes.clone();
        if chance.one_in(2) {
            a_file(chance, &mut bytes, &other);
        }
        files.push((format!("more/M{at}"), bytes));
    }
    files
}

fn numbered((at, bytes): (usize, Vec<u8>)) -> (String, Vec<u8>) {
    (format!("IMAGES/I{at}"), bytes)
}

fn write(folder: &Path, files: &Files) {
    for (name, bytes) in files.iter().filter(|(name, _)| !name.starts_with('#')) {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, bytes).expect("a file");
    }
}

fn a_folder(chance: &mut Chance, seeds: &Seeds) -> Files {
    some_files(chance, seeds)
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
        let ball = ["--voxel", "3,3,1", "--radius", "1.5", "--percent", "41"];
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
        false => some_files(chance, seeds),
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

/// A number of an address, or what is not one.
fn a_part(chance: &mut Chance) -> String {
    const ODD: [&str; 24] = [
        "",
        "-1",
        "+1",
        "00000000000000000001",
        "18446744073709551615",
        "18446744073709551616",
        "4294967296",
        "1-sag",
        "1-cor",
        "1-tra",
        "1-all",
        "2-sag",
        "0-sag",
        "nan",
        "inf",
        "1e9",
        "1e-9",
        "0.0001",
        "-0",
        "999999999999.5",
        "%31",
        "..",
        "all",
        "41p",
    ];
    match chance.below(3) {
        0 => chance.pick(&ODD).to_string(),
        1 => chance.below(3).to_string(),
        _ => (chance.below(80) as f64 / 8.0 - 1.0).to_string(),
    }
}

/// Files, and what is asked of the viewer with `{token}` and `{host}` for it to fill in.
fn some_requests(chance: &mut Chance, seeds: &Seeds) -> Files {
    let mut files = match chance.one_in(3) {
        true => a_series(chance, 5)
            .into_iter()
            .enumerate()
            .map(numbered)
            .collect(),
        false => some_files(chance, seeds),
    };
    for at in 0..30 {
        let kind = *chance.pick(&["i", "f", "p", "v", "v", "report", "alive", "rest", "x"]);
        let count = match kind {
            "i" => 2,
            "f" => 3,
            "p" => 1,
            "v" => 6,
            _ => chance.below(2),
        };
        let mut route = vec![kind.to_string()];
        route.extend((0..count).map(|_| a_part(chance)));
        let route = route.join("/");
        let mut request = format!("GET /{{token}}/{route} HTTP/1.1\r\nHost: {{host}}\r\n\r\n");
        if chance.one_in(12) {
            let long = "x".repeat(1 + chance.below(70_000));
            request.insert_str(request.len() - 2, &format!("Cookie: {long}\r\n"));
        }
        let mut request = request.into_bytes();
        if chance.one_in(3) {
            for _ in 0..times(chance) {
                anywhere(chance, &mut request, b"HTTP/1.1\r\n\r\n GET / Host: \0");
            }
        }
        files.push((format!("#request-{at:02}"), request));
    }
    files
}

/// Asks, says that there is no more and reads all of the answer.
fn ask(port: u16, request: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("the viewer listens");
    let _ = stream.write_all(request);
    let _ = stream.shutdown(Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let mut answer = Vec::new();
    // It may close before it has read everything.
    if let Err(error) = stream.read_to_end(&mut answer) {
        let is_late = matches!(
            error.kind(),
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
        );
        assert!(!is_late, "the viewer does not answer");
    }
    answer
}

fn ask_viewer(folder: &Path, files: &Files) {
    write(folder, files);
    let options = DoctorOptions::new(Language::En, false);
    let Ok(viewer) = Viewer::open(folder, &options) else {
        return;
    };
    let (port, token) = parts(viewer.address());
    let get = |route: &str| {
        let head = format!("GET /{token}/{route} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
        ask(port, head.as_bytes())
    };
    std::thread::scope(|scope| {
        let serving = scope.spawn(|| viewer.serve());
        // All that the page would ask for, for a few series.
        assert!(get("").starts_with(b"HTTP/1.1 200"));
        for series in 1..=3 {
            for route in ["", "-sag", "-cor", "-tra"] {
                get(&format!("p/{series}{route}"));
                get(&format!("i/{series}{route}/1"));
            }
            for route in [
                format!("i/{series}-all/0"),
                format!("f/{series}/1/1"),
                format!("v/{series}/1/1/2/1.5/41p"),
                format!("v/{series}/1/1/2/900/all"),
            ] {
                get(&route);
            }
        }
        for (_, request) in files.iter().filter(|(name, _)| name.starts_with('#')) {
            let filled = replaced(request, b"{token}", token.as_bytes());
            let host = format!("127.0.0.1:{port}");
            ask(port, &replaced(&filled, b"{host}", host.as_bytes()));
        }
        assert!(get("alive").starts_with(b"HTTP/1.1 204"), "still there");
        get("close");
        serving.join().expect("it ends well");
    });
}

fn replaced(text: &[u8], mark: &[u8], with: &[u8]) -> Vec<u8> {
    match text.windows(mark.len()).position(|part| part == mark) {
        Some(at) => [&text[..at], with, &text[at + mark.len()..]].concat(),
        None => text.to_vec(),
    }
}

/// Something that is not what a tool waits for.
fn odd(chance: &mut Chance) -> Value {
    match chance.below(14) {
        0 => Value::Null,
        1 => json!(true),
        2 => json!(-1),
        3 => json!(u64::MAX),
        4 => json!(i64::MIN),
        5 => json!(1e308),
        6 => json!(0.5),
        7 => json!(4_294_967_296_u64),
        8 => json!(""),
        9 => json!("../.."),
        10 => json!([[], {}, null]),
        11 => json!({ "x": -5, "y": 1e300 }),
        12 => json!("9".repeat(1 + chance.below(3000))),
        _ => json!(chance.below(12)),
    }
}

/// A call with sense, whose series is `{uid}` until it is known.
fn a_call(chance: &mut Chance) -> Value {
    let planes = ["axial", "coronal", "sagittal"];
    let plane = *chance.pick(&planes);
    let at = |chance: &mut Chance| chance.below(9);
    let (name, more) = match chance.below(11) {
        0 => ("list_series", json!({"recursive": true, "detail": true})),
        1 => ("list_studies", json!({"limit": 3, "offset": 0})),
        2 => (
            "doctor",
            json!({"include_html": true, "include_thumbnails": true}),
        ),
        3 => (
            "render_slice",
            json!({"plane": plane, "index": at(chance), "detail": true}),
        ),
        4 => (
            "render_slice",
            json!({"plane": plane, "index": 1, "max_size": 64, "zoom": 2,
                "crop": {"x": 1, "y": 1, "width": at(chance), "height": 3},
                "window": {"center": 40, "width": 400}}),
        ),
        5 => ("render_mip", json!({"plane": plane, "window": "bone"})),
        6 => ("probe_voxel", json!({"x": at(chance), "y": 1, "z": 1})),
        7 => (
            "region_statistics",
            json!({"slice": 1, "shape": "circle", "center_x": 3, "center_y": 3, "radius": at(chance)}),
        ),
        8 => (
            "volume_extrema",
            json!({"box": [0, 0, 0, at(chance), 5, 3]}),
        ),
        9 => (
            "line_profile",
            json!({"start": [0, 0, 0], "end": [at(chance), 5, 3], "samples": 20}),
        ),
        _ => (
            "pet_volume",
            json!({"x": 3, "y": 3, "z": at(chance), "radius_mm": 1.5, "threshold_percent": 41}),
        ),
    };
    let mut arguments = more;
    if chance.one_in(8) {
        arguments["directory"] = odd(chance);
    }
    if !matches!(name, "list_series" | "list_studies" | "doctor") {
        arguments["series_uid"] = json!("{uid}");
        arguments["directory"] = json!("IMAGES");
    }
    if chance.one_in(2) {
        let names: Vec<String> = arguments
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect();
        let name = chance.pick(&names).clone();
        arguments[name] = odd(chance);
    }
    json!({"name": name, "arguments": arguments})
}

fn some_messages(chance: &mut Chance, seeds: &Seeds) -> Files {
    let mut files = some_files(chance, seeds);
    for at in 0..40 {
        let mut message = json!({
            "jsonrpc": "2.0", "id": at, "method": "tools/call", "params": a_call(chance),
        });
        if chance.one_in(10) {
            let names = ["jsonrpc", "id", "method", "params"];
            message[*chance.pick(&names)] = odd(chance);
        }
        let mut bytes = message.to_string().into_bytes();
        if chance.one_in(5) {
            for _ in 0..times(chance) {
                anywhere(chance, &mut bytes, b"[{\"a\":[[[[\\u0000\\ud800\"}],,1e999");
            }
        }
        if chance.one_in(40) {
            bytes = b"[".repeat(1 + chance.below(200_000));
        }
        // One line each.
        bytes.retain(|byte| *byte != b'\n');
        files.push((format!("#message-{at:02}"), bytes));
    }
    files
}

/// The server, in a program of its own that counts its memory.
fn ask_server(folder: &Path, files: &Files) {
    write(folder, files);
    let mut child = Command::new(std::env::current_exe().expect("this program"))
        .args(work::WORKER)
        .env(work::ORDER, "serve")
        .env(work::PLACE, folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("a server");
    let mut input = child.stdin.take().expect("its input");
    let output = child.stdout.take().expect("its output");
    let mut errors = child.stderr.take().expect("its errors");
    let said = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = errors.read_to_end(&mut text);
        String::from_utf8_lossy(&text).into_owned()
    });
    // It says some lines of its own before those of the server.
    let mut lines = BufReader::new(output)
        .split(b'\n')
        .map_while(Result::ok)
        .filter_map(|line| {
            let at = line.iter().position(|&byte| byte == b'{')?;
            serde_json::from_slice::<Value>(&line[at..]).ok()
        });
    let mut send = |message: &[u8]| {
        let _ = input
            .write_all(message)
            .and_then(|()| input.write_all(b"\n"));
        let _ = input.flush();
    };
    send(br#"{"jsonrpc":"2.0","id":"first","method":"ping"}"#);
    send(br#"{"jsonrpc":"2.0","id":"hello","method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"hostile","version":"1"}}}"#);
    send(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    send(br#"{"jsonrpc":"2.0","id":"list","method":"tools/call","params":{"name":"list_series","arguments":{"directory":"IMAGES"}}}"#);
    let mut answer_to = |id: &str| lines.by_ref().find(|one| one["id"] == id);
    let list = answer_to("list").unwrap_or_default();
    let text = list["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("{}");
    let series: Value = serde_json::from_str(text).unwrap_or_default();
    let uid = series["series"][0]["uid"].as_str().unwrap_or("1.2.3");
    let uid = json!(uid).to_string();
    for (at, (_, message)) in files
        .iter()
        .filter(|(name, _)| name.starts_with('#'))
        .enumerate()
    {
        send(&replaced(message, b"\"{uid}\"", uid.as_bytes()));
        let last = format!("after {at}");
        send(
            json!({"jsonrpc": "2.0", "id": last, "method": "ping"})
                .to_string()
                .as_bytes(),
        );
        // Whatever it was, the next one has its answer.
        if answer_to(&last).is_none() {
            break;
        }
    }
    drop(input);
    let status = child.wait().expect("it ends");
    let said = said.join().expect("what it said");
    assert!(status.success(), "the server ended with {status}: {said}");
}
