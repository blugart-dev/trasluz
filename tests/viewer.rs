//! The viewer: every slice of every series, for the person in front of this
//! computer and nobody else.

mod common;

use std::io::{ErrorKind, Write};
use std::net::{TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use common::doctor::*;
use common::viewer::*;
use common::*;
use trasluz::doctor::{DoctorOptions, Language};
use trasluz::viewer::Viewer;

/// A volume whose files are not in order, a radiograph and a cine.
fn study() -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = (0..6)
        .map(|slice| {
            let name = format!("DICOM/IM{}", (slice * 5 + 2) % 6);
            (name, image_bytes(&image("1", slice)))
        })
        .collect();
    let mut xray = image("2", 0);
    xray.modality = "DX".to_string();
    files.push(("DICOM/XR1".to_string(), without_position(&xray)));
    files.push(("DICOM/US1".to_string(), cine(4).bytes()));
    files
}

fn folder(name: &str, files: &[(String, Vec<u8>)]) -> TempDir {
    let dir = TempDir::new(name);
    for (name, bytes) in files {
        dir.write(name, bytes);
    }
    dir
}

fn files_under(root: &Path) -> Vec<(PathBuf, u64)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_under(&path));
        } else {
            let size = path.metadata().unwrap().len();
            found.push((path, size));
        }
    }
    found.sort();
    found
}

#[test]
fn every_image_can_be_seen_in_order_from_a_folder_a_disc_or_a_zip() {
    let files = study();
    let dir = folder("viewer-folder", &files);
    let disc = folder("viewer-disc", &files);
    let index = disc.write("DICOMDIR", &dicomdir_bytes(&[]));
    let packed = TempDir::new("viewer-zip");
    let entries: Vec<_> = files
        .iter()
        .map(|(name, bytes)| (name.as_str(), &bytes[..], ZipMethod::Deflate))
        .collect();
    let zip = packed.write("study.zip", &zip_bytes(&entries));
    for path in [dir.path(), &index, &zip] {
        let around = if path.is_dir() {
            path
        } else {
            path.parent().unwrap()
        };
        let before = files_under(around);
        let open = Open::new(path, Language::En);
        let series = open.series();
        let counts: Vec<_> = series.iter().map(|(_, text)| count(text)).collect();
        assert_eq!(counts, [6, 1, 4], "{series:?}");
        for slice in 0..6 {
            let picture = open.picture(1, slice);
            assert_eq!((picture.width, picture.height), (8, 6));
            let expected: Vec<u16> = (0..48).map(|p| slice as u16 * 100 + p).collect();
            assert_eq!(picture.samples, expected, "slice {slice}");
            assert_eq!((picture.slope, picture.intercept), (1.0, -1000.0));
            assert_eq!((picture.row_mm, picture.col_mm), (0.5, 0.25));
            assert!(picture.high > picture.low);
        }
        for frame in 0..4 {
            let picture = open.picture(3, frame);
            assert!(picture.color);
            assert_eq!(picture.samples[0] as usize, frame * 20);
        }
        assert_eq!(open.picture(2, 0).samples[47], 47);
        for wrong in [
            "i/1/6",
            "i/0/0",
            "i/4/0",
            "i/1",
            "i/1/",
            "i/1/0/",
            "i/1/-1",
            "i/1/+1",
            "i/1/01",
            "i/x/0",
            "i//0",
            "i/1/99999999999999999999999",
        ] {
            assert_eq!(open.get(wrong).status, 404, "{wrong}");
        }
        drop(open);
        assert_eq!(files_under(around), before, "the viewer wrote something");
    }
}

/// Damaged images are not offered, and one that is lost later is an error of
/// that image only.
#[test]
fn images_that_do_not_open_do_not_stop_the_others() {
    let dir = TempDir::new("viewer-damaged");
    for slice in 0..5 {
        let mut bytes = image_bytes(&image("1", slice));
        if slice == 3 {
            bytes.truncate(bytes.len() - 9);
        }
        dir.write(&format!("IM{slice}"), &bytes);
    }
    let open = Open::new(dir.path(), Language::En);
    assert_eq!(count(&open.series()[0].1), 4);
    assert_eq!(open.picture(1, 3).samples[0], 400);
    std::fs::remove_file(dir.path().join("IM1")).unwrap();
    assert_eq!(open.get("i/1/1").status, 500);
    assert_eq!(open.picture(1, 2).samples[0], 200);
}

