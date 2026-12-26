//! Where images are missing or cannot be read: marked in the viewer, and said
//! once, with the same numbers everywhere.

mod common;

use std::collections::BTreeSet;

use common::doctor::*;
use common::viewer::*;
use common::*;
use serde_json::Value;
use trasluz::doctor::Language;

/// Without its last bytes: its header still says which one it is.
fn cut(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes.truncate(bytes.len() - 9);
    bytes
}

/// Slices from 0 to `count`, without some, and some of them cut.
fn slices(count: usize, missing: &[usize], damaged: &[usize]) -> TempDir {
    let dir = TempDir::new("gaps");
    for slice in (0..count).filter(|slice| !missing.contains(slice)) {
        let bytes = image_bytes(&image("1", slice));
        let bytes = match damaged.contains(&slice) {
            true => cut(bytes),
            false => bytes,
        };
        dir.write(&format!("IM{slice:03}"), &bytes);
    }
    dir
}

/// The places that the page marks, with what it says of each one.
fn gaps(attributes: &str) -> Vec<(u64, String)> {
    let Some(list) = attribute(attributes, "data-gaps") else {
        return Vec::new();
    };
    let list: Vec<Value> = serde_json::from_str(&list).unwrap();
    list.iter()
        .map(|gap| (gap[0].as_u64().unwrap(), gap[1].as_str().unwrap().into()))
        .collect()
}

fn gaps_of(dir: &TempDir, lang: Language) -> Vec<(u64, String)> {
    let open = Open::new(dir.path(), lang);
    gaps(&open.series()[0].1)
}

fn issue(json: &Value, code: &str) -> Option<u64> {
    let series = json["studies"][0]["series"][0]["issues"].as_array();
    let found = series.unwrap().iter().find(|issue| issue["code"] == code);
    found.map(|issue| issue["count"].as_u64().unwrap())
}

#[test]
fn every_place_without_an_image_is_marked() {
    let dir = slices(20, &[5, 6], &[8, 19]);
    assert_eq!(
        gaps_of(&dir, Language::En),
        [
            (5, "Between images 5 and 6: 2 slices are missing.".into()),
            (6, "Between images 6 and 7: 1 image does not open.".into()),
            (16, "After the last image: 1 image does not open.".into()),
        ]
    );
    // One that is there and does not open is not missing too.
    let json = doctor(dir.path());
    assert_eq!(issue(&json, "missing_slices"), Some(2));
    assert_eq!(issue(&json, "truncated_files"), Some(2));
    assert_eq!(json["studies"][0]["series"][0]["missing_slices"], 2);

    let dir = slices(20, &[5, 6], &[7]);
    assert_eq!(
        gaps_of(&dir, Language::En),
        [(
            5,
            "Between images 5 and 6: 2 slices are missing and 1 image does not open.".into()
        )]
    );
    // None is missing: they are all there, although one is damaged.
    let json = doctor(&dir_with_one_damaged());
    assert_eq!(issue(&json, "missing_slices"), None, "{json}");
    assert_eq!(issue(&json, "truncated_files"), Some(1));
    assert_eq!(issue(&json, "numbering_gaps"), None, "{json}");
    assert_eq!(json["studies"][0]["series"][0]["three_d_affected"], true);
}

fn dir_with_one_damaged() -> std::path::PathBuf {
    let dir = slices(12, &[], &[4]);
    let path = dir.path().to_path_buf();
    // Kept until the process ends.
    std::mem::forget(dir);
    path
}

#[test]
fn a_whole_series_has_no_marks() {
    assert_eq!(gaps_of(&slices(20, &[], &[]), Language::En), []);
}

