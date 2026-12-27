//! Two series side by side: which ones may be, how they go together, and where
//! one goes through the other. Run by Node with a small imitation of a browser.
//! Without Node those tests do nothing, except in the CI.

mod common;

use common::doctor::*;
use common::facts::*;
use common::viewer::*;
use common::*;
use serde_json::{Value, json};
use trasluz::doctor::Language;

const TAG_REFERENCE: Tag = (0x0020, 0x0052);
const REFERENCE: &str = "1.2.3.77.1";
const OTHER_REFERENCE: &str = "1.2.3.77.2";
const LYING: [f64; 6] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
const UPRIGHT: [f64; 6] = [1.0, 0.0, 0.0, 0.0, 0.0, -1.0];

/// A stack of 40 by 50 pixels.
struct Stack {
    name: &'static str,
    iop: [f64; 6],
    reference: &'static str,
    modality: &'static str,
    spacing: [f64; 2],
    slices: usize,
    corner: fn(f64) -> [f64; 3],
}

const STACKS: [Stack; 9] = [
    Stack {
        name: "Axial",
        iop: LYING,
        reference: REFERENCE,
        modality: "CT",
        spacing: [0.8, 0.5],
        slices: 12,
        corner: |at| [-10.0, -15.0, at * 3.0],
    },
    Stack {
        name: "Fino",
        iop: LYING,
        reference: REFERENCE,
        modality: "CT",
        spacing: [0.8, 0.5],
        slices: 30,
        corner: |at| [-10.0, -15.0, 10.0 + at],
    },
    Stack {
        name: "Coronal",
        iop: UPRIGHT,
        reference: REFERENCE,
        modality: "CT",
        spacing: [0.8, 0.5],
        slices: 10,
        corner: |at| [-12.0, at * 4.0 - 20.0, 40.0],
    },
    Stack {
        name: "Otro",
        iop: LYING,
        reference: OTHER_REFERENCE,
        modality: "CT",
        spacing: [0.8, 0.5],
        slices: 15,
        corner: |at| [-10.0, -15.0, 100.0 + at * 2.0],
    },
    Stack {
        name: "Sin referencia",
        iop: LYING,
        reference: "",
        modality: "CT",
        spacing: [0.8, 0.5],
        slices: 15,
        corner: |at| [-10.0, -15.0, 50.0 + at * 2.0],
    },
    // Seen from the other end.
    Stack {
        name: "Al reves",
        iop: [1.0, 0.0, 0.0, 0.0, -1.0, 0.0],
        reference: OTHER_REFERENCE,
        modality: "CT",
        spacing: [0.8, 0.5],
        slices: 15,
        corner: |at| [-10.0, 15.0, 200.0 + at * 2.0],
    },
    // Twice as wide, and not around the same point.
    Stack {
        name: "Campo",
        iop: LYING,
        reference: REFERENCE,
        modality: "CT",
        spacing: [1.6, 1.0],
        slices: 12,
        corner: |at| [-20.0, -35.0, at * 3.0],
    },
    Stack {
        name: "Doble",
        iop: LYING,
        reference: OTHER_REFERENCE,
        modality: "CT",
        spacing: [1.6, 1.0],
        slices: 15,
        corner: |at| [-30.0, -30.0, 100.0 + at * 2.0],
    },
    Stack {
        name: "Resonancia",
        iop: LYING,
        reference: REFERENCE,
        modality: "MR",
        spacing: [0.8, 0.5],
        slices: 12,
        corner: |at| [-10.0, -15.0, at * 3.0],
    },
];

fn slice(number: usize, stack: &Stack, at: usize) -> ImageSpec {
    let mut spec = image(&number.to_string(), at);
    (spec.rows, spec.cols) = (40, 50);
    spec.spacing = stack.spacing;
    spec.modality = stack.modality.to_string();
    spec.samples = (0..2000).map(|p| (p * 7 + at as i32 * 90) % 1500).collect();
    spec.iop = stack.iop;
    spec.ipp = (stack.corner)(at as f64);
    if !stack.reference.is_empty() {
        extra_text(&mut spec, TAG_REFERENCE, "UI", stack.reference);
    }
    extra_text(&mut spec, TAG_SERIES_DESCRIPTION, "LO", stack.name);
    spec
}

