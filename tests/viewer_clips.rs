//! Clips: which files are one, how fast they go and how the page plays them.

mod common;

use common::color::{ColorSpec, Stored, picture};
use common::doctor::*;
use common::viewer::*;
use common::*;
use serde_json::{Value, json};
use trasluz::doctor::Language;

const RECOMMENDED: Tag = (0x0008, 0x2144);
const CINE_RATE: Tag = (0x0018, 0x0040);
const FRAME_TIME: Tag = (0x0018, 0x1063);
const FRAME_TIMES: Tag = (0x0018, 0x1065);

/// The clips that the page is told of, in a series.
fn clips(attributes: &str) -> Value {
    let list = attribute(attributes, "data-clips").unwrap_or("[]".to_string());
    serde_json::from_str(&list).unwrap()
}

fn clips_of(name: &str, bytes: &[u8]) -> Value {
    let dir = TempDir::new("clips");
    dir.write("IM0", bytes);
    let open = Open::new(dir.path(), Language::En);
    let series = open.series();
    assert_eq!(series.len(), 1, "{name}");
    clips(&series[0].1)
}

/// A radiograph in movement, without a position.
fn grey(modality: &str, frames: usize, extra: &[(Tag, &str, &str)]) -> Vec<u8> {
    let mut spec = image("1", 0);
    spec.modality = modality.to_string();
    spec.number_of_frames = Some(frames as u32);
    spec.samples = (0..frames as i32 * 48).map(|p| p * 37 % 3000).collect();
    for (tag, vr, text) in extra {
        add_text(&mut spec, *tag, vr, text);
    }
    without_position(&spec)
}

#[test]
fn a_clip_goes_as_fast_as_its_file_says() {
    let with = |elements: &[(Tag, &str, &str)]| {
        let mut spec = cine(4);
        let elements = elements.iter();
        spec.extra
            .extend(elements.map(|(tag, vr, text)| explicit_elem(*tag, vr, text.as_bytes())));
        spec.bytes()
    };
    let (is, ds) = ("IS", "DS");
    for (elements, expected) in [
        (&[(FRAME_TIME, ds, "40")][..], Some(25.0)),
        (&[(FRAME_TIME, ds, "33.333")], Some(1000.0 / 33.333)),
        (&[(CINE_RATE, is, "50")], Some(50.0)),
        // The first of the times is not that of any image.
        (&[(FRAME_TIMES, ds, "0\\50\\150\\100")], Some(10.0)),
        // How fast to show it comes before how fast it was taken.
        (
            &[
                (RECOMMENDED, is, "15"),
                (CINE_RATE, is, "30"),
                (FRAME_TIME, ds, "20"),
            ],
            Some(15.0),
        ),
        (&[(CINE_RATE, is, "30"), (FRAME_TIME, ds, "20")], Some(30.0)),
        // Nonsense is as if it were not there.
        (&[(CINE_RATE, is, "0"), (FRAME_TIME, ds, "50")], Some(20.0)),
        (&[(FRAME_TIME, ds, "0")], None),
        (&[(FRAME_TIME, ds, "-40")], None),
        (&[(FRAME_TIME, ds, "0.00001")], None),
        (&[(FRAME_TIME, ds, "1e300")], None),
        (&[(FRAME_TIME, ds, "inf")], None),
        (&[(FRAME_TIME, ds, "quick")], None),
        (&[(FRAME_TIME, ds, "")], None),
        (&[(FRAME_TIMES, ds, "0")], None),
        (&[], None),
    ] {
        let found = clips_of("rate", &with(elements));
        let [clip] = &found.as_array().unwrap()[..] else {
            panic!("{elements:?}: {found}");
        };
        assert_eq!((&clip[0], &clip[1]), (&json!(0), &json!(4)), "{elements:?}");
        let rate = clip[2].as_f64().unwrap();
        let text = clip[3].as_str().unwrap();
        // A speed that is not the file's is not passed off as such.
        let says_so = text.contains("does not say");
        assert_eq!(says_so, expected.is_none(), "{elements:?}: {text}");
        let wanted = expected.unwrap_or(20.0);
        assert!((rate - wanted).abs() < 1e-9, "{elements:?}: {rate}");
        assert!(
            text.contains(&format!(" {}", wanted.round())),
            "{elements:?}: {text}"
        );
    }
}

/// Many images in one file are not always one after another in time: they may
/// be slices, or the angles of a gamma camera.
#[test]
fn only_what_moves_is_a_clip() {
    let time = (FRAME_TIME, "DS", "100");
    for (name, bytes, expected) in [
        ("angiography", grey("XA", 5, &[]), 1),
        ("angiography, timed", grey("XA", 5, &[time]), 1),
        ("gamma camera", grey("NM", 5, &[]), 0),
        ("gamma camera, timed", grey("NM", 5, &[time]), 1),
        ("one image", grey("XA", 1, &[time]), 0),
        ("ultrasound", cine(3).bytes(), 1),
        ("ultrasound, one image", cine(1).bytes(), 0),
        ("slice", image_bytes(&image("1", 0)), 0),
    ] {
        let found = clips_of(name, &bytes);
        assert_eq!(found.as_array().unwrap().len(), expected, "{name}: {found}");
    }
}

