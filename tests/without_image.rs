//! Files that say that they are images and have none inside, files that never
//! were images, and damaged ones that do not say where they belong. Each one is
//! called what it is, and what is damaged is still said to be.

mod common;

use std::path::Path;

use common::cli::{dir_arg, trasluz, was_done};
use common::doctor::*;
use common::viewer::Open;
use common::*;
use serde_json::Value;
use trasluz::doctor::Language;

const CT_CLASS: &str = "1.2.840.10008.5.1.4.1.1.2";
const PLAN_CLASS: &str = "1.2.840.10008.5.1.4.1.1.481.5";
const INDEX_CLASS: &str = "1.2.840.10008.1.3.10";
const STUDY: &str = "1.2.3.970";

fn html_of(path: &Path, lang: &str, extra: &[&str]) -> String {
    let out = TempDir::new("without-image-out");
    let report = out.path().join("report.html");
    let [path, report_arg] = [path, &report].map(dir_arg);
    let args = ["doctor", &path, "--lang", lang, "--out", &report_arg];
    let args: Vec<String> = args
        .iter()
        .chain(extra)
        .map(|one| one.to_string())
        .collect();
    assert!(was_done(&trasluz(&args)));
    std::fs::read_to_string(report).unwrap()
}

fn slice(series: &str, at: usize) -> ImageSpec {
    let pixels = (0..64).map(|p| p * 10 + at as i32).collect();
    let mut spec = ImageSpec::new(&format!("{STUDY}.{series}"), 8, 8, pixels);
    spec.ipp = [0.0, 0.0, at as f64];
    spec.instance_number = at as i32 + 1;
    tag_study_and_identity(&mut spec, STUDY, "ORIGINAL\\PRIMARY", "A^B", "ID-A");
    spec
}

fn volume(dir: &TempDir) {
    for at in 0..6 {
        dir.write(&format!("CT/IM{at}"), &image_bytes(&slice("1", at)));
    }
}

/// All that a file says of whose it is, and nothing of an image, as some
/// programs leave in place of one.
fn shell(class: &str, series: &str, at: usize, implicit: bool) -> Vec<u8> {
    let number = (at + 1).to_string();
    let series = format!("{STUDY}.{series}");
    let texts = [
        ((0x0008, 0x0016), "UI", class),
        (TAG_MODALITY, "CS", "CT"),
        (TAG_PATIENT_NAME, "PN", "A^B"),
        (TAG_PATIENT_ID, "LO", "ID-A"),
        (TAG_STUDY_UID, "UI", STUDY),
        (TAG_SERIES_UID, "UI", &series),
        (TAG_INSTANCE_NUMBER, "IS", &number),
    ];
    let syntax = if implicit {
        TS_IMPLICIT_LE
    } else {
        TS_EXPLICIT_LE
    };
    let mut out = file_meta(syntax);
    for (tag, vr, text) in texts {
        out.extend(match implicit {
            true => implicit_elem(tag, text.as_bytes()),
            false => explicit_elem(tag, vr, text.as_bytes()),
        });
    }
    out
}

/// The study of the report where the series has this many images.
fn series_of(json: &Value, images: u64) -> &Value {
    let studies = json["studies"].as_array().unwrap().iter();
    studies
        .flat_map(|study| study["series"].as_array().unwrap())
        .find(|series| series["image_count"] == images)
        .unwrap_or_else(|| panic!("{json}"))
}

#[test]
fn a_file_without_an_image_is_not_called_damaged() {
    let dir = TempDir::new("shells");
    volume(&dir);
    for at in 0..4 {
        dir.write(&format!("A/IM{at}"), &shell(CT_CLASS, "2", at, at % 2 == 0));
    }
    for (lang, expected) in [
        (
            "en",
            "4 files say they are images, but have no image inside.",
        ),
        (
            "es",
            "4 archivos dicen ser imágenes, pero no llevan ninguna dentro.",
        ),
        (
            "fr",
            "4 fichiers se présentent comme des images, mais n'en contiennent aucune.",
        ),
        (
            "de",
            "4 Dateien sind als Bilder gekennzeichnet, enthalten aber keine.",
        ),
        (
            "pt",
            "4 arquivos dizem ser imagens, mas não têm nenhuma dentro.",
        ),
        (
            "it",
            "4 file risultano essere immagini, ma non ne contengono nessuna.",
        ),
    ] {
        let json = doctor_with(dir.path(), &["--lang", lang]);
        // The copy lacks them all the same, and it is asked for them.
        assert_defect(&json, "no_image_inside");
        assert_eq!(problems(&json).len(), 1, "{:?}", problems(&json));
        let series = series_of(&json, 4);
        assert_eq!(series["issues"][0]["message"], expected);
        assert_eq!(series["truncated_or_corrupt_files"], 0);
        assert_eq!(series["readable_image_count"], 0);
        let request = json["request_text"].as_str().unwrap();
        assert!(request.contains(expected), "{request}");
        assert_eq!(json["summary"]["image_file_count"], 10);
        assert_eq!(json["summary"]["open_image_count"], 6);
    }
}

