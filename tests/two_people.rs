//! What a person sees when a copy holds the images of two people, or when only
//! some of its series are wrong: whose each thing is, which series, and how bad.

mod common;

use std::path::Path;

use common::cli::{dir_arg, trasluz, was_done};
use common::doctor::*;
use common::viewer::Open;
use common::*;
use serde_json::Value;
use trasluz::doctor::Language;

const SECRETS: [&str; 4] = ["ANA", "LUIS", "ID-A", "ID-B"];

struct Series {
    study: &'static str,
    uid: &'static str,
    modality: &'static str,
    /// Name and number.
    patient: Option<(&'static str, &'static str)>,
    slices: usize,
    blank: &'static [usize],
}

const ANA: Option<(&str, &str)> = Some(("GARCIA^ANA", "ID-A"));
const LUIS: Option<(&str, &str)> = Some(("PEREZ^LUIS", "ID-B"));

const CHEST: Series = Series {
    study: "1.2.3.960",
    uid: "1.2.3.960.1",
    modality: "CT",
    patient: ANA,
    slices: 6,
    blank: &[],
};

const HEAD: Series = Series {
    study: "1.2.3.961",
    uid: "1.2.3.961.1",
    modality: "MR",
    patient: LUIS,
    slices: 6,
    blank: &[2, 3],
};

/// The first study of the first person again, on another day.
const LATER: Series = Series {
    study: "1.2.3.962",
    uid: "1.2.3.962.1",
    ..CHEST
};

fn write(dir: &TempDir, folder: &str, series: &Series) {
    for slice in 0..series.slices {
        let pixels = match series.blank.contains(&slice) {
            true => vec![7; 64],
            false => (0..64).map(|p| p * 10 + slice as i32).collect(),
        };
        let mut spec = ImageSpec::new(series.uid, 8, 8, pixels);
        spec.modality = series.modality.to_string();
        spec.ipp = [0.0, 0.0, slice as f64];
        spec.instance_number = slice as i32 + 1;
        match series.patient {
            Some((name, id)) => {
                tag_study_and_identity(&mut spec, series.study, "ORIGINAL\\PRIMARY", name, id);
            }
            None => add_text(&mut spec, TAG_STUDY_UID, "UI", series.study),
        }
        dir.write(&format!("{folder}/IM{slice}"), &image_bytes(&spec));
    }
}

fn copy(name: &str, series: &[&Series]) -> TempDir {
    let dir = TempDir::new(name);
    for (at, series) in series.iter().enumerate() {
        write(&dir, &format!("S{at}"), series);
    }
    dir
}

fn check(path: &Path, lang: &str) -> (Value, String, String) {
    let out = TempDir::new("two-people-out");
    let html = out.path().join("report.html");
    let [path, report] = [path, &html].map(dir_arg);
    let args = ["doctor", &path, "--lang", lang, "--out", &report].map(String::from);
    let output = trasluz(&args);
    let said = String::from_utf8(output.stderr.clone()).unwrap();
    assert!(was_done(&output), "{said}");
    (
        serde_json::from_slice(&output.stdout).unwrap(),
        std::fs::read_to_string(html).unwrap(),
        said,
    )
}

/// Where each text begins, which must be one after another.
#[track_caller]
fn in_order(page: &str, texts: &[&str]) {
    let mut rest = page;
    for text in texts {
        let Some((_, after)) = rest.split_once(text) else {
            panic!("{text:?} is not in its place, among {texts:?}: {page}");
        };
        rest = after;
    }
}

fn no_secrets(page: &str) {
    for secret in SECRETS {
        assert!(!page.contains(secret), "{secret} in {page}");
    }
}