#[test]
fn marks_are_told_in_every_language() {
    let dir = slices(12, &[3, 4], &[0, 5, 8]);
    let mut seen = BTreeSet::new();
    for (lang, first, between) in [
        (
            Language::En,
            "Before the first image: 1 image does not",
            "Between images 2 and 3: 2 slices",
        ),
        (
            Language::Es,
            "Antes de la primera imagen: 1 imagen no se",
            "Entre las imágenes 2 y 3: faltan 2 cortes",
        ),
        (
            Language::Fr,
            "Avant la première image",
            "Entre les images 2 et 3",
        ),
        (
            Language::De,
            "Vor dem ersten Bild",
            "Zwischen den Bildern 2 und 3",
        ),
        (
            Language::Pt,
            "Antes da primeira imagem",
            "Entre as imagens 2 e 3",
        ),
        (
            Language::It,
            "Prima della prima immagine",
            "Tra le immagini 2 e 3",
        ),
    ] {
        let found = gaps_of(&dir, lang);
        let places: Vec<u64> = found.iter().map(|(at, _)| *at).collect();
        assert_eq!(places, [0, 2, 4], "{lang:?} {found:?}");
        assert!(found[0].1.starts_with(first), "{lang:?} {found:?}");
        assert!(found[1].1.starts_with(between), "{lang:?} {found:?}");
        assert!(
            found.iter().all(|(_, text)| text.ends_with('.')),
            "{found:?}"
        );
        seen.insert(found[1].1.clone());
    }
    assert_eq!(seen.len(), 6);
}

/// The numbers may go the other way than the body, or be of no use.
#[test]
fn damaged_files_are_placed_by_their_number() {
    let series = |number: &dyn Fn(usize) -> i32, damaged: usize| {
        let dir = TempDir::new("gaps-numbers");
        for slice in 0..10 {
            let mut spec = image("1", slice);
            spec.instance_number = number(slice);
            let bytes = image_bytes(&spec);
            let bytes = if slice == damaged { cut(bytes) } else { bytes };
            dir.write(&format!("IM{slice}"), &bytes);
        }
        gaps_of(&dir, Language::En)
    };
    let opens = "1 image does not open.";
    let missing = "1 slice is missing.";
    for (name, found, at, what) in [
        ("up", series(&|slice| slice as i32 + 1, 3), 3, opens),
        ("down", series(&|slice| 100 - slice as i32, 3), 3, opens),
        (
            "down, end",
            series(&|slice| 100 - slice as i32, 9),
            9,
            opens,
        ),
        // It cannot be known that it is the same one.
        ("all alike", series(&|_| 7, 3), 3, missing),
        (
            "nonsense",
            series(&|slice| (slice as i32 * 7) % 10, 3),
            3,
            missing,
        ),
    ] {
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        assert_eq!(found[0].0, at, "{name}: {found:?}");
        assert!(found[0].1.ends_with(what), "{name}: {found:?}");
    }
}

/// Two slices much further apart than the others, by a distance that is not of
/// whole slices.
#[test]
fn an_odd_distance_is_only_a_doubt() {
    let dir = TempDir::new("gaps-odd");
    for slice in 0..12 {
        let mut spec = image("1", slice);
        spec.ipp[2] += if slice > 5 { 1.4 } else { 0.0 };
        dir.write(&format!("IM{slice:02}"), &image_bytes(&spec));
    }
    let found = gaps_of(&dir, Language::En);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, 6);
    assert!(found[0].1.contains("may be missing"), "{found:?}");
}

/// Radiographs do not say where they are: only what does not open is known.
#[test]
fn loose_images_have_marks_too() {
    let dir = TempDir::new("gaps-loose");
    for number in 0..6 {
        let mut spec = image("1", number);
        spec.modality = "DX".to_string();
        let bytes = without_position(&spec);
        let bytes = if number == 2 { cut(bytes) } else { bytes };
        dir.write(&format!("IM{number}"), &bytes);
    }
    let found = gaps_of(&dir, Language::En);
    let expected = "Between images 2 and 3: 1 image does not open.";
    assert_eq!(found, [(2, expected.to_string())]);
}