#[test]
fn one_alone_is_said_in_singular() {
    let dir = TempDir::new("one-shell");
    volume(&dir);
    dir.write("A/IM0", &shell(CT_CLASS, "2", 0, false));
    let json = doctor_with(dir.path(), &["--lang", "es"]);
    assert_eq!(
        series_of(&json, 1)["issues"][0]["message"],
        "1 archivo dice ser una imagen, pero no lleva ninguna dentro."
    );
}

/// What describes an image and does not have it has lost it, and so has what
/// ends in zeros or halfway.
#[test]
fn what_is_damaged_is_still_said_to_be() {
    let whole = image_bytes(&slice("2", 0));
    let described = {
        let mut bytes = shell(CT_CLASS, "2", 0, false);
        bytes.extend(explicit_elem(TAG_ROWS, "US", &8u16.to_le_bytes()));
        bytes.extend(explicit_elem(TAG_COLS, "US", &8u16.to_le_bytes()));
        bytes
    };
    let placed = {
        let mut bytes = shell(CT_CLASS, "2", 0, false);
        bytes.extend(explicit_elem(TAG_IPP, "DS", b"0\\0\\0"));
        bytes
    };
    let zeros = |implicit| {
        let mut bytes = shell(CT_CLASS, "2", 0, implicit);
        bytes.extend([0; 512]);
        bytes
    };
    let cut = |bytes: &[u8], left: usize| bytes[..bytes.len() - left].to_vec();
    for (name, bytes, code) in [
        ("described", described, "corrupt_files"),
        ("placed", placed, "corrupt_files"),
        ("zeros", zeros(false), "corrupt_files"),
        ("implicit zeros", zeros(true), "corrupt_files"),
        ("cut pixels", cut(&whole, 20), "truncated_files"),
        (
            "cut shell",
            cut(&shell(CT_CLASS, "2", 0, false), 1),
            "truncated_files",
        ),
    ] {
        let dir = TempDir::new("damaged");
        volume(&dir);
        dir.write("A/IM0", &bytes);
        let json = doctor(dir.path());
        assert_eq!(problems(&json), [format!("defect {code}")], "{name}");
        assert!(asks_for_another_copy(&json), "{name}");
    }
}

/// An index with another name does not open as an image because it is not one,
/// whatever is wrong with it.
#[test]
fn an_index_is_never_a_damaged_image() {
    let dir = TempDir::new("other-index");
    volume(&dir);
    let class = explicit_elem((0x0002, 0x0002), "UI", INDEX_CLASS.as_bytes());
    let mut index = preamble_dicm();
    index.extend(explicit_elem((0x0002, 0x0001), "OB", &[0, 1]));
    index.extend(&class);
    index.extend(explicit_elem(
        (0x0002, 0x0010),
        "UI",
        TS_EXPLICIT_LE.as_bytes(),
    ));
    // A list that is longer than the file.
    index.extend(tag_bytes(TAG_DIRECTORY_RECORD_SEQUENCE));
    index.extend(b"SQ\0\0");
    index.extend(5000u32.to_le_bytes());
    index.extend([1; 40]);
    dir.write("DICOMDIR-OLD", &index);
    let json = doctor(dir.path());
    assert_eq!(problems(&json), ["info non_image_objects"]);
    assert_eq!(json["verdict_code"], "ok");
    assert_eq!(json["summary"]["image_file_count"], 6);
}

/// A report or a plan that is damaged is a loss, but not that of an image.
#[test]
fn a_damaged_file_that_is_not_an_image_is_called_so() {
    let dir = TempDir::new("cut-plan");
    volume(&dir);
    let mut plan = shell(PLAN_CLASS, "9", 0, false);
    plan.extend(explicit_elem((0x300A, 0x0002), "SH", b"PLAN OF SOMEONE"));
    plan.truncate(plan.len() - 6);
    dir.write("PLAN", &plan);
    let json = doctor_with(dir.path(), &["--lang", "es"]);
    assert_eq!(problems(&json), ["defect damaged_objects"]);
    assert_eq!(
        json["issues"][0]["message"],
        "1 archivo DICOM que no es una imagen (un informe o unas marcas) está dañado."
    );
    assert_eq!(json["summary"]["image_file_count"], 6);
    assert_eq!(json["summary"]["open_image_count"], 6);
    assert_eq!(json["studies"][0]["series_count"], 1);
    assert!(asks_for_another_copy(&json));
}