#[test]
fn series_go_with_their_patient_and_study() {
    let dir = copy("two-people", &[&CHEST, &HEAD, &LATER]);
    for (lang, word, study) in [
        ("en", "Patient", "Study"),
        ("es", "Paciente", "Estudio"),
        ("fr", "Patient", "Examen"),
        ("de", "Patient", "Untersuchung"),
        ("pt", "Paciente", "Exame"),
        ("it", "Paziente", "Esame"),
    ] {
        let (json, html, _) = check(dir.path(), lang);
        let labels = json["patients"].as_array().expect("patients").iter();
        let labels: Vec<_> = labels.map(|one| one["label"].as_str().unwrap()).collect();
        assert_eq!(labels, [format!("{word} 1"), format!("{word} 2")]);
        let whose: Vec<_> = json["studies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|study| study["series"][0]["patient"].as_u64().unwrap())
            .collect();
        // The two studies of the first one are together.
        assert_eq!(whose, [1, 1, 2], "{lang}");
        let titles = [(1, 1), (1, 2), (2, 3)]
            .map(|(whose, number)| format!("{word} {whose} · {study} {number}"));
        in_order(&html, &titles.each_ref().map(String::as_str));

        let open = Open::new(dir.path(), Language::parse(lang).unwrap());
        let page = open.page();
        let groups = titles.map(|title| format!("<optgroup label=\"{title}\">"));
        in_order(&page, &groups.each_ref().map(String::as_str));
        for text in [&json.to_string(), &html, &page] {
            no_secrets(text);
        }
        // Each series says whose it is, for the page to keep it in sight.
        for (series, whose) in open.series().iter().zip([1, 1, 2]) {
            let mark = format!("data-patient=\"{whose}\"");
            assert!(series.1.contains(&mark), "{series:?}");
            assert!(series.1.contains(&format!("{word} {whose} · ")), "{lang}");
        }
    }
}

#[test]
fn with_one_patient_there_is_nothing_to_tell_apart() {
    let dir = copy("one-person", &[&CHEST, &LATER]);
    let (json, html, _) = check(dir.path(), "es");
    assert!(json.get("patients").is_none(), "{json}");
    assert!(json["studies"][0]["series"][0].get("patient").is_none());
    let page = Open::new(dir.path(), Language::Es).page();
    for text in [&html, &page] {
        assert!(!text.contains("Paciente 1"), "{text}");
        assert!(text.contains("Estudio 2"));
    }
}

/// Nobody is told that images are of someone when the files do not say it.
#[test]
fn images_without_a_patient_are_not_given_to_anyone() {
    let unnamed = Series {
        patient: None,
        ..HEAD
    };
    let dir = copy("unnamed", &[&CHEST, &unnamed]);
    let (json, html, _) = check(dir.path(), "es");
    let kinds = json["patients"].as_array().unwrap().iter();
    let kinds: Vec<_> = kinds
        .map(|one| one["kind_code"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["patient", "not_stated"]);
    in_order(
        &html,
        &["Paciente 1 · Estudio 1", "Paciente no indicado · Estudio 2"],
    );

    // In the same study, they are of who the others are.
    let same_study = Series {
        study: CHEST.study,
        ..unnamed
    };
    let dir = copy("unnamed-same", &[&CHEST, &same_study]);
    let (json, ..) = check(dir.path(), "es");
    assert!(json.get("patients").is_none(), "{json}");
}

/// The same name in two ways may be one person or two: it is said.
#[test]
fn a_doubt_is_told_as_a_doubt() {
    let shorter = Series {
        patient: Some(("GARCIA LOPEZ^ANA", "ID-B")),
        blank: &[],
        ..HEAD
    };
    let dir = copy("doubt", &[&CHEST, &shorter]);
    let (json, html, _) = check(dir.path(), "es");
    assert_eq!(json["verdict_code"], "notice");
    in_order(
        &html,
        &["Paciente 2 (puede ser la misma persona que el paciente 1) · Estudio 2"],
    );
}

#[test]
fn two_people_in_one_series_are_not_called_one() {
    let dir = copy("mixed", &[&CHEST]);
    let other = Series {
        patient: LUIS,
        slices: 1,
        ..CHEST
    };
    let odd = TempDir::new("mixed-other");
    write(&odd, "S", &other);
    let bytes = std::fs::read(odd.path().join("S/IM0")).unwrap();
    dir.write("S0/IM0", &bytes);
    dir.write("S0/IM9", &{
        let alone = copy("mixed-alone", &[&LATER]);
        std::fs::read(alone.path().join("S0/IM0")).unwrap()
    });
    let (json, html, _) = check(dir.path(), "es");
    let series = &json["studies"].as_array().unwrap().iter();
    let mixed = series
        .clone()
        .find(|study| study["series"][0]["image_count"] == 6)
        .unwrap();
    let place = mixed["series"][0]["patient"].as_u64().unwrap() as usize - 1;
    assert_eq!(json["patients"][place]["kind_code"], "several");
    assert!(html.contains("Imágenes de más de un paciente"), "{html}");
}

#[test]
fn a_finding_says_which_series() {
    let dir = copy("which", &[&CHEST, &HEAD]);
    let (json, html, said) = check(dir.path(), "es");
    let expected = "Serie 2 (RM, 6 imágenes, paciente 2): 2 imágenes están vacías";
    assert!(html.contains(expected), "{html}");
    // Its card has the same number.
    assert!(html.contains("<h4>2. RM</h4>"), "{html}");
    let page = Open::new(dir.path(), Language::Es).page();
    in_order(&page, &["<body>", expected, "id=\"stage\""]);
    // A hospital has other numbers for its series.
    let request = json["request_text"].as_str().unwrap();
    assert!(!request.contains("Serie 2"), "{request}");
    assert!(request.contains("RM (6 imágenes)"), "{request}");
    assert!(said.is_empty() || !said.contains("http"), "{said}");

    // With one series there is nothing to tell apart.
    let (_, html, _) = check(copy("which-one", &[&HEAD]).path(), "es");
    assert!(
        html.contains("RM (6 imágenes): 2 imágenes están vacías"),
        "{html}"
    );
}

/// Findings of many series are one line, which still says which.
#[test]
fn a_finding_of_many_series_has_their_numbers() {
    let dir = TempDir::new("many-blank");
    write(&dir, "S0", &CHEST);
    let uids = ["1.2.3.960.2", "1.2.3.960.3", "1.2.3.960.4", "1.2.3.960.5"];
    for (at, uid) in uids.into_iter().enumerate() {
        let series = Series {
            uid,
            blank: &[2, 3],
            ..CHEST
        };
        write(&dir, &format!("S{}", at + 1), &series);
    }
    let (_, html, _) = check(dir.path(), "es");
    assert!(
        html.contains("4 series (24 imágenes; n.º 2-5): hay imágenes vacías."),
        "{html}"
    );
}

/// Red is for what cannot be used, and nothing else.
#[test]
fn colours_say_how_bad_it_is() {
    let verdict = |page: &str| -> String {
        let (_, rest) = page
            .split_once("<section class=\"card verdict-card ")
            .unwrap();
        rest.split_once('"').unwrap().0.to_string()
    };
    let at_the_top = |page: &str| -> String {
        let (_, rest) = page.split_once("id=\"verdict\" class=\"").unwrap();
        rest.split_once('"').unwrap().0.to_string()
    };
    let seen = |dir: &TempDir| {
        let (json, html, _) = check(dir.path(), "es");
        let open = Open::new(dir.path(), Language::Es);
        let page = open.page();
        let live = open.get("report").text();
        assert_eq!(verdict(&html), verdict(&live));
        assert_eq!(verdict(&html), at_the_top(&page));
        let code = json["verdict_code"].as_str().unwrap().to_string();
        let (_, body) = html.split_once("<body>").unwrap();
        (code, verdict(&html), body.to_string())
    };
    let (code, tone, body) = seen(&copy("colour-ok", &[&CHEST]));
    assert_eq!((code.as_str(), tone.as_str()), ("ok", "ok"));
    assert!(!body.contains("class=\"bad\"") && !body.contains("class=\"warn\""));

    let (code, tone, body) = seen(&copy("colour-problem", &[&CHEST, &HEAD]));
    assert_eq!((code.as_str(), tone.as_str()), ("problem", "warn"));
    assert!(!body.contains("bad\"") && !body.contains('✖'), "{body}");

    // One series that is of no use, next to one that is.
    let empty = Series {
        blank: &[0, 1, 2, 3, 4, 5],
        patient: ANA,
        ..HEAD
    };
    let (code, tone, body) = seen(&copy("colour-series", &[&CHEST, &empty]));
    assert_eq!((code.as_str(), tone.as_str()), ("problem", "warn"));
    assert!(body.contains("state bad\"") && body.contains('✖'), "{body}");

    let (code, tone, _) = seen(&copy("colour-unusable", &[&empty]));
    assert_eq!((code.as_str(), tone.as_str()), ("unusable", "bad"));
}

/// The first way to see the images is this program; others are for 3D.
#[test]
fn our_viewer_goes_first_and_others_are_for_3d() {
    let dir = copy("how-to-see", &[&CHEST]);
    let again = Series {
        uid: "1.2.3.960.2",
        ..CHEST
    };
    for (lang, here) in [
        ("en", "drop this same copy on Trasluz"),
        ("es", "arrastre esta misma copia a Trasluz"),
        ("fr", "faites glisser cette même copie sur Trasluz"),
        ("de", "ziehen Sie dieselbe Kopie auf Trasluz"),
        ("pt", "arraste esta mesma cópia para o Trasluz"),
        ("it", "trascini questa stessa copia su Trasluz"),
    ] {
        let (json, html, _) = check(dir.path(), lang);
        let advice = json["how_to_view"].as_array().unwrap();
        assert!(
            advice[0].as_str().unwrap().contains(here),
            "{lang}: {advice:?}"
        );
        assert_eq!(advice.len(), 2, "{lang}: {advice:?}");
        assert!(advice[1].as_str().unwrap().contains("3D Slicer"));
        assert!(!html.contains("MicroDicom") && !html.contains("Weasis"));
        let open = Open::new(dir.path(), Language::parse(lang).unwrap());
        let live = open.get("report").text();
        // There, it is a button.
        in_order(&live, &["class=\"button\" href=\"./#\"", "3D Slicer"]);
        assert!(!live.contains(here), "{lang}");
    }
    // The advice names a mark only if some series has it.
    for (series, marked) in [([&CHEST, &LATER], false), ([&CHEST, &again], true)] {
        let (json, html, _) = check(copy("how-to-see-two", &series).path(), "es");
        let advice = json["how_to_view"][1].as_str().unwrap();
        assert_eq!(advice.contains("«Mejor para 3D»"), marked, "{advice}");
        assert_eq!(html.contains(">Mejor para 3D<"), marked, "{html}");
    }
    // Without a volume, nothing else is needed.
    let one = Series { slices: 1, ..CHEST };
    let (json, ..) = check(copy("how-to-see-one", &[&one]).path(), "es");
    assert_eq!(json["how_to_view"].as_array().unwrap().len(), 1, "{json}");
}

/// But when this program cannot show something, another one may.
#[test]
fn other_viewers_are_named_for_what_cannot_be_seen_here() {
    let dir = copy("not-all", &[&CHEST]);
    // The image is somewhere else (JPIP).
    let known = std::fs::read(dir.path().join("S0/IM3")).unwrap();
    let mut odd = file_meta("1.2.840.10008.1.2.4.94");
    odd.extend_from_slice(&known[file_meta(TS_EXPLICIT_LE).len()..]);
    dir.write("S0/IM3", &odd);
    let (json, ..) = check(dir.path(), "es");
    let found = problems(&json);
    assert!(
        found.iter().any(|one| one.contains("unsupported")),
        "{found:?}"
    );
    let advice = json["how_to_view"].to_string();
    assert!(advice.contains("MicroDicom"), "{advice}");
    assert!(
        advice.contains("Trasluz no puede enseñar todas"),
        "{advice}"
    );
}
