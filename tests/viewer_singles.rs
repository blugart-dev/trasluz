//! The list of series of the viewer: what is useful first, and the series of
//! one image of a study together, to go through them.

mod common;

use common::doctor::*;
use common::viewer::*;
use common::*;
use trasluz::doctor::Language;

struct Shot {
    study: &'static str,
    series: &'static str,
    modality: &'static str,
    kind: &'static str,
    /// Name and number.
    patient: [&'static str; 2],
    slices: usize,
}

const ANA: [&str; 2] = ["GARCIA^ANA", "ID-A"];
const LUIS: [&str; 2] = ["PEREZ^LUIS", "ID-B"];
const ORIGINAL: &str = "ORIGINAL\\PRIMARY";
const LOCALIZER: &str = "ORIGINAL\\PRIMARY\\LOCALIZER";

fn shot(series: &'static str, modality: &'static str, kind: &'static str, slices: usize) -> Shot {
    Shot {
        study: STUDY,
        series,
        modality,
        kind,
        patient: ANA,
        slices,
    }
}

fn write(dir: &TempDir, shot: &Shot) {
    for slice in 0..shot.slices {
        let mut spec = image(shot.series, slice);
        spec.series_uid = format!("{}.{}", shot.study, shot.series);
        spec.modality = shot.modality.to_string();
        // Each one with its own brightness.
        let tone = shot.series.parse::<i32>().unwrap() * 500;
        spec.samples = (0..48).map(|p| tone + p * 3 + slice as i32).collect();
        spec.extra_elements.clear();
        let [name, id] = shot.patient;
        tag_study_and_identity(&mut spec, shot.study, shot.kind, name, id);
        let name = format!("{}-{}-{slice:02}", shot.study, shot.series);
        dir.write(&name, &image_bytes(&spec));
    }
}

fn copy(name: &str, shots: &[Shot]) -> TempDir {
    let dir = TempDir::new(name);
    shots.iter().for_each(|shot| write(&dir, shot));
    dir
}

/// Value, attributes and text of each thing that can be chosen.
fn choices(page: &str) -> Vec<[String; 3]> {
    let (_, list) = page.split_once("<select id=\"series\">").unwrap();
    let (list, _) = list.split_once("</select>").unwrap();
    list.split("<option value=\"")
        .skip(1)
        .map(|option| {
            let (value, rest) = option.split_once('"').unwrap();
            let (attributes, rest) = rest.split_once('>').unwrap();
            let (text, _) = rest.split_once("</option>").unwrap();
            [value, attributes, text].map(str::to_string)
        })
        .collect()
}

fn values(page: &str) -> Vec<String> {
    choices(page).into_iter().map(|[value, ..]| value).collect()
}

fn chosen(page: &str) -> String {
    let choices = choices(page);
    let mut chosen = choices
        .iter()
        .filter(|[_, attributes, _]| attributes.contains(" selected"));
    let first = chosen.next().expect("one is chosen")[0].clone();
    assert!(chosen.next().is_none(), "two are chosen");
    first
}

/// The numbers of the series of a group.
fn parts(attributes: &str) -> Vec<String> {
    let list = attribute(attributes, "data-parts").expect("a group");
    let list: serde_json::Value = serde_json::from_str(&list).unwrap();
    let list = list.as_array().unwrap().iter();
    list.map(|part| part[0].as_str().unwrap().to_string())
        .collect()
}

/// A volume, three images and two of them only to plan, and an old series.
fn study() -> Vec<Shot> {
    vec![
        shot("1", "CT", LOCALIZER, 1),
        shot("2", "CT", LOCALIZER, 1),
        shot("3", "CT", ORIGINAL, 12),
        shot("4", "DX", ORIGINAL, 1),
    ]
}

#[test]
fn the_single_images_of_a_study_are_together_and_last() {
    let dir = copy("singles", &study());
    for (lang, expected) in [
        ("en", "Single images · 3 images · no. 2-4"),
        ("es", "Imágenes sueltas · 3 imágenes · n.º 2-4"),
        ("fr", "Images isolées · 3 images · n° 2-4"),
        ("de", "Einzelbilder · 3 Bilder · Nr. 2-4"),
        ("pt", "Imagens isoladas · 3 imagens · nº 2-4"),
        ("it", "Immagini singole · 3 immagini · n. 2-4"),
    ] {
        let page = Open::new(dir.path(), Language::parse(lang).unwrap()).page();
        assert_eq!(values(&page), ["1", "g2"], "{lang}");
        assert_eq!(chosen(&page), "1");
        let [_, attributes, text] = &choices(&page)[1];
        assert_eq!(text, expected);
        assert_eq!(count(attributes), 3);
        assert_eq!(parts(attributes), ["2", "3", "4"]);
        // They are not one after another in the body.
        assert!(!attributes.contains("data-alike"), "{attributes}");
    }
}

/// Two X-rays of the chest are not "single images" to anybody.
#[test]
fn images_of_the_same_kind_have_their_name() {
    let dir = copy(
        "two-views",
        &[shot("1", "DX", ORIGINAL, 1), shot("2", "DX", ORIGINAL, 1)],
    );
    let page = Open::new(dir.path(), Language::Es).page();
    let [value, _, text] = &choices(&page)[0];
    assert_eq!(value, "g1");
    assert_eq!(text, "Radiografía · 2 imágenes · n.º 1, 2");
    assert_eq!(chosen(&page), "g1");
}

#[test]
fn one_alone_is_not_a_group() {
    let dir = copy(
        "one-single",
        &[shot("1", "CT", LOCALIZER, 1), shot("2", "CT", ORIGINAL, 8)],
    );
    let page = Open::new(dir.path(), Language::Es).page();
    assert_eq!(values(&page), ["1", "2"]);
    assert!(!page.contains("data-parts"));

    // What is a single image does not have to say that it is one.
    let dir = copy("one-xray", &[shot("1", "DX", ORIGINAL, 1)]);
    let page = Open::new(dir.path(), Language::Es).page();
    assert_eq!(choices(&page)[0][2], "1. Radiografía · Imagen única");
}

/// Neither what is played nor what has lost its other images is one image.
#[test]
fn a_clip_and_a_broken_series_are_not_single_images() {
    let dir = copy(
        "not-single",
        &[shot("1", "DX", ORIGINAL, 1), shot("2", "CT", LOCALIZER, 1)],
    );
    // One opens, and the other does not.
    write(&dir, &shot("3", "CT", ORIGINAL, 2));
    let cut = dir.path().join(format!("{STUDY}-3-01"));
    let bytes = std::fs::read(&cut).unwrap();
    std::fs::write(&cut, &bytes[..bytes.len() - 30]).unwrap();
    let mut clip = image("4", 0);
    clip.modality = "US".to_string();
    clip.number_of_frames = Some(4);
    clip.samples = (0..192).collect();
    clip.extra_elements.clear();
    tag_study_and_identity(&mut clip, STUDY, ORIGINAL, ANA[0], ANA[1]);
    dir.write("US", &without_position(&clip));
    let open = Open::new(dir.path(), Language::Es);
    let page = open.page();
    let choices = choices(&page);
    assert_eq!(choices.len(), 3, "{choices:?}");
    let group = choices.iter().find(|one| one[0].starts_with('g')).unwrap();
    assert_eq!(count(&group[1]), 2);
    assert_eq!(open.series().len(), 2);
}

/// Images of two people are never in one group, not even in one study.
#[test]
fn a_group_is_of_one_patient_and_one_study() {
    let of_luis = |study, series| Shot {
        study,
        patient: LUIS,
        ..shot(series, "DX", ORIGINAL, 1)
    };
    let dir = copy(
        "groups-of-two",
        &[
            shot("1", "DX", ORIGINAL, 1),
            shot("2", "DX", ORIGINAL, 1),
            of_luis(STUDY, "3"),
            of_luis(STUDY, "4"),
            of_luis("1.2.3.951", "1"),
            of_luis("1.2.3.951", "2"),
        ],
    );
    let page = Open::new(dir.path(), Language::Es).page();
    assert_eq!(values(&page), ["g1", "g3", "g5"]);
    for ([_, attributes, text], whose) in choices(&page).iter().zip([1, 2, 2]) {
        assert_eq!(count(attributes), 2);
        assert!(attributes.contains(&format!("data-patient=\"{whose}\"")));
        assert!(text.starts_with(&format!("Paciente {whose} · ")), "{text}");
        let list = attribute(attributes, "data-parts").unwrap();
        assert_eq!(list.matches("Paciente").count(), 2, "{list}");
        assert_eq!(
            list.matches(&format!("Paciente {whose} · ")).count(),
            2,
            "{list}"
        );
    }
    assert!(!page.contains("GARCIA") && !page.contains("PEREZ"));
}

/// The study with something to go through goes before the one with an X-ray,
/// and the patients stay together.
#[test]
fn useful_studies_go_first_and_the_best_series_opens() {
    let of = |study, patient, one: Shot| Shot {
        study,
        patient,
        ..one
    };
    let dir = copy(
        "useful-first",
        &[
            of("1.2.3.940", ANA, shot("1", "DX", ORIGINAL, 1)),
            of("1.2.3.941", ANA, shot("1", "CT", ORIGINAL, 5)),
            of("1.2.3.942", LUIS, shot("1", "DX", ORIGINAL, 1)),
            of("1.2.3.943", LUIS, shot("1", "MR", ORIGINAL, 30)),
        ],
    );
    let page = Open::new(dir.path(), Language::Es).page();
    let titles: Vec<&str> = page
        .split("<optgroup label=\"")
        .skip(1)
        .map(|rest| rest.split_once('"').unwrap().0)
        .collect();
    assert_eq!(
        titles,
        [
            "Paciente 1 · Estudio 2",
            "Paciente 1 · Estudio 1",
            "Paciente 2 · Estudio 4",
            "Paciente 2 · Estudio 3",
        ]
    );
    assert_eq!(values(&page), ["2", "1", "4", "3"]);
    assert_eq!(chosen(&page), "4");
}

/// Without a volume, what comes from the machine goes before what was made of
/// it or only served to plan.
#[test]
fn a_series_to_plan_is_not_the_one_that_opens() {
    let dir = copy(
        "plan",
        &[shot("1", "MR", LOCALIZER, 9), shot("2", "DX", ORIGINAL, 1)],
    );
    let page = Open::new(dir.path(), Language::Es).page();
    let chosen = chosen(&page);
    let choices = choices(&page);
    let one = choices.iter().find(|one| one[0] == chosen).unwrap();
    assert!(one[2].contains("Radiografía"), "{one:?}");
}

#[test]
fn the_page_goes_through_a_group() {
    let mut shots = study();
    shots.push(Shot {
        study: "1.2.3.951",
        patient: LUIS,
        ..shot("1", "DX", ORIGINAL, 1)
    });
    let dir = copy("singles-page", &shots);
    // Something is said of one of them only.
    let mut lossy = image("5", 0);
    lossy.series_uid = format!("{STUDY}.5");
    lossy.modality = "DX".to_string();
    lossy.samples = vec![7; 48];
    lossy.extra_elements.clear();
    tag_study_and_identity(&mut lossy, STUDY, ORIGINAL, ANA[0], ANA[1]);
    dir.write("BLANK", &image_bytes(&lossy));
    let open = Open::new(dir.path(), Language::Es);
    if let Some(open) = run_page(open, "viewer_singles.mjs") {
        open.wait();
    }
}
