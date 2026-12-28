//! What is asked of the viewer and of the MCP server, with sense or without it.

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};
use trasluz::doctor::{DoctorOptions, Language};
use trasluz::viewer::Viewer;

use crate::chance::Chance;
use crate::change::{anywhere, times};
use crate::common::viewer::parts;
use crate::seeds::Seeds;
use crate::targets::{Files, some_files, write};
use crate::work;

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

/// Nearly always one with sense, or with something in it that has none.
fn a_route(chance: &mut Chance) -> String {
    let kind = *chance.pick(&["i", "f", "p", "v", "v", "report", "alive", "rest", "x"]);
    let mut series = || {
        let cut = *chance.pick(&["", "", "", "-sag", "-cor", "-tra", "-all"]);
        format!("{}{cut}", 1 + chance.below(3))
    };
    let mut parts = match kind {
        "i" => vec![series(), "1".to_string()],
        "f" => vec!["1".to_string(), series(), "1".to_string()],
        "p" => vec![series()],
        "v" => ["1", "1", "1.5", "4", "0.7", "41p"]
            .map(String::from)
            .to_vec(),
        _ => Vec::new(),
    };
    for part in &mut parts {
        if chance.one_in(4) {
            *part = a_part(chance);
        }
    }
    parts.insert(0, kind.to_string());
    parts.join("/")
}

/// All that the page would ask for, for a few series.
pub fn of_the_page() -> Vec<String> {
    let mut all = Vec::new();
    for series in 1..=3 {
        for cut in ["", "-sag", "-cor", "-tra"] {
            all.push(format!("p/{series}{cut}"));
            all.push(format!("i/{series}{cut}/1"));
        }
        for under in ["1", "2", "3", "1-cor", "2-cor"] {
            all.push(format!("f/{series}/{under}/1"));
        }
        all.push(format!("i/{series}-all/0"));
        all.push(format!("v/{series}/1/1.5/4/0.7/41p"));
        all.push(format!("v/{series}/1/1/2/900/all"));
    }
    all
}

/// Files, and what is asked of the viewer with `{token}` and `{host}` for it to fill in.
pub fn some_requests(chance: &mut Chance, seeds: &Seeds) -> Files {
    let mut files = some_files(chance, seeds, 5);
    for at in 0..30 {
        let route = a_route(chance);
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
    let mut stream = loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(stream) => break stream,
            // So many have been asked that the system has no ports left for a while.
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::AddrInUse | ErrorKind::AddrNotAvailable
                ) =>
            {
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(error) => panic!("the viewer does not listen: {error}"),
        }
    };
    let _ = stream.write_all(request);
    let _ = stream.shutdown(Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let mut answer = Vec::new();
    // It may close before it has read everything.
    if let Err(error) = stream.read_to_end(&mut answer) {
        let is_late = matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock);
        assert!(!is_late, "the viewer does not answer");
    }
    answer
}

pub fn ask_viewer(folder: &Path, files: &Files) {
    write(folder, files);
    let requests: Vec<&[u8]> = asked(files).collect();
    let _ = answers_of_the_viewer(folder, &requests);
}

/// To the page first, and then to these requests. None if it does not open.
pub fn answers_of_the_viewer(folder: &Path, requests: &[&[u8]]) -> Option<Vec<Vec<u8>>> {
    let options = DoctorOptions::new(Language::En, false);
    let viewer = Viewer::open(folder, &options).ok()?;
    let (port, token) = parts(viewer.address());
    let get = |route: &str| {
        let head = format!("GET /{token}/{route} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
        ask(port, head.as_bytes())
    };
    std::thread::scope(|scope| {
        let serving = scope.spawn(|| viewer.serve());
        assert!(get("").starts_with(b"HTTP/1.1 200"));
        let mut answers: Vec<Vec<u8>> = of_the_page().iter().map(|route| get(route)).collect();
        for request in requests {
            let filled = replaced(request, b"{token}", token.as_bytes());
            let host = format!("127.0.0.1:{port}");
            answers.push(ask(port, &replaced(&filled, b"{host}", host.as_bytes())));
        }
        assert!(get("alive").starts_with(b"HTTP/1.1 204"), "still there");
        get("close");
        serving.join().expect("it ends well");
        Some(answers)
    })
}

/// What is asked, that is not of the folder.
fn asked(files: &Files) -> impl Iterator<Item = &[u8]> {
    let questions = files.iter().filter(|(name, _)| name.starts_with('#'));
    questions.map(|(_, bytes)| &bytes[..])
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
pub fn a_call(chance: &mut Chance) -> Value {
    let planes = ["axial", "coronal", "sagittal"];
    let plane = *chance.pick(&planes);
    let at = |chance: &mut Chance| chance.below(9);
    let windows = [
        json!("bone"),
        json!("0,1000"),
        json!("0,1e-320"),
        json!("-1e308,1e308"),
        json!({"center": 40, "width": 400}),
        json!({"center": 1e308, "width": 1e-300}),
        Value::Null,
    ];
    let window = chance.pick(&windows);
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
                "window": window}),
        ),
        5 => ("render_mip", json!({"plane": plane, "window": window})),
        6 => ("probe_voxel", json!({"x": at(chance), "y": 1, "z": 1})),
        7 => (
            "region_statistics",
            json!({"slice": 1, "shape": "circle", "center_x": 3, "center_y": 3, "radius": chance.below(4)}),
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
            json!({"x": 4, "y": 3, "z": chance.below(5), "radius_mm": 0.7, "threshold_percent": 41}),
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

pub fn some_messages(chance: &mut Chance, seeds: &Seeds) -> Files {
    let mut files = some_files(chance, seeds, 6);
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

pub fn ask_server(folder: &Path, files: &Files) {
    write(folder, files);
    let messages: Vec<&[u8]> = asked(files).collect();
    let _ = answers_of_the_server(folder, &messages);
}

/// What the server says to each message, if it says something. It is a program of its
/// own, that counts its memory.
pub fn answers_of_the_server(folder: &Path, messages: &[&[u8]]) -> Vec<Option<Value>> {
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
    let list = lines.by_ref().find(|one| one["id"] == "list");
    let list = list.unwrap_or_default();
    let text = list["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("{}");
    let series: Value = serde_json::from_str(text).unwrap_or_default();
    let uid = series["series"][0]["uid"].as_str().unwrap_or("1.2.3");
    let uid = json!(uid).to_string();
    let mut answers = Vec::new();
    for (at, message) in messages.iter().enumerate() {
        send(&replaced(message, b"\"{uid}\"", uid.as_bytes()));
        let last = format!("after {at}");
        let ping = json!({"jsonrpc": "2.0", "id": last, "method": "ping"});
        send(ping.to_string().as_bytes());
        // Whatever it was, the next one has its answer.
        let mut said = None;
        let is_there = loop {
            match lines.next() {
                Some(one) if one["id"] == last => break true,
                Some(one) => said = Some(one),
                None => break false,
            }
        };
        answers.push(said);
        if !is_there {
            break;
        }
    }
    drop(input);
    let status = child.wait().expect("it ends");
    let said = said.join().expect("what it said");
    assert!(status.success(), "the server ended with {status}: {said}");
    answers
}
