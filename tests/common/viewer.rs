//! A browser as small as it can be, to talk to the viewer.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::JoinHandle;
use std::time::Duration;

use trasluz::doctor::{DoctorOptions, Language};
use trasluz::viewer::Viewer;

use super::color::ColorSpec;
use super::doctor::*;
use super::*;

pub struct Answer {
    /// 0 if the connection was closed without a word.
    pub status: u16,
    pub head: String,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn text(&self) -> String {
        String::from_utf8(self.body.clone()).expect("text in UTF-8")
    }
}

/// Sends these bytes and reads until the other side closes.
pub fn send(port: u16, request: &[u8]) -> Answer {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("the viewer listens");
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    let _ = stream.write_all(request);
    let mut got = Vec::new();
    // It may close before it has read everything.
    let _ = stream.read_to_end(&mut got);
    let end = got.windows(4).position(|four| four == b"\r\n\r\n");
    let Some(end) = end else {
        assert!(got.is_empty(), "half an answer");
        return Answer {
            status: 0,
            head: String::new(),
            body: Vec::new(),
        };
    };
    let head = String::from_utf8(got[..end].to_vec()).unwrap();
    let body = got[end + 4..].to_vec();
    let status = head[9..12].parse().unwrap();
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("Content-Length: "));
    assert_eq!(length.is_none(), status == 204, "{head}");
    let length = length.map_or(0, |length| length.parse().unwrap());
    assert_eq!(body.len(), length);
    Answer { status, head, body }
}

/// An open viewer. It is closed when this is forgotten.
pub struct Open {
    pub address: String,
    pub port: u16,
    pub token: String,
    thread: Option<JoinHandle<()>>,
}

/// The port and the secret of `http://127.0.0.1:port/secret/`.
pub fn parts(address: &str) -> (u16, String) {
    let rest = address.strip_prefix("http://127.0.0.1:").expect(address);
    let (port, rest) = rest.split_once('/').unwrap();
    let token = rest.strip_suffix('/').unwrap();
    (port.parse().unwrap(), token.to_string())
}

pub fn get(port: u16, token: &str, route: &str) -> Answer {
    let request = format!("GET /{token}/{route} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    send(port, request.as_bytes())
}

impl Open {
    pub fn new(path: &Path, lang: Language) -> Self {
        Self::serving(Viewer::open(path, &DoctorOptions::new(lang, false)).unwrap())
    }

    pub fn serving(viewer: Viewer) -> Self {
        let address = viewer.address().to_string();
        let (port, token) = parts(&address);
        Self {
            address,
            port,
            token,
            thread: Some(std::thread::spawn(move || viewer.serve())),
        }
    }

    pub fn get(&self, route: &str) -> Answer {
        get(self.port, &self.token, route)
    }

    pub fn page(&self) -> String {
        let answer = self.get("");
        assert_eq!(answer.status, 200);
        answer.text()
    }

    /// Number and attributes of each series that can be chosen.
    pub fn series(&self) -> Vec<(usize, String)> {
        self.page()
            .split("<option value=\"")
            .skip(1)
            .filter_map(|option| {
                let (value, rest) = option.split_once('"').unwrap();
                let (attributes, _) = rest.split_once("</option>").unwrap();
                // Neither speeds nor other views of a series.
                let value = value.parse().ok()?;
                let is_series = attributes.contains("data-count");
                is_series.then(|| (value, attributes.to_string()))
            })
            .collect()
    }

    pub fn picture(&self, series: usize, at: usize) -> Picture {
        let answer = self.get(&format!("i/{series}/{at}"));
        assert_eq!(answer.status, 200, "{series}/{at}");
        Picture::new(&answer.body)
    }

    pub fn wait(mut self) {
        self.thread.take().unwrap().join().unwrap();
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take()
            && !std::thread::panicking()
        {
            self.get("close");
            thread.join().unwrap();
        }
    }
}

/// Runs a script of `tests` against the viewer, and gives it back: to `wait`
/// for it, if the script closes it. Without Node it does nothing, except in
/// the CI.
pub fn run_page(open: Open, script: &str) -> Option<Open> {
    let found = Command::new("node").arg("--version").output();
    if !found.is_ok_and(|output| output.status.success()) {
        assert!(std::env::var_os("CI").is_none(), "the CI must have Node");
        eprintln!("there is no Node: the page has not been tested");
        return None;
    }
    let here = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(script);
    let output = Command::new("node")
        .arg(here)
        .arg(&open.address)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}{errors}");
    Some(open)
}

/// An attribute of an option, as the page has it.
pub fn attribute(attributes: &str, name: &str) -> Option<String> {
    let (_, rest) = attributes.split_once(&format!(" {name}=\""))?;
    let value = rest.split_once('"').unwrap().0;
    Some(value.replace("&quot;", "\"").replace("&#39;", "'"))
}