/// Only slices of a scanner that say where they are have a scale to trust.
#[test]
fn only_images_with_a_reliable_scale_can_be_measured() {
    let of_type = |kind: &str| {
        let mut spec = image("1", 0);
        spec.extra_elements.clear();
        tag_study_and_identity(&mut spec, STUDY, kind, "A^B", "ID");
        spec
    };
    let modality = |modality: &str| {
        let mut spec = image("1", 0);
        spec.modality = modality.to_string();
        spec
    };
    let mut no_scale = image("1", 0);
    no_scale.spacing = [0.0, 0.0];
    let two_scales = {
        let mut other = image("1", 1);
        other.spacing = [0.7, 0.7];
        vec![image_bytes(&image("1", 0)), image_bytes(&other)]
    };
    for (name, measurable, files) in [
        ("one slice", true, vec![image_bytes(&image("1", 0))]),
        (
            "a volume",
            true,
            (0..3).map(|s| image_bytes(&image("1", s))).collect(),
        ),
        (
            "magnetic resonance",
            true,
            vec![image_bytes(&modality("MR"))],
        ),
        ("radiograph", false, vec![without_position(&modality("DX"))]),
        (
            "radiograph with position",
            false,
            vec![image_bytes(&modality("CR"))],
        ),
        ("angiography", false, vec![image_bytes(&modality("XA"))]),
        ("screenshot", false, vec![image_bytes(&modality("OT"))]),
        (
            "without position",
            false,
            vec![without_position(&image("1", 0))],
        ),
        (
            "localizer",
            false,
            vec![image_bytes(&of_type("ORIGINAL\\PRIMARY\\LOCALIZER"))],
        ),
        (
            "projection",
            false,
            vec![image_bytes(&of_type(
                "DERIVED\\SECONDARY\\PROJECTION IMAGE",
            ))],
        ),
        ("zero scale", false, vec![image_bytes(&no_scale)]),
        ("two scales", false, two_scales),
        ("ultrasound", false, vec![cine(1).bytes()]),
    ] {
        let dir = TempDir::new("viewer-measure");
        for (number, bytes) in files.iter().enumerate() {
            dir.write(&format!("IM{number}"), bytes);
        }
        let open = Open::new(dir.path(), Language::En);
        for at in 0..count(&open.series()[0].1) {
            let picture = open.picture(1, at);
            assert_eq!(picture.measurable, measurable, "{name}: {picture:?}");
        }
    }
}

#[test]
fn the_window_of_the_file_is_used_and_dark_radiographs_are_inverted() {
    let dir = TempDir::new("viewer-window");
    let mut spec = image("1", 0);
    add_text(&mut spec, (0x0028, 0x1050), "DS", "-980");
    add_text(&mut spec, (0x0028, 0x1051), "DS", "20");
    add_text(&mut spec, (0x0028, 0x0004), "CS", "MONOCHROME1");
    dir.write("IM0", &image_bytes(&spec));
    let open = Open::new(dir.path(), Language::En);
    let picture = open.picture(1, 0);
    assert_eq!((picture.low, picture.high), (-990.0, -970.0));
    assert!(picture.inverted && !picture.signed);
}

/// Larger than the page can draw: it gets one that is not, with its scale.
#[test]
fn a_huge_image_is_reduced_and_keeps_its_scale() {
    let dir = TempDir::new("viewer-huge");
    let mut spec = image("1", 0);
    (spec.rows, spec.cols) = (10, 5000);
    spec.samples = (0..50_000).map(|p| (p % 5000) / 2 * 4).collect();
    dir.write("IM0", &image_bytes(&spec));
    let open = Open::new(dir.path(), Language::En);
    let picture = open.picture(1, 0);
    assert_eq!((picture.width, picture.height), (2500, 5));
    assert_eq!((picture.row_mm, picture.col_mm), (1.0, 0.5));
    assert_eq!(picture.samples[..4], [0, 4, 8, 12]);
    assert!(picture.measurable);
}