fn one_person() -> TempDir {
    let dir = TempDir::new("viewer-pairs");
    for (number, stack) in (1..).zip(&STACKS) {
        for at in 0..stack.slices {
            let bytes = image_bytes(&slice(number, stack, at));
            dir.write(&format!("S{number}-{at:02}"), &bytes);
        }
    }
    let mut eco = ultrasound(40, 50, &[region([0, 0, 49, 39], 1, 3, [0.02, 0.02])]);
    eco.series.push_str("90");
    eco.frames = 3;
    eco.stored = common::color::Stored::Native(vec![90; 3 * 40 * 50 * 3]);
    let text = explicit_elem(TAG_SERIES_DESCRIPTION, "LO", b"Eco ");
    eco.extra.insert(0, text);
    // Of the study and the person of the rest.
    let same = [
        explicit_elem(TAG_STUDY_UID, "UI", &pad_even(STUDY.into(), 0)),
        explicit_elem(TAG_PATIENT_NAME, "PN", b"SECRET^NAME "),
        explicit_elem(TAG_PATIENT_ID, "LO", b"ID"),
    ];
    let bytes = same
        .iter()
        .fold(eco.bytes(), |bytes, one| replaced(&bytes, one));
    dir.write("US", &bytes);
    dir
}

/// With this element instead of the one with its tag.
fn replaced(bytes: &[u8], element: &[u8]) -> Vec<u8> {
    let tag = &element[..6];
    let at = bytes.windows(6).position(|six| six == tag).unwrap();
    let length = u16::from_le_bytes([bytes[at + 6], bytes[at + 7]]) as usize;
    [&bytes[..at], element, &bytes[at + 8 + length..]].concat()
}

#[test]
fn two_series_of_one_person_go_together() {
    let dir = one_person();
    run_page(Open::new(dir.path(), Language::Es), "viewer_pairs.mjs");
}

/// Description, study, and whose each of its images says to be: name and number.
type Claim = (&'static str, &'static str, &'static [[&'static str; 2]]);

#[test]
fn two_people_are_never_compared_in_silence() {
    const ANA: [&str; 2] = ["GARCIA LOPEZ^ANA", "ID-A"];
    const LUIS: [&str; 2] = ["PEREZ^LUIS", "ID-B"];
    let claims: [Claim; 9] = [
        ("Ana uno", "1.2.3.60", &[ANA]),
        ("Ana dos", "1.2.3.60", &[ANA]),
        ("Ana otra", "1.2.3.61", &[ANA]),
        ("Luis", "1.2.3.62", &[LUIS]),
        // The same name without a number.
        ("Duda", "1.2.3.63", &[["GARCIA LOPEZ^ANA", ""]]),
        ("Nadie", "1.2.3.64", &[["", ""]]),
        ("Mezcla", "1.2.3.65", &[ANA, LUIS]),
        ("Escrita", "1.2.3.66", &[ANA]),
        ("Escrita mal", "1.2.3.66", &[["GARCIA^A", "ID-A"]]),
    ];
    let dir = TempDir::new("viewer-people");
    for (number, (name, study, people)) in (1..).zip(claims) {
        for at in 0..6 {
            let mut spec = slice(number, &STACKS[0], at);
            spec.series_uid = format!("{study}.{number}");
            spec.extra_elements.clear();
            let [who, id] = people[at % people.len()];
            // Without the day of birth: with the same one, another name alone is
            // a doubt.
            add_text(&mut spec, TAG_STUDY_UID, "UI", study);
            add_text(&mut spec, TAG_PATIENT_NAME, "PN", who);
            add_text(&mut spec, TAG_PATIENT_ID, "LO", id);
            extra_text(&mut spec, TAG_REFERENCE, "UI", REFERENCE);
            extra_text(&mut spec, TAG_SERIES_DESCRIPTION, "LO", name);
            dir.write(&format!("P{number}-{at}"), &image_bytes(&spec));
        }
    }
    let open = Open::new(dir.path(), Language::Es);
    // They would be known by them.
    let page = open.page();
    for private in ["GARCIA", "PEREZ", "ID-A", "ID-B", "1.2.3.6", REFERENCE] {
        assert!(!page.contains(private), "{private}");
    }
    run_page(open, "viewer_people.mjs");
}

fn planes(open: &Open, series: usize) -> Value {
    let answer = open.get(&format!("p/{series}"));
    assert_eq!(answer.status, 200);
    serde_json::from_slice(&answer.body).unwrap()
}