/// Of a series in two parts, it is not known of which one a damaged file is.
#[test]
fn a_damaged_file_is_not_put_in_the_wrong_part() {
    let dir = TempDir::new("gaps-parts");
    for slice in 0..12 {
        let mut spec = image("1", slice % 6);
        spec.instance_number = slice as i32 + 1;
        add_text(
            &mut spec,
            (0x0020, 0x0012),
            "IS",
            if slice < 6 { "1" } else { "2" },
        );
        let bytes = image_bytes(&spec);
        let bytes = if slice == 8 { cut(bytes) } else { bytes };
        dir.write(&format!("IM{slice:02}"), &bytes);
    }
    let open = Open::new(dir.path(), Language::En);
    let series = open.series();
    assert_eq!(series.len(), 2, "{series:?}");
    let all: Vec<String> = series
        .iter()
        .flat_map(|(_, attributes)| gaps(attributes))
        .map(|(_, text)| text)
        .collect();
    assert_eq!(all, ["Between images 2 and 3: 1 slice is missing."]);
}

/// The parts of the page before and after the choice of series.
fn page_parts(dir: &TempDir, lang: Language) -> (String, String, String) {
    let page = Open::new(dir.path(), lang).page();
    let after = |text: &str, from: &str| text.split_once(from).unwrap().1.to_string();
    let verdict = after(&page, "<section id=\"verdict\"");
    let (verdict, rest) = verdict.split_once("</section>").unwrap();
    let options = after(rest, "<select id=\"series\">");
    let (options, rest) = options.split_once("</select>").unwrap();
    let notes = after(rest, "<div id=\"notes\"");
    let notes = notes.split_once("<div id=\"screen\"").unwrap().0;
    (verdict.to_string(), options.to_string(), notes.to_string())
}

/// What is wrong and how many images there are: once, and the same number in
/// the reasons, in the list and in the report.
#[test]
fn it_is_said_once_and_with_the_same_numbers() {
    let dir = slices(20, &[5, 6], &[8]);
    for (lang, images) in [
        (Language::En, "17 of 18 images"),
        (Language::Es, "17 de 18 imágenes"),
        (Language::Fr, "17 images sur 18"),
        (Language::De, "17 von 18 Bildern"),
        (Language::Pt, "17 de 18 imagens"),
        (Language::It, "17 immagini su 18"),
    ] {
        let (verdict, options, notes) = page_parts(&dir, lang);
        assert!(verdict.contains(images), "{lang:?} {verdict}");
        assert!(options.contains(images), "{lang:?} {options}");
        // In full screen the reasons are not seen: then, and only then.
        let items = notes.matches("<li ").count();
        assert_eq!(items, 2, "{notes}");
        assert_eq!(
            notes.matches("<li class=\"warn told\"").count(),
            items,
            "{notes}"
        );
    }
    let json = doctor(dir.path());
    // For who made the copy, all of them.
    let request = json["request_text"].as_str().unwrap();
    assert!(request.contains("(18 imágenes)"), "{request}");
}

/// With several series, only of what is told of that one, and not of what is
/// under "and 2 more".
#[test]
fn what_is_not_in_sight_is_still_said_of_its_series() {
    let dir = TempDir::new("gaps-several");
    for series in 1..=3 {
        for slice in (0..12).filter(|slice| *slice != 4 || series == 3) {
            let mut spec = image(&series.to_string(), slice);
            spec.ipp[1] += series as f64 * 100.0;
            let bytes = image_bytes(&spec);
            let damaged = slice == 7 && series < 3;
            let bytes = if damaged { cut(bytes) } else { bytes };
            dir.write(&format!("S{series}/IM{slice:02}"), &bytes);
        }
    }
    let (verdict, _, notes) = page_parts(&dir, Language::En);
    // Four reasons: three in sight.
    let (seen, folded) = verdict.split_once("<details>").unwrap();
    assert_eq!(
        (seen.matches("<li ").count(), folded.matches("<li ").count()),
        (3, 1)
    );
    let count = |class: &str| {
        notes
            .matches(&format!("<li class=\"warn {class}\""))
            .count()
    };
    assert_eq!((count("told"), count("folded")), (3, 1), "{notes}");
}

#[test]
fn the_page_marks_them_and_says_so() {
    let dir = slices(20, &[5, 6], &[8, 19]);
    // Another one, with nothing to say.
    for slice in 0..5 {
        let mut spec = image("2", slice);
        spec.modality = "MR".to_string();
        dir.write(&format!("MR{slice}"), &image_bytes(&spec));
    }
    run_page(Open::new(dir.path(), Language::Es), "viewer_gaps.mjs");
}