/// The report of the hospital in PDF, a model to print and the like are files of
/// their own, that have nothing of an image and do not lack it.
#[test]
fn an_encapsulated_document_is_not_an_image_that_lacks_something() {
    const PDF: &str = "104.1";
    let document = |class: &str| {
        let class = format!("1.2.840.10008.5.1.4.1.1.{class}");
        let mut bytes = shell(&class, "9", 0, false);
        bytes.extend(explicit_elem((0x0042, 0x0011), "OB", b"%PDF-1.4 %%EOF"));
        bytes
    };
    // PDF, CDA, STL, OBJ and MTL; a map of values, a mesh, a glasses prescription, a
    // spectroscopy, the notes on a slide and the protocol of a CT.
    for class in [
        PDF, "104.2", "104.3", "104.4", "104.5", "67", "68.1", "78.6", "4.2", "91.1", "200.2",
    ] {
        let dir = TempDir::new("document");
        volume(&dir);
        dir.write("REPORT", &document(class));
        let json = doctor(dir.path());
        assert_eq!(problems(&json), ["info non_image_objects"], "{class}");
        assert_eq!(json["verdict_code"], "ok", "{class}");
        assert_eq!(json["summary"]["image_file_count"], 6);
        assert!(!asks_for_another_copy(&json));
    }

    // With nothing else, there is no image to check, and nothing wrong.
    let dir = TempDir::new("only-document");
    dir.write("REPORT", &document(PDF));
    let json = doctor(dir.path());
    assert_eq!(json["verdict_code"], "unchecked", "{}", json["verdict"]);
    assert!(!asks_for_another_copy(&json));

    // One that is cut is damaged as any other, and not an image less.
    let mut cut = document(PDF);
    cut.truncate(cut.len() - 6);
    let dir = TempDir::new("cut-document");
    volume(&dir);
    dir.write("REPORT", &cut);
    let json = doctor(dir.path());
    assert_eq!(problems(&json), ["defect damaged_objects"]);
    assert_eq!(json["summary"]["image_file_count"], 6);
}

/// Of a damaged image that does not say its series, that is said, and which
/// file it is.
#[test]
fn a_damaged_image_without_a_series_says_so() {
    let dir = TempDir::new("no-series");
    volume(&dir);
    let mut nothing = file_meta(TS_EXPLICIT_LE);
    nothing.extend(explicit_elem(TAG_MODALITY, "CS", b"CT"));
    nothing.extend(explicit_elem(TAG_ROWS, "US", &8u16.to_le_bytes()));
    dir.write("Z/ODD", &nothing);
    for (lang, expected) in [
        ("en", "It is not known which series it belongs to."),
        ("es", "No se sabe de qué serie es."),
        ("fr", "On ne sait pas de quelle série il s'agit."),
        ("de", "Die zugehörige Serie ist nicht bekannt."),
        ("pt", "Não se sabe de que série é."),
        ("it", "Non si sa di quale serie sia."),
    ] {
        let json = doctor_with(dir.path(), &["--lang", lang]);
        let found = json["issues"][0]["message"].as_str().unwrap();
        assert!(found.ends_with(&format!(". {expected}")), "{found}");
        assert_eq!(json["file_issues"].as_array().unwrap().len(), 1);
    }
    let json = doctor(dir.path());
    assert_defect(&json, "corrupt_files");
    // Without its name, unless it is asked for.
    assert!(json["file_issues"][0].get("file").is_none(), "{json}");
    let html = html_of(dir.path(), "es", &[]);
    let (_, technical) = html.split_once("Detalles técnicos").unwrap();
    assert!(technical.contains("archivo 7: Está dañado."), "{technical}");
    let html = html_of(dir.path(), "es", &["--show-free-text"]);
    assert!(html.contains("<code>Z/ODD</code>: Está dañado."), "{html}");

    // And when two are, in plural.
    dir.write("Z/ODD2", &nothing);
    let json = doctor_with(dir.path(), &["--lang", "es"]);
    let found = json["issues"][0]["message"].as_str().unwrap();
    assert!(found.ends_with(" No se sabe de qué series son."), "{found}");
}

