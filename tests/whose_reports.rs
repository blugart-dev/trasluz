//! A report, a PDF or a model of another person among the images of somebody. It
//! is told as when the images are of two people, and it is never said who.

mod common;

use std::path::Path;

use common::cli::{dir_arg, trasluz, was_done};
use common::doctor::*;
use common::mcp::{Session, content_json};
use common::viewer::Open;
use common::*;
use serde_json::{Value, json};
use trasluz::doctor::Language;

const STUDY: &str = "1.2.3.940";
const SR: &str = "88.33";
const PDF: &str = "104.1";
const STL: &str = "104.3";
const SEGMENTATION: &str = "66.4";
const PLAN: &str = "481.5";

const ANOTHER: &str = "defect objects_of_another_patient";
const UNCLEAR: &str = "notice objects_identity_unclear";
const NORMAL: &str = "info non_image_objects";

const LANGUAGES: [&str; 6] = ["en", "es", "fr", "de", "pt", "it"];
const SECRETS: [&str; 6] = ["GARCIA", "ANA", "PEREZ", "LUIS", "19800101", "ID-"];

/// Name, number and birth date.
type Who = (&'static str, &'static str, &'static str);

const ANA: Who = ("GARCIA LOPEZ^ANA", "ID-A", "19800101");
const LUIS: Who = ("PEREZ^LUIS", "ID-B", "19500505");
const EVA: Who = ("RUIZ^EVA", "ID-C", "19700707");
const NOBODY: Who = ("", "", "");

fn identity((name, id, birth): Who) -> [(Tag, &'static str, &'static str); 3] {
    [
        (TAG_PATIENT_NAME, "PN", name),
        (TAG_PATIENT_ID, "LO", id),
        (TAG_PATIENT_BIRTH_DATE, "DA", birth),
    ]
}

/// A small CT in a folder of its own.
fn images(dir: &TempDir, folder: &str, study: &str, who: Who) {
    for at in 0..6 {
        let pixels = (0..64).map(|p| p * 10 + at).collect();
        let series = format!("{study}.1");
        let mut spec = slice_spec(&series, 8, 8, pixels, [0.0, 0.0, f64::from(at)]);
        spec.instance_number = at + 1;
        add_text(&mut spec, TAG_STUDY_UID, "UI", study);
        add_text(&mut spec, TAG_IMAGE_TYPE, "CS", "ORIGINAL\\PRIMARY");
        for (tag, vr, text) in identity(who) {
            add_text(&mut spec, tag, vr, text);
        }
        dir.write(&format!("{folder}/IM{at}"), &image_bytes(&spec));
    }
}

/// The data set of a file that is not an image.
fn data_set(class: &str, study: &str, who: Who, implicit: bool) -> Vec<u8> {
    let class = format!("1.2.840.10008.5.1.4.1.1.{class}");
    let series = format!("{study}.9");
    let mut texts = vec![((0x0008, 0x0016), "UI", class.as_str())];
    texts.push((TAG_MODALITY, "CS", "OT"));
    texts.extend(identity(who));
    if !study.is_empty() {
        texts.push((TAG_STUDY_UID, "UI", study));
        texts.push((TAG_SERIES_UID, "UI", &series));
    }
    texts.push((TAG_INSTANCE_NUMBER, "IS", "1"));
    let one = |(tag, vr, text): (Tag, &str, &str)| match implicit {
        true => implicit_elem(tag, text.as_bytes()),
        false => explicit_elem(tag, vr, text.as_bytes()),
    };
    texts.into_iter().flat_map(one).collect()
}

fn report(class: &str, study: &str, who: Who) -> Vec<u8> {
    let mut out = file_meta(TS_EXPLICIT_LE);
    out.extend(data_set(class, study, who, false));
    out
}

/// The images of Ana, with this file next to them.
fn ana_with(file: &[u8]) -> TempDir {
    let dir = TempDir::new("whose-reports");
    images(&dir, "CT", STUDY, ANA);
    dir.write("REPORT", file);
    dir
}

fn html_of(path: &Path, extra: &[&str]) -> (String, String) {
    let out = TempDir::new("whose-reports-out");
    let page = out.path().join("report.html");
    let [path, page_arg] = [path, &page].map(dir_arg);
    let mut args = vec!["doctor".to_string(), path, "--out".to_string(), page_arg];
    args.extend(extra.iter().map(|one| one.to_string()));
    let output = trasluz(&args);
    assert!(was_done(&output));
    let said = String::from_utf8(output.stderr).unwrap();
    (std::fs::read_to_string(page).unwrap(), said)
}

#[track_caller]
fn no_secrets(text: &str) {
    // Pictures in base 64 may have any letters.
    let mut pieces = text.split("base64,");
    let mut plain = pieces.next().unwrap_or("").to_string();
    for piece in pieces {
        plain.push_str(piece.trim_start_matches(|ch: char| {
            ch.is_ascii_alphanumeric() || matches!(ch, '+' | '/' | '=')
        }));
    }
    for secret in SECRETS {
        assert!(!plain.contains(secret), "{secret} in {plain}");
    }
}

/// The messages of the findings about whose these files are.
fn messages(json: &Value) -> Vec<String> {
    let of_studies = json["studies"].as_array().unwrap().iter();
    let lists = of_studies.map(|study| &study["issues"]);
    lists
        .chain([&json["issues"]])
        .flat_map(|list| list.as_array().unwrap())
        .filter(|issue| {
            let code = issue["code"].as_str().unwrap();
            code == "objects_of_another_patient" || code == "objects_identity_unclear"
        })
        .map(|issue| issue["message"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_report_of_another_person_is_a_defect_of_the_copy() {
    for class in [SR, PDF, STL, SEGMENTATION, PLAN] {
        let dir = ana_with(&report(class, STUDY, LUIS));
        let json = doctor(dir.path());
        // Nor is it said that the file is normal.
        assert_eq!(problems(&json), [ANOTHER], "{class}");
        assert_eq!(json["verdict_code"], "problem");
        // The images are still of one person, and all of them open.
        assert!(json.get("patients").is_none(), "{json}");
        assert_eq!(json["summary"]["open_image_count"], 6);
        assert_eq!(json["summary"]["image_file_count"], 6);
        let study = &json["studies"][0];
        assert_eq!(study["identity_inconsistent"], true);
        assert_eq!(
            study["identity_inconsistent_fields"],
            json!(["patient_name", "patient_id", "patient_birth_date"])
        );
        assert_eq!(study["issues"][0]["count"], 1);
        assert_eq!(study["issues"][0]["severity"], "defect");
        // Which one it is, without its name unless it is asked for.
        assert_eq!(study["file_issues"].as_array().unwrap().len(), 1);
        assert_eq!(study["file_issues"][0]["label"], "archivo 7");
        assert!(study["file_issues"][0].get("file").is_none());
        no_secrets(&json.to_string());
    }
}

#[test]
fn it_is_told_in_every_language_and_never_who() {
    let one = ana_with(&report(PDF, STUDY, LUIS));
    let two = ana_with(&report(PDF, STUDY, LUIS));
    two.write("REPORT2", &report(SR, STUDY, EVA));
    let doubtful = ana_with(&report(
        PDF,
        STUDY,
        ("GARCIA LOPEZ^ANA", "ID-9", "19800101"),
    ));
    for (lang, alone, several, doubt) in [
        (
            "en",
            "1 file that is not an image (a report or annotations) is of another patient than the images (differing: patient name, patient ID, date of birth).",
            "2 files that are not images (reports or annotations) are of another patient than the images (differing: patient name, patient ID, date of birth).",
            "The patient data of 1 file that is not an image (a report or annotations) differ from those of the images (patient ID). It may be one person written in two ways, or two people; check it.",
        ),
        (
            "es",
            "1 archivo que no es una imagen (un informe o unas marcas) es de otro paciente que las imágenes (cambia: nombre, número de paciente, fecha de nacimiento).",
            "2 archivos que no son imágenes (informes o marcas) son de otro paciente que las imágenes (cambia: nombre, número de paciente, fecha de nacimiento).",
            "Los datos del paciente de 1 archivo que no es una imagen (un informe o unas marcas) no coinciden con los de las imágenes (número de paciente). Puede ser la misma persona, escrita de dos maneras, o dos personas; compruébelo.",
        ),
        (
            "fr",
            "1 fichier qui n'est pas une image",
            "2 fichiers qui ne sont pas des images",
            "1 fichier qui n'est pas une image",
        ),
        (
            "de",
            "1 Datei, die kein Bild ist",
            "2 Dateien, die keine Bilder sind",
            "1 Datei, die kein Bild ist",
        ),
        (
            "pt",
            "1 arquivo que não é uma imagem",
            "2 arquivos que não são imagens",
            "1 arquivo que não é uma imagem",
        ),
        (
            "it",
            "1 file che non è un'immagine",
            "2 file che non sono immagini",
            "1 file che non è un'immagine",
        ),
    ] {
        let mut seen = Vec::new();
        for (dir, expected) in [(&one, alone), (&two, several), (&doubtful, doubt)] {
            let json = doctor_with(dir.path(), &["--lang", lang]);
            let told = messages(&json);
            assert_eq!(told.len(), 1, "{told:?}");
            assert!(told[0].contains(expected), "{lang}: {}", told[0]);
            let (html, said) = html_of(dir.path(), &["--lang", lang]);
            assert!(html.contains(&esc(&told[0])), "{lang}: {html}");
            let page = Open::new(dir.path(), Language::parse(lang).unwrap()).page();
            assert!(page.contains(&esc(&told[0])), "{lang}: {page}");
            for text in [&json.to_string(), &html, &said, &page] {
                no_secrets(text);
            }
            seen.push(json);
        }
        // What to do is said of a report, and not of images that are not there.
        let advice = seen[0]["what_to_do"][0].as_str().unwrap().to_string();
        let with_images = TempDir::new("whose-reports-images");
        images(&with_images, "A", STUDY, ANA);
        images(&with_images, "B", "1.2.3.941", LUIS);
        let of_images = doctor_with(with_images.path(), &["--lang", lang]);
        assert_eq!(seen[0]["what_to_do"].as_array().unwrap().len(), 2);
        assert_ne!(of_images["what_to_do"][0], advice.as_str(), "{lang}");
        // Whoever made the copy is told too, but not of a mere doubt.
        let request = seen[0]["request_text"].as_str().unwrap();
        assert!(request.contains(&messages(&seen[0])[0]), "{request}");
        assert!(!asks_for_another_copy(&seen[2]));
    }
    // Neither when the texts and the names of the files are asked for.
    let json = doctor_with(one.path(), &["--show-free-text"]);
    no_secrets(&json.to_string());
    assert_eq!(json["studies"][0]["file_issues"][0]["file"], "REPORT");
}

/// As in the HTML of the reports.
fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('\'', "&#39;")
}

/// The same rules as between images.
#[test]
fn spelling_is_not_another_person_and_a_doubt_is_told_as_one() {
    for (who, in_study, apart) in [
        (ANA, NORMAL, NORMAL),
        (("García López^Ana", "ID-A", ""), NORMAL, NORMAL),
        (("ana garcia lopez", " id-a", "19800101"), NORMAL, NORMAL),
        (("GARCIA LOPEZ^ANA", "", ""), NORMAL, NORMAL),
        (("", "ID-A", ""), NORMAL, NORMAL),
        (("GARCIA^ANA", "ID-A", "19800101"), UNCLEAR, UNCLEAR),
        (("GARCIA LOPEZ^ANA", "HOSP-9", "19800101"), UNCLEAR, UNCLEAR),
        // The birth date alone is of many: enough inside a study, not outside.
        (("", "", "19800101"), NORMAL, UNCLEAR),
        (NOBODY, NORMAL, UNCLEAR),
        (("Anonymous", "0000", "19000101"), NORMAL, UNCLEAR),
        (LUIS, ANOTHER, ANOTHER),
        (("", "ID-B", ""), ANOTHER, ANOTHER),
        (("GARCIA LOPEZ^EVA", "", ""), ANOTHER, ANOTHER),
        (("GARCIA LOPEZ^ANA", "ID-B", "19500505"), ANOTHER, ANOTHER),
    ] {
        for (study, expected) in [(STUDY, in_study), ("1.2.3.949", apart)] {
            let json = doctor(ana_with(&report(PDF, study, who)).path());
            assert_eq!(problems(&json), [expected], "{who:?} in {study}");
            let verdict = match expected {
                ANOTHER => "problem",
                UNCLEAR => "notice",
                _ => "ok",
            };
            assert_eq!(json["verdict_code"], verdict, "{who:?} in {study}");
            // What is of a study here is told there.
            let told = json["studies"][0]["issues"].as_array().unwrap().len();
            let is_there = study == STUDY && expected != NORMAL;
            assert_eq!(told, usize::from(is_there), "{who:?} in {study}");
            assert_eq!(json["studies"][0]["identity_inconsistent"], is_there);
        }
    }
}

/// However it is written, and also if it is damaged.
#[test]
fn it_is_noticed_in_every_way_of_writing_a_file() {
    let implicit = [file_meta(TS_IMPLICIT_LE), data_set(SR, STUDY, LUIS, true)].concat();
    let deflated = [
        file_meta("1.2.840.10008.1.2.1.99"),
        deflate_stored(&data_set(SR, STUDY, LUIS, false)),
    ]
    .concat();
    let bare = data_set(SR, STUDY, LUIS, false);
    for (what, name, bytes) in [
        ("implicit", "REPORT", &implicit),
        ("deflated", "REPORT", &deflated),
        ("no header", "REPORT.dcm", &bare),
        ("no header nor extension", "REPORT", &bare),
    ] {
        let dir = TempDir::new("whose-reports-ways");
        images(&dir, "CT", STUDY, ANA);
        dir.write(name, bytes);
        assert_eq!(problems(&doctor(dir.path())), [ANOTHER], "{what}");
    }

    let mut cut = report(PDF, STUDY, LUIS);
    cut.extend(explicit_elem((0x0042, 0x0011), "OB", b"%PDF-1.4 %%EOF"));
    cut.truncate(cut.len() - 6);
    let json = doctor(ana_with(&cut).path());
    assert_eq!(problems(&json), ["defect damaged_objects", ANOTHER]);

    // And inside a ZIP.
    let dir = ana_with(&report(PDF, STUDY, LUIS));
    let read = |name: &str| std::fs::read(dir.path().join(name)).unwrap();
    let names = ["CT/IM0", "CT/IM1", "CT/IM2", "CT/IM3", "CT/IM4", "CT/IM5"];
    let mut files: Vec<(&str, Vec<u8>)> = names.map(|name| (name, read(name))).to_vec();
    files.push(("REPORT", read("REPORT")));
    let entries: Vec<_> = files
        .iter()
        .map(|(name, bytes)| (*name, &bytes[..], ZipMethod::Deflate))
        .collect();
    let out = TempDir::new("whose-reports-zip");
    let zip = out.write("copy.zip", &zip_bytes(&entries));
    assert_eq!(problems(&doctor(&zip)), [ANOTHER]);
}

/// Each report is compared with the images it goes with.
#[test]
fn with_two_patients_the_reports_of_both_are_theirs() {
    let dir = TempDir::new("whose-reports-two");
    images(&dir, "A", STUDY, ANA);
    images(&dir, "B", "1.2.3.941", LUIS);
    dir.write("R1", &report(PDF, STUDY, ANA));
    dir.write("R2", &report(PDF, "1.2.3.941", LUIS));
    // Of another day, without images here.
    dir.write("R3", &report(SR, "1.2.3.942", LUIS));
    let json = doctor(dir.path());
    assert_eq!(problems(&json), ["defect multiple_patients", NORMAL]);

    // A third person, in a study that is not here.
    dir.write("R4", &report(SR, "1.2.3.943", EVA));
    let json = doctor(dir.path());
    let expected = ["defect multiple_patients", ANOTHER, NORMAL];
    assert_eq!(problems(&json), expected);
    // Copies that go on having images of another person say that first.
    assert_eq!(json["what_to_do"].as_array().unwrap().len(), 2);
    assert_eq!(json["file_issues"].as_array().unwrap().len(), 1);

    // The one of the second, filed with the first.
    let dir = TempDir::new("whose-reports-swapped");
    images(&dir, "A", STUDY, ANA);
    images(&dir, "B", "1.2.3.941", LUIS);
    dir.write("R1", &report(PDF, STUDY, LUIS));
    let json = doctor(dir.path());
    assert_eq!(problems(&json), ["defect multiple_patients", ANOTHER]);
    let issue = &json["studies"][0]["issues"][0];
    assert_eq!(issue["code"], "objects_of_another_patient");
}

/// An image that only has a name does not hide that the report is of somebody
/// else with that name, and what the images already say is not said again.
#[test]
fn what_one_image_does_not_say_another_does() {
    let short = ("GARCIA LOPEZ^ANA", "", "");
    for (who, expected) in [
        (("GARCIA LOPEZ^ANA", "ID-B", "19500505"), ANOTHER),
        (("GARCIA LOPEZ^ANA", "ID-B", "19800101"), UNCLEAR),
        (short, NORMAL),
        (ANA, NORMAL),
    ] {
        let dir = ana_with(&report(PDF, STUDY, who));
        images(&dir, "MORE", STUDY, short);
        let found = problems(&doctor(dir.path()));
        assert!(found.contains(&expected.to_string()), "{who:?}: {found:?}");
        assert_eq!(found.contains(&NORMAL.to_string()), expected == NORMAL);
    }
    // One person with two numbers: the report has one of them.
    let second = ("GARCIA LOPEZ^ANA", "HOSP-9", "19800101");
    let dir = ana_with(&report(PDF, STUDY, second));
    images(&dir, "MORE", STUDY, second);
    let found = problems(&doctor(dir.path()));
    assert!(found.contains(&"notice identity_unclear".to_string()));
    assert!(!found.contains(&UNCLEAR.to_string()), "{found:?}");
}

/// Nothing is said when there is nothing to compare with.
#[test]
fn nothing_is_guessed() {
    // The images do not say whose they are, and nothing is against the report.
    let dir = TempDir::new("whose-reports-unnamed");
    images(&dir, "CT", STUDY, NOBODY);
    dir.write("REPORT", &report(PDF, STUDY, ANA));
    assert_eq!(problems(&doctor(dir.path())), [NORMAL]);
    // Of another study, it is not known.
    dir.write("REPORT", &report(PDF, "1.2.3.949", ANA));
    assert_eq!(problems(&doctor(dir.path())), [UNCLEAR]);

    // The images of its study do not say it, but those of another do.
    for (who, expected) in [(ANA, NORMAL), (NOBODY, NORMAL), (LUIS, ANOTHER)] {
        let dir = TempDir::new("whose-reports-half");
        images(&dir, "A", STUDY, NOBODY);
        images(&dir, "B", "1.2.3.941", ANA);
        dir.write("REPORT", &report(PDF, STUDY, who));
        let json = doctor(dir.path());
        let found = problems(&json);
        for code in [NORMAL, ANOTHER, UNCLEAR] {
            let told = found.contains(&code.to_string());
            assert_eq!(told, code == expected, "{who:?}: {found:?}");
        }
        // It was compared with the images of the copy, and is told there.
        let files = json["file_issues"].as_array().map_or(0, Vec::len);
        assert_eq!(files, usize::from(expected == ANOTHER));
    }

    // A protocol or a layout is of nobody and of no study.
    let dir = ana_with(&report("200.1", "", NOBODY));
    assert_eq!(problems(&doctor(dir.path())), [NORMAL]);
    // But one with a name is of somebody.
    let dir = ana_with(&report("200.1", "", LUIS));
    assert_eq!(problems(&doctor(dir.path())), [ANOTHER]);

    // Without images there are none to compare it with.
    let dir = TempDir::new("whose-reports-alone");
    dir.write("REPORT", &report(PDF, STUDY, ANA));
    let json = doctor(dir.path());
    assert_eq!(json["verdict_code"], "unchecked");
    assert_eq!(problems(&json), [NORMAL, "notice no_images"]);
}

/// The number of a report of somebody else says nothing of the images.
#[test]
fn it_does_not_fill_a_hole_in_the_numbers() {
    let shot = |number: i32| {
        let mut spec = ImageSpec::new("1.2.3.940.1", 8, 8, (0..64).collect());
        spec.modality = "DX".to_string();
        spec.samples[0] = 100 + number;
        spec.instance_number = number;
        add_text(&mut spec, TAG_STUDY_UID, "UI", STUDY);
        for (tag, vr, text) in identity(ANA) {
            add_text(&mut spec, tag, vr, text);
        }
        image_bytes_with_tag_replacements(&spec, &[(TAG_IPP, vec![]), (TAG_IOP, vec![])])
    };
    let with = |who: Who| {
        let dir = TempDir::new("whose-reports-numbers");
        for number in [2, 3, 4, 5, 6, 7] {
            dir.write(&format!("IM{number}"), &shot(number));
        }
        dir.write("IM9", &shot(9));
        let mut file = file_meta(TS_EXPLICIT_LE);
        let data = data_set(SR, STUDY, who, false);
        file.extend(&data[..data.len() - 10]);
        file.extend(explicit_elem(TAG_INSTANCE_NUMBER, "IS", b"8"));
        dir.write("REPORT", &file);
        problems(&doctor(dir.path()))
    };
    let gap = "notice numbering_gaps".to_string();
    assert!(!with(ANA).contains(&gap));
    let found = with(LUIS);
    assert!(found.contains(&gap), "{found:?}");
}

/// In more studies than are told one by one, it is still said what it is.
#[test]
fn many_studies_with_one_are_told_together() {
    for (who, words) in [
        (LUIS, ["of another patient", "de otro paciente"]),
        (
            ("GARCIA^ANA", "ID-A", ""),
            ["may be of another patient", "pueden ser de otro paciente"],
        ),
    ] {
        let dir = TempDir::new("whose-reports-many");
        for study in ["1.2.3.951", "1.2.3.952", "1.2.3.953", "1.2.3.954"] {
            images(&dir, study, study, ANA);
            dir.write(&format!("{study}/REPORT"), &report(PDF, study, who));
        }
        for (lang, words) in ["en", "es"].into_iter().zip(words) {
            let (html, _) = html_of(dir.path(), &["--lang", lang]);
            let (_, line) = html.split_once("<ul class=\"findings\">").unwrap();
            let (line, _) = line.split_once("</li>").unwrap();
            assert!(line.contains(words), "{line}");
        }
    }
}

/// An assistant gets the same as the command, and no names either.
#[test]
fn the_mcp_server_says_the_same() {
    let root = TempDir::new("whose-reports-mcp");
    images(&root, "copy/CT", STUDY, ANA);
    root.write("copy/PEREZ_LUIS.dcm", &report(PDF, STUDY, LUIS));
    let mut session = Session::start(root.path());
    session.initialize();
    for lang in LANGUAGES {
        let args = json!({"directory": "copy", "lang": lang, "include_html": true});
        let answer = session.call_tool("doctor", args);
        assert!(answer.get("isError").is_none(), "{answer:?}");
        let json = content_json(&answer);
        assert_eq!(problems(&json), [ANOTHER]);
        assert_eq!(json["verdict_code"], "problem");
        assert_eq!(json["studies"][0]["identity_inconsistent"], true);
        no_secrets(&answer.to_string());
    }
    for tool in ["list_series", "list_studies"] {
        let args = json!({"directory": "copy", "recursive": true, "detail": true});
        let args = match tool {
            "list_series" => args,
            _ => json!({"directory": "copy", "detail": true}),
        };
        no_secrets(&session.call_tool(tool, args).to_string());
    }
    session.finish();
}

/// What is saved from a folder has nothing of the report in it.
#[test]
fn it_is_not_saved_with_the_images() {
    let dir = ana_with(&report(SEGMENTATION, STUDY, LUIS));
    std::fs::rename(dir.path().join("REPORT"), dir.path().join("PEREZ_LUIS")).unwrap();
    let out = TempDir::new("whose-reports-nifti");
    let args = ["nifti", &dir_arg(dir.path()), "--all", "--out"].map(String::from);
    let output = trasluz(&[&args[..], &[dir_arg(out.path())]].concat());
    assert!(output.status.success(), "{output:?}");
    no_secrets(&String::from_utf8(output.stdout).unwrap());
    no_secrets(&String::from_utf8(output.stderr).unwrap());
    let saved: Vec<_> = std::fs::read_dir(out.path()).unwrap().collect();
    assert_eq!(saved.len(), 1, "{saved:?}");
}