/// What the page is told of the place of each image: a corner, how far its rows
/// and its columns go, and with which others it may be compared.
#[test]
fn the_page_knows_where_each_image_is() {
    let dir = one_person();
    let open = Open::new(dir.path(), Language::En);
    let of = |name: &str| {
        let (series, _) = open
            .series()
            .into_iter()
            .find(|(_, attributes)| attributes.contains(&format!("data-about=\"{name}\"")))
            .expect(name);
        planes(&open, series)
    };
    let (axial, fine, coronal) = (of("Axial"), of("Fino"), of("Coronal"));
    assert_eq!(axial.as_array().unwrap().len(), 12);
    let first = axial.as_array().unwrap().iter();
    let first = first.min_by(|a, b| a[2].as_f64().unwrap().total_cmp(&b[2].as_f64().unwrap()));
    // Half a pixel before the middle of the first one.
    let numbers = |plane: &Value| -> Vec<f64> {
        let list = plane.as_array().unwrap()[..9].iter();
        list.map(|one| one.as_f64().unwrap()).collect()
    };
    let expected = [-10.25, -15.4, 0.0, 25.0, 0.0, 0.0, 0.0, 32.0, 0.0];
    for (got, expected) in numbers(first.unwrap()).iter().zip(expected) {
        assert!((got - expected).abs() < 1e-9, "{axial}");
    }
    for (got, expected) in numbers(&coronal[0])[2..]
        .iter()
        .zip([40.4, 25.0, 0.0, 0.0, 0.0, 0.0, -32.0])
    {
        assert!((got - expected).abs() < 1e-9, "{coronal}");
    }
    // Which point they are told from, and not its name.
    let reference = |planes: &Value| planes[0][9].clone();
    assert_eq!(reference(&axial), reference(&fine));
    assert_eq!(reference(&axial), reference(&coronal));
    assert_eq!(reference(&of("Otro")), reference(&of("Al reves")));
    assert_ne!(reference(&axial), reference(&of("Otro")));
    assert_eq!(reference(&of("Sin referencia")), Value::Null);
    assert!(!axial.to_string().contains("1.2.3"));
    assert_eq!(of("Eco"), json!([null, null, null]));
    for wrong in ["p/0", "p/99", "p/", "p/1/0", "p/01", "p/1-all"] {
        assert_eq!(open.get(wrong).status, 404, "{wrong}");
    }
}

/// The same name of the point in two studies is not taken for the same point:
/// the person got up in between.
#[test]
fn a_reference_is_of_one_study() {
    let dir = TempDir::new("viewer-two-studies");
    for (number, study) in [(1, "1.2.3.71"), (2, "1.2.3.72")] {
        for at in 0..6 {
            let mut spec = slice(number, &STACKS[0], at);
            spec.series_uid = format!("{study}.1");
            spec.extra_elements.clear();
            tag_study_and_identity(&mut spec, study, "ORIGINAL\\PRIMARY", "A^B", "ID");
            extra_text(&mut spec, TAG_REFERENCE, "UI", REFERENCE);
            dir.write(&format!("T{number}-{at}"), &image_bytes(&spec));
        }
    }
    let open = Open::new(dir.path(), Language::En);
    let (one, other) = (planes(&open, 1), planes(&open, 2));
    assert!(one[0][9].is_number() && other[0][9].is_number());
    assert_ne!(one[0][9], other[0][9]);
}

/// Two series in one file each: to go through one does not read the other again
/// for each image. Without the files, only what is kept can be shown.
#[test]
fn the_files_of_two_series_are_kept() {
    let dir = TempDir::new("viewer-two-files");
    for number in 1..=3 {
        let mut eco = ultrasound(40, 50, &[]);
        eco.series.push_str(&number.to_string());
        eco.frames = 3;
        eco.stored = common::color::Stored::Native(vec![90; 3 * 40 * 50 * 3]);
        dir.write(&format!("US{number}"), &eco.bytes());
    }
    let open = Open::new(dir.path(), Language::En);
    for series in 1..=3 {
        assert_eq!(open.get(&format!("i/{series}/0")).status, 200);
    }
    for number in 1..=3 {
        std::fs::remove_file(dir.path().join(format!("US{number}"))).unwrap();
    }
    for frame in [1, 2] {
        for series in [2, 3] {
            assert_eq!(open.get(&format!("i/{series}/{frame}")).status, 200);
        }
    }
    // The one before them had to go.
    assert_ne!(open.get("i/1/1").status, 200);
}

#[test]
fn the_second_image_looks_as_the_first_one() {
    let dir = one_person();
    let open = Open::new(dir.path(), Language::En);
    let style = open.get("viewer.css").text();
    for name in ["stage", "picture", "ruler", "tools", "whose"] {
        let all = format!(":is(#{name},#{name}-b,#{name}-c)");
        assert!(style.contains(&all), "{name}");
    }
    assert!(!style.contains("#stage ") && !style.contains("#frame-b"));
}