/// How many images a series says to have.
pub fn count(attributes: &str) -> usize {
    let (_, rest) = attributes.split_once("data-count=\"").unwrap();
    rest.split_once('"').unwrap().0.parse().unwrap()
}

/// The numbers before the rest.
pub const HEAD: usize = 13 * 8;

/// What the page gets of an image.
#[derive(Debug)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub color: bool,
    pub signed: bool,
    pub slope: f64,
    pub intercept: f64,
    pub inverted: bool,
    pub low: f64,
    pub high: f64,
    pub row_mm: f64,
    pub col_mm: f64,
    pub measurable: bool,
    /// In what the values are, if it is known.
    pub unit: String,
    /// Letters of the left, the right, the top and the bottom.
    pub sides: Option<[String; 4]>,
    /// Left, top, right, bottom, and height and width of a pixel in mm.
    pub regions: Vec<[f64; 6]>,
    pub reduced: bool,
    /// Whether its pixels are those of the file.
    pub areas: bool,
    /// Towards where from the origin of the scanner, and how far in mm.
    pub position: Option<(Option<String>, f64)>,
    pub thickness: Option<f64>,
    /// Of a cut across slices: how far they are from each other, where one is
    /// missing and where the scanner did not get.
    pub spacing: Option<f64>,
    pub missing: Vec<[usize; 4]>,
    pub outside: Vec<[usize; 4]>,
    pub samples: Vec<u16>,
}

impl Picture {
    pub fn new(body: &[u8]) -> Self {
        let (head, rest) = body.split_at(HEAD);
        let numbers: Vec<f64> = head
            .chunks(8)
            .map(|eight| f64::from_le_bytes(eight.try_into().unwrap()))
            .collect();
        let (more, pixels) = rest.split_at(numbers[12] as usize);
        assert!(more.len().is_multiple_of(8));
        let more: serde_json::Value = serde_json::from_slice(more).unwrap();
        let color = numbers[2] == 3.0;
        let samples: Vec<u16> = if color {
            pixels.iter().map(|byte| u16::from(*byte)).collect()
        } else {
            pixels
                .chunks(2)
                .map(|two| u16::from_le_bytes([two[0], two[1]]))
                .collect()
        };
        let picture = Self {
            width: numbers[0] as usize,
            height: numbers[1] as usize,
            color,
            signed: numbers[3] == 1.0,
            slope: numbers[4],
            intercept: numbers[5],
            inverted: numbers[6] == 1.0,
            low: numbers[7],
            high: numbers[8],
            row_mm: numbers[9],
            col_mm: numbers[10],
            measurable: numbers[11] == 1.0,
            unit: more["unit"].as_str().unwrap().to_string(),
            sides: serde_json::from_value(more["sides"].clone()).unwrap(),
            regions: serde_json::from_value(more["regions"].clone()).unwrap_or_default(),
            reduced: more["reduced"] == true,
            areas: more["areas"] == true,
            position: serde_json::from_value(more["position"].clone()).unwrap(),
            thickness: more["thickness"].as_f64(),
            spacing: more["spacing"].as_f64(),
            missing: serde_json::from_value(more["missing"].clone()).unwrap_or_default(),
            outside: serde_json::from_value(more["outside"].clone()).unwrap_or_default(),
            samples,
        };
        let channels = if color { 3 } else { 1 };
        let expected = picture.width * picture.height * channels;
        assert_eq!(picture.samples.len(), expected);
        picture
    }
}

pub const STUDY: &str = "1.2.3.950";

pub fn image(series: &str, slice: usize) -> ImageSpec {
    let pixels = (0..48).map(|p| slice as i32 * 100 + p).collect();
    let mut spec = ImageSpec::new(&format!("{STUDY}.{series}"), 6, 8, pixels);
    spec.spacing = [0.5, 0.25];
    spec.intercept = -1000.0;
    spec.ipp = [0.0, 0.0, slice as f64];
    spec.instance_number = slice as i32 + 1;
    tag_study_and_identity(&mut spec, STUDY, "ORIGINAL\\PRIMARY", "SECRET^NAME", "ID");
    spec
}

pub fn without_position(spec: &ImageSpec) -> Vec<u8> {
    let removed = [TAG_IPP, TAG_IOP, TAG_PIXEL_SPACING].map(|tag| (tag, Vec::new()));
    image_bytes_with_tag_replacements(spec, &removed)
}

pub fn cine(frames: usize) -> ColorSpec {
    let pixels = (0..frames)
        .flat_map(|frame| (0..12).map(move |byte| (frame * 20 + byte) as u8))
        .collect();
    let mut spec = ColorSpec::new(2, 2, pixels);
    spec.frames = frames;
    spec
}