/// The report of a copy where nothing opens has no pictures of anybody.
#[test]
fn a_report_without_pictures_does_not_say_it_has_them() {
    let dir = TempDir::new("only-shells");
    dir.write("A/IM0", &shell(CT_CLASS, "2", 0, false));
    let html = html_of(dir.path(), "es", &[]);
    assert!(!html.contains("contiene imágenes del paciente"), "{html}");
    assert!(!html.contains("miniaturas"), "{html}");
    assert!(html.contains("No se escriben nombres"), "{html}");
    volume(&dir);
    let html = html_of(dir.path(), "es", &[]);
    assert!(html.contains("contiene imágenes del paciente"), "{html}");
    assert!(html.contains("miniaturas"), "{html}");
}

/// A copy that is well says nothing of all this.
#[test]
fn a_healthy_copy_has_no_list_of_files() {
    let dir = TempDir::new("healthy");
    volume(&dir);
    let json = doctor(dir.path());
    assert_healthy(&json);
    assert!(json.get("file_issues").is_none(), "{json}");
}

/// After the third, a study has its name and what it is in sight, and its
/// series behind something that says that there is more.
#[test]
fn a_folded_study_is_not_an_empty_heading() {
    let dir = TempDir::new("many-studies");
    for study in 0..5 {
        for series in 0..=study % 2 {
            let mut spec = slice("1", 0);
            spec.series_uid = format!("1.2.3.98{study}.{series}");
            spec.extra_elements.clear();
            let uid = format!("1.2.3.98{study}");
            tag_study_and_identity(&mut spec, &uid, "ORIGINAL\\PRIMARY", "A^B", "ID-A");
            dir.write(&format!("S{study}/IM{series}"), &image_bytes(&spec));
        }
    }
    for (lang, study, one, two) in [
        ("en", "Study", "See the series", "See the 2 series"),
        ("es", "Estudio", "Ver la serie", "Ver las 2 series"),
        ("fr", "Examen", "Voir la série", "Voir les 2 séries"),
        (
            "de",
            "Untersuchung",
            "Die Serie ansehen",
            "Die 2 Serien ansehen",
        ),
        ("pt", "Exame", "Ver a série", "Ver as 2 séries"),
        ("it", "Esame", "Vedi la serie", "Vedi le 2 serie"),
    ] {
        let html = html_of(dir.path(), lang, &[]);
        for number in 1..=5 {
            let heading = format!("<h3>{study} {number}</h3><p class=\"muted\">");
            assert!(html.contains(&heading), "{lang} {number}: {html}");
        }
        let of = |number: usize| {
            let (_, rest) = html
                .split_once(&format!("<h3>{study} {number}</h3>"))
                .unwrap();
            rest.split("<h3>").next().unwrap().to_string()
        };
        assert!(of(4).contains(&format!("<summary>{two}</summary>")));
        assert!(of(5).contains(&format!("<summary>{one}</summary>")));
        assert!(of(3).contains("<article") && !of(3).contains("<details"));
        let four = of(4);
        let (seen, _) = four.split_once("<details").unwrap();
        assert!(!seen.contains("<article"), "{seen}");
    }
}

/// With one image there is no "images", and nobody has to learn what a slice
/// is to see an X-ray.
#[test]
fn one_image_is_called_one() {
    let dir = TempDir::new("one-image");
    let mut spec = slice("1", 0);
    spec.modality = "DX".to_string();
    dir.write("IM0", &image_bytes(&spec));
    let several = TempDir::new("some-images");
    volume(&several);
    for (lang, one, more, slices) in [
        ("en", "See the image", "See the images", "thin cut"),
        ("es", "Ver la imagen", "Ver las imágenes", "rebanada fina"),
        ("fr", "Voir l&#39;image", "Voir les images", "fine tranche"),
        ("de", "Bild ansehen", "Bilder ansehen", "dünne Scheibe"),
        ("pt", "Ver a imagem", "Ver as imagens", "fatia fina"),
        (
            "it",
            "Vedi l&#39;immagine",
            "Vedi le immagini",
            "fetta sottile",
        ),
    ] {
        let lang = Language::parse(lang).unwrap();
        let page = Open::new(dir.path(), lang).get("report").text();
        assert_eq!(page.matches(&format!(">{one}<")).count(), 2, "{page}");
        assert!(!page.contains(&format!(">{more}<")), "{page}");
        assert!(!page.contains(slices), "{page}");
        let page = Open::new(several.path(), lang).get("report").text();
        assert_eq!(page.matches(&format!(">{more}<")).count(), 2, "{page}");
        assert!(page.contains(slices), "{page}");
    }
}