#[test]
fn only_who_has_the_address_gets_an_answer() {
    let dir = folder("viewer-door", &study());
    let open = Open::new(dir.path(), Language::En);
    let (port, token) = (open.port, &open.token);
    assert_eq!(token.len(), 32, "128 bits");
    assert!(token.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let host = format!("127.0.0.1:{port}");
    let asked = |line: &str, headers: &str| {
        let answer = send(port, format!("{line}\r\n{headers}\r\n").as_bytes());
        assert!(!answer.head.contains(token.as_str()));
        answer
    };
    let good = format!("Host: {host}\r\n");
    let page = format!("GET /{token}/ HTTP/1.1");
    assert_eq!(asked(&page, &good).status, 200);
    assert_eq!(asked(&page, &format!("hOST:{host} \r\n")).status, 200);

    // Another page with a name that points here: its Host gives it away.
    for headers in [
        String::new(),
        format!("Host: evil.example:{port}\r\n"),
        format!("Host: localhost:{port}\r\n"),
        "Host: 127.0.0.1\r\n".to_string(),
        format!("Host: {host}.evil.example\r\n"),
        format!("Host: 127.0.0.1:0{port}\r\n"),
        format!("Host: evil.example\r\nHost: {host}\r\n"),
        format!("{good}{good}"),
        format!("X-Host: {host}\r\n"),
    ] {
        let answer = asked(&page, &headers);
        assert_eq!(answer.status, 403, "{headers}");
        assert!(answer.body.is_empty());
    }
    let almost = format!(
        "{}{}",
        &token[..31],
        if token.ends_with('0') { '1' } else { '0' }
    );
    for (line, status) in [
        ("GET / HTTP/1.1".to_string(), 404),
        ("GET /favicon.ico HTTP/1.1".to_string(), 404),
        (format!("GET /{token} HTTP/1.1"), 404),
        (format!("GET /{almost}/ HTTP/1.1"), 404),
        (format!("GET /{}/ HTTP/1.1", &token[..31]), 404),
        (format!("GET /{token}0/ HTTP/1.1"), 404),
        (format!("GET /{}/ HTTP/1.1", "0".repeat(32)), 404),
        (format!("GET //{token}/ HTTP/1.1"), 404),
        (format!("GET /{token}/?x HTTP/1.1"), 404),
        (format!("GET /{token}/../ HTTP/1.1"), 404),
        (format!("GET /{token}/DICOM/IM0 HTTP/1.1"), 404),
        (format!("GET /{token}/i/%31/0 HTTP/1.1"), 404),
        (format!("GET http://{host}/{token}/ HTTP/1.1"), 400),
        (format!("POST /{token}/close HTTP/1.1"), 405),
        (format!("OPTIONS /{token}/ HTTP/1.1"), 405),
        (format!("HEAD /{token}/ HTTP/1.1"), 405),
    ] {
        let answer = asked(&line, &good);
        assert_eq!(answer.status, status, "{line}");
        assert!(answer.body.is_empty(), "{line}");
    }
    // None of that closed it.
    assert_eq!(open.get("alive").status, 204);
}

#[test]
fn each_time_it_has_another_address() {
    let dir = folder("viewer-again", &study());
    let options = DoctorOptions::new(Language::En, false);
    let [one, two] = [(); 2].map(|()| Viewer::open(dir.path(), &options).unwrap());
    let (a, b) = (parts(one.address()), parts(two.address()));
    assert_ne!(a.0, b.0);
    assert_ne!(a.1, b.1);
}

#[test]
fn answers_may_not_be_kept_framed_or_read_by_other_pages() {
    let dir = folder("viewer-headers", &study());
    let open = Open::new(dir.path(), Language::En);
    for route in [
        "",
        "report",
        "viewer.js",
        "panel.js",
        "loader.js",
        "ruler.js",
        "measures.js",
        "roi.js",
        "planes.js",
        "link.js",
        "p/1",
        "grey.js",
        "cine.js",
        "viewer.css",
        "alive.js",
        "i/1/0",
        "nothing",
    ] {
        let head = open.get(route).head;
        for expected in [
            "Cache-Control: no-store",
            "Referrer-Policy: no-referrer",
            "X-Content-Type-Options: nosniff",
            "Cross-Origin-Resource-Policy: same-origin",
            "frame-ancestors 'none'",
            "Connection: close",
        ] {
            assert!(head.contains(expected), "{route}: {expected} in {head}");
        }
        assert!(!head.contains("Access-Control"), "{head}");
        assert!(!head.contains(&open.token), "{head}");
    }
    let head = open.get("").head;
    assert!(head.contains("default-src 'none'"), "{head}");
    assert!(!head.contains("unsafe"), "{head}");
}

/// Nobody on the network can even knock.
#[test]
fn it_listens_on_this_computer_only() {
    let dir = folder("viewer-network", &study());
    let open = Open::new(dir.path(), Language::En);
    let refused = |address: (&str, u16)| TcpStream::connect(address).is_err();
    assert!(refused(("::1", open.port)));
    // The address of this computer in its network; nothing is sent.
    let own = UdpSocket::bind("0.0.0.0:0")
        .and_then(|socket| {
            socket.connect("192.0.2.1:9")?;
            socket.local_addr()
        })
        .map(|address| address.ip().to_string());
    if let Ok(own) = own
        && !own.starts_with("127.")
    {
        assert!(refused((&own, open.port)), "{own}");
    }
}

#[test]
fn nonsense_does_not_break_it_or_keep_it_busy() {
    let dir = folder("viewer-nonsense", &study());
    let open = Open::new(dir.path(), Language::En);
    let good = format!(
        "GET /{}/alive HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n",
        open.token, open.port
    );
    for (name, request, status) in [
        ("nothing", Vec::new(), 0),
        ("no version", b"GET /\r\n\r\n".to_vec(), 400),
        ("no line", b"\r\n\r\n".to_vec(), 400),
        ("other version", b"GET / HTTP/2.0\r\n\r\n".to_vec(), 400),
        (
            "not a header",
            format!("{good}what\r\n\r\n").into_bytes(),
            400,
        ),
        (
            "folded header",
            format!("{good} more: 1\r\n\r\n").into_bytes(),
            400,
        ),
        (
            "not text",
            [good.as_bytes(), b"A: \xFF\x00\r\n\r\n"].concat(),
            400,
        ),
        (
            "with a body",
            format!("{good}Content-Length: 5\r\n\r\nhello").into_bytes(),
            400,
        ),
        (
            "in pieces",
            format!("{good}Transfer-Encoding: chunked\r\n\r\n").into_bytes(),
            400,
        ),
        (
            "too long",
            format!("{good}A: {}\r\n\r\n", "a".repeat(40_000)).into_bytes(),
            431,
        ),
        // Of another program of this computer: they share their cookies.
        (
            "many cookies",
            format!("{good}Cookie: {}\r\n\r\n", "a".repeat(9000)).into_bytes(),
            204,
        ),
    ] {
        // Closing with bytes to read may take the answer away.
        let found = {
            let mut stream = TcpStream::connect(("127.0.0.1", open.port)).unwrap();
            stream.write_all(&request).ok();
            stream.shutdown(std::net::Shutdown::Write).ok();
            let mut got = Vec::new();
            std::io::Read::read_to_end(&mut stream, &mut got).ok();
            got.get(9..12).map_or(0, |code| {
                std::str::from_utf8(code).unwrap().parse().unwrap()
            })
        };
        assert!(
            found == status || found == 0 && status == 431,
            "{name}: {found}"
        );
    }
    // Many that never finish asking do not stop who does.
    let mut silent = Vec::new();
    for _ in 0..12 {
        let mut stream = TcpStream::connect(("127.0.0.1", open.port)).unwrap();
        stream.write_all(b"GET /").unwrap();
        silent.push(stream);
    }
    let start = Instant::now();
    assert_eq!(open.get("alive").status, 204);
    assert!(start.elapsed() < Duration::from_secs(2));
}

/// Another program of this computer that does not know the secret, with more
/// connections than there is room for, cannot keep the page out.
#[test]
fn a_crowd_without_the_secret_does_not_keep_the_page_out() {
    let dir = folder("viewer-crowd", &study());
    let options = DoctorOptions::new(Language::En, false);
    let viewer = Viewer::open(dir.path(), &options).unwrap();
    let open = Open::serving(viewer.idle_after(Duration::from_millis(1500)));
    let port = open.port;
    let over = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let knock = || {
                let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
                stream.write_all(b"G").ok()?;
                stream.set_nonblocking(true).ok()?;
                Some(stream)
            };
            let mut crowd: Vec<_> = (0..40).map(|_| knock()).collect();
            // If the test fails, nobody says that it is over.
            let start = Instant::now();
            while !over.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(30) {
                for one in &mut crowd {
                    let waits = one.as_mut().is_some_and(|stream| {
                        let read = std::io::Read::read(stream, &mut [0]);
                        read.is_err_and(|error| error.kind() == ErrorKind::WouldBlock)
                    });
                    if !waits {
                        *one = knock();
                    }
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        // Longer than it takes to end without news.
        let results: Vec<_> = (0..40)
            .map(|_| {
                std::thread::sleep(Duration::from_millis(60));
                let start = Instant::now();
                // The page also asks again.
                let ask = |_| {
                    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
                    let request = format!(
                        "GET /{}/alive HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n",
                        open.token
                    );
                    stream.write_all(request.as_bytes()).ok()?;
                    let mut start = [0; 12];
                    std::io::Read::read_exact(&mut stream, &mut start).ok()?;
                    (&start == b"HTTP/1.1 204").then_some(())
                };
                let answered = (0..3).find_map(ask).is_some();
                (answered, start.elapsed())
            })
            .collect();
        over.store(true, Ordering::SeqCst);
        for (answered, elapsed) in &results {
            assert!(
                *answered && *elapsed < Duration::from_secs(2),
                "{results:?}"
            );
        }
    });
    assert_eq!(open.picture(1, 0).samples[0], 0);
}

#[test]
fn it_ends_when_it_is_closed_or_forgotten() {
    let dir = folder("viewer-end", &study());
    let options = DoctorOptions::new(Language::En, false);
    let is_open = |port: u16| TcpStream::connect(("127.0.0.1", port)).is_ok();

    let open = Open::new(dir.path(), Language::En);
    let port = open.port;
    // Even with a connection that says nothing.
    let silent = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let start = Instant::now();
    assert_eq!(open.get("close").status, 204);
    open.wait();
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(!is_open(port));
    drop(silent);

    let viewer = Viewer::open(dir.path(), &options).unwrap();
    let open = Open::serving(viewer.idle_after(Duration::from_millis(1500)));
    let port = open.port;
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(2500) {
        assert_eq!(open.get("alive").status, 204);
        std::thread::sleep(Duration::from_millis(300));
    }
    // Knocking without the address does not keep it open.
    let quiet = Instant::now();
    while is_open(port) {
        send_nothing(port);
        assert!(quiet.elapsed() < Duration::from_secs(20), "still open");
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(quiet.elapsed() > Duration::from_millis(1000));
    open.wait();
}

fn send_nothing(port: u16) {
    if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) {
        let request = format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
        let _ = stream.write_all(request.as_bytes());
    }
}

/// Tags in order, without attributes or text.
fn structure(html: &str) -> Vec<&str> {
    html.split('<')
        .skip(1)
        .map(|part| part.split([' ', '>']).next().unwrap_or(""))
        .collect()
}

#[test]
fn the_page_says_the_same_in_every_language() {
    let dir = folder("viewer-languages", &study());
    let mut pages = Vec::new();
    for (lang, caveat) in Language::ALL.into_iter().zip([
        "Not a medical device",
        "No es un dispositivo médico",
        "Ce n'est pas un dispositif médical",
        "Kein Medizinprodukt",
        "Não é um dispositivo médico",
        "Non è un dispositivo medico",
    ]) {
        let open = Open::new(dir.path(), lang);
        let page = open.page().replace("&#39;", "'");
        assert!(page.contains(&format!("<html lang=\"{}\">", lang.code())));
        assert!(page.contains(caveat), "{lang:?}: {page}");
        for absent in ["http:", "https:", "{", "SECRET", open.token.as_str()] {
            assert!(!page.contains(absent), "{lang:?}: {absent} in {page}");
        }
        pages.push(page);

        // The report is one click away, and each series back.
        let report = open.get("report").text();
        assert!(pages[0].contains("href=\"report\""));
        for number in 1..=3 {
            assert!(
                report.contains(&format!("href=\"./#{number}\"")),
                "{lang:?}"
            );
        }
        assert!(!report.contains("http:") && !report.contains(&open.token));
    }
    for page in &pages {
        assert_eq!(structure(page), structure(&pages[0]));
    }
    pages.sort();
    pages.dedup();
    assert_eq!(pages.len(), 6);
    for file in [
        "viewer.js",
        "panel.js",
        "loader.js",
        "ruler.js",
        "measures.js",
        "roi.js",
        "planes.js",
        "link.js",
        "p/1",
        "grey.js",
        "cine.js",
        "viewer.css",
        "alive.js",
    ] {
        let text = Open::new(dir.path(), Language::En).get(file).text();
        assert!(
            !text.contains("http:") && !text.contains("https:"),
            "{file}"
        );
    }
}