/// Clips and single images are mixed in one series, each with its speed.
fn exam() -> TempDir {
    let dir = TempDir::new("clips-exam");
    let add = |number: i32, frames: usize, time: Option<&str>| {
        let mut spec = cine(frames);
        spec.number = number;
        // Each one with its own pixels.
        if let Stored::Native(pixels) = &mut spec.stored {
            let own = |byte: &mut u8| *byte = byte.wrapping_add(number as u8 * 5);
            pixels.iter_mut().for_each(own);
        }
        let time = time.map(|time| explicit_elem(FRAME_TIME, "DS", time.as_bytes()));
        spec.extra.extend(time);
        dir.write(&format!("US{number}"), &spec.bytes());
    };
    add(1, 12, Some("40"));
    add(2, 1, None);
    add(3, 5, None);
    let rate = (CINE_RATE, "IS", "10");
    dir.write("XA", &grey("XA", 8, &[rate]));
    for slice in 0..5 {
        let mut spec = image("9", slice);
        spec.modality = "MR".to_string();
        dir.write(&format!("MR{slice}"), &image_bytes(&spec));
    }
    dir
}

#[test]
fn a_series_says_which_of_its_images_are_clips() {
    let dir = exam();
    let open = Open::new(dir.path(), Language::Es);
    let mut found: Vec<(usize, Value)> = open
        .series()
        .iter()
        .map(|(_, attributes)| (count(attributes), clips(attributes)))
        .collect();
    found.sort_by_key(|(count, _)| *count);
    let told = |clips: &Value| -> Vec<(Value, Value, Value)> {
        let clips = clips.as_array().unwrap().iter();
        clips
            .map(|clip| (clip[0].clone(), clip[1].clone(), clip[2].clone()))
            .collect()
    };
    let counts: Vec<usize> = found.iter().map(|(count, _)| *count).collect();
    assert_eq!(counts, [5, 8, 18]);
    assert_eq!(told(&found[0].1), []);
    assert_eq!(told(&found[1].1), [(json!(0), json!(8), json!(10.0))]);
    let two = [
        (json!(0), json!(12), json!(25.0)),
        (json!(13), json!(5), json!(20.0)),
    ];
    assert_eq!(told(&found[2].1), two);
}

/// In every language, and "one by one" is not said of what moves.
#[test]
fn the_report_says_that_there_are_clips() {
    let dir = exam();
    for (lang, words) in [
        ("en", "2 video clips"),
        ("es", "2 vídeos"),
        ("fr", "2 vidéos"),
        ("de", "2 Videos"),
        ("pt", "2 vídeos"),
        ("it", "2 video"),
    ] {
        let json = doctor_with(dir.path(), &["--lang", lang]);
        let studies = json["studies"].as_array().unwrap().iter();
        let reasons: Vec<String> = studies
            .flat_map(|study| study["series"].as_array().unwrap())
            .map(|series| series["usable_reason"].as_str().unwrap().to_string())
            .collect();
        let told = reasons.iter().filter(|reason| reason.contains(words));
        assert_eq!(told.count(), 1, "{lang}: {reasons:?}");
    }
}

#[test]
fn the_page_plays_them() {
    let dir = exam();
    let open = run_page(Open::new(dir.path(), Language::Es), "viewer_clips.mjs");
    if let Some(open) = open {
        open.wait();
    }
}

/// One that is damaged in the middle is still one clip, without that image.
#[test]
fn a_damaged_frame_does_not_break_a_clip() {
    let frame = |seed: usize| {
        let pixels = picture(16, 16, seed);
        let plane = |channel: usize| -> Vec<u8> {
            let bytes = pixels.iter().skip(channel);
            packbits_encode(&bytes.step_by(3).copied().collect::<Vec<u8>>())
        };
        rle_frame_with_encoded_segments(&[plane(0), plane(1), plane(2)])
    };
    let mut frames: Vec<Vec<u8>> = (0..5).map(frame).collect();
    frames[2].truncate(300);
    let spec = ColorSpec::encapsulated(16, 16, TS_RLE_LOSSLESS, frames);
    let dir = TempDir::new("clips-damaged");
    dir.write("IM0", &spec.bytes());
    let open = Open::new(dir.path(), Language::En);
    let attributes = &open.series()[0].1;
    let found = clips(attributes);
    assert_eq!((&found[0][0], &found[0][1]), (&json!(0), &json!(4)));
    // And where it was is marked.
    let gaps = attribute(attributes, "data-gaps").unwrap();
    assert!(
        gaps.starts_with("[[2,\"Between images 2 and 3: 1 image does not open.\"]"),
        "{gaps}"
    );
}
