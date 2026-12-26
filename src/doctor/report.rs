//! The words of the report: verdict, advice and the text to ask for another
//! copy, which exists only when something is actually wrong.

use super::text::{count, images, sentence};
use super::{Disclaimers, Issue, Language, SeriesReport, Severity, Status, StudyReport};

/// Findings of one kind in more series than this are told as one line.
const MAX_LINES_PER_KIND: usize = 3;

pub(crate) struct Findings<'a> {
    pub(crate) lang: Language,
    pub(crate) status: Status,
    /// Images that open, and images there should be.
    pub(crate) opened: usize,
    pub(crate) total: usize,
    pub(crate) issues: &'a [Issue],
    pub(crate) studies: &'a [StudyReport],
}

impl Findings<'_> {
    fn has(&self, code: &str) -> bool {
        self.issues
            .iter()
            .chain(self.studies.iter().flat_map(|study| &study.issues))
            .any(|issue| issue.code == code)
    }
}

pub(crate) fn disclaimers(lang: Language, show_free_text: bool) -> Disclaimers {
    let text = |es: &str, en: &str| lang.pick(es, en).to_string();
    Disclaimers {
        medical: text(
            "No es un dispositivo médico ni una opinión médica.",
            "Not a medical device or medical advice.",
        ),
        no_interpretation: text(
            "No dice nada sobre su salud: solo comprueba los archivos.",
            "It says nothing about your health: no medical interpretation, it only checks the files.",
        ),
        completeness: text(
            "Si falta una serie entera, o imágenes al principio o al final de una serie, no se puede saber: la integridad total no se puede confirmar.",
            "A whole missing series, or images missing at the start or end of one, cannot be noticed: full completeness cannot be confirmed.",
        ),
        integrity: text(
            "Que una imagen se abra no asegura que esté intacta: DICOM no lleva ninguna suma de comprobación. Busco huecos a cero, que es lo que deja una copia interrumpida o un disco dañado, pero no puedo ver un hueco en una zona que ya era negra, ni datos cambiados por otros.",
            "An image that opens may still not be intact: DICOM carries no checksum. I look for gaps of zeros, which is what an interrupted copy or a bad disc leaves, but I cannot see a gap in an area that was already black, or data replaced by other data.",
        ),
        privacy: if show_free_text {
            text(
                "Se muestran textos, nombres de archivo y UID tal como están en la copia: pueden contener el nombre u otros datos del paciente. No se escriben los campos de nombre, número y fecha de nacimiento.",
                "Free text, file names and UIDs are shown as they are in the copy: they may contain the name or other data of the patient. The fields for name, ID and birth date are not written.",
            )
        } else {
            text(
                "No se escriben nombres, textos ni nombres de archivo.",
                "Names, free text and file names are not written.",
            )
        },
        thumbnails: text(
            "Las miniaturas pueden llevar texto grabado en la propia imagen, como el nombre.",
            "Thumbnails may contain burned-in text, such as the name.",
        ),
    }
}

pub(crate) fn verdict(findings: &Findings<'_>) -> String {
    let lang = findings.lang;
    let studies = findings.studies.len();
    let of_studies = match lang {
        Language::Es if studies > 1 => format!("de los {studies} estudios"),
        Language::Es => "del estudio".to_string(),
        Language::En if studies > 1 => format!("of the {studies} studies"),
        Language::En => "of the study".to_string(),
    };
    let (opened, total) = (findings.opened, findings.total);
    let opens = match (lang, opened) {
        (Language::Es, 1) if total == 1 => format!("Se abre la única imagen {of_studies}"),
        (Language::En, 1) if total == 1 => format!("The only image {of_studies} opens"),
        (Language::Es, 1) => format!("Se abre 1 de {total} imágenes {of_studies}"),
        (Language::En, 1) => format!("1 of {total} images {of_studies} opens"),
        (Language::Es, _) if opened == total => {
            format!("Se abren las {total} imágenes {of_studies}")
        }
        (Language::En, _) if opened == total => format!("All {total} images {of_studies} open"),
        (Language::Es, _) => format!("Se abren {opened} de {total} imágenes {of_studies}"),
        (Language::En, _) => format!("{opened} of {total} images {of_studies} open"),
    };
    match findings.status {
        Status::NoStudies => format!("{}.", findings.status.label(lang)),
        Status::Ok => format!(
            "{} {opens}.",
            lang.pick("No he encontrado problemas.", "I found no problems.")
        ),
        Status::Notice => format!("{opens}."),
        Status::Problem => {
            let lost: usize = findings
                .studies
                .iter()
                .flat_map(|study| &study.series)
                .flat_map(|series| &series.issues)
                .filter(|issue| issue.code == "lost_data")
                .filter_map(|issue| issue.count)
                .sum();
            let lost = match lost {
                0 => String::new(),
                _ => sentence(
                    lang,
                    lost,
                    (
                        ", pero 1 parece haber perdido una parte",
                        ", pero {} parecen haber perdido una parte",
                    ),
                    (
                        ", but 1 seems to have lost a part",
                        ", but {} seem to have lost a part",
                    ),
                ),
            };
            let volumes: Vec<&SeriesReport> = findings
                .studies
                .iter()
                .flat_map(|study| &study.series)
                .filter(|series| series.use_for_3d)
                .collect();
            let affected = volumes.iter().any(|series| series.three_d_affected);
            let good = volumes.iter().any(|series| !series.three_d_affected);
            let three_d = match (affected, good) {
                (true, true) => lang.pick(
                    "; alguna serie puede salir mal en 3D",
                    "; some series may come out wrong in 3D",
                ),
                (true, false) => lang.pick(
                    "; la reconstrucción en 3D puede salir mal",
                    "; the 3D model may come out wrong",
                ),
                (false, _) => "",
            };
            format!("{opens}{lost}{three_d}.")
        }
        Status::Unusable => lang
            .pick(
                "No se abre ninguna imagen del estudio.",
                "No image of the study can be opened.",
            )
            .to_string(),
        Status::Unchecked => lang
            .pick(
                "Trasluz no ha podido abrir las imágenes, pero puede que la copia esté bien.",
                "Trasluz could not open the images, but the copy may be fine.",
            )
            .to_string(),
    }
}

fn series_name(lang: Language, series: &SeriesReport) -> String {
    format!(
        "{} ({})",
        series.plain_name,
        images(lang, series.image_count)
    )
}

/// A finding shared by many series, without numbers.
fn general_message(lang: Language, issue: &Issue) -> String {
    match issue.code {
        "missing_slices" => lang.pick(
            "faltan cortes en medio.",
            "slices are missing in the middle.",
        ),
        "nonstandard_files" => lang.pick(
            "no siguen la norma DICOM; aquí se abren, pero otros programas pueden rechazarlas.",
            "they do not follow the DICOM standard; they open here, but other programs may reject them.",
        ),
        "numbering_gaps" => lang.pick(
            "por la numeración, puede que falten imágenes.",
            "going by the numbers, images may be missing.",
        ),
        "irregular_spacing" => lang.pick(
            "los cortes no están a distancias iguales.",
            "the spacing between slices is irregular.",
        ),
        "truncated_files" => lang.pick("hay imágenes cortadas.", "there are truncated images."),
        "corrupt_files" => lang.pick("hay imágenes dañadas.", "there are corrupt images."),
        "corrupt_frames" => lang.pick(
            "hay imágenes dañadas; las demás de sus archivos se abren.",
            "there are corrupt images; the others in their files open.",
        ),
        "unreadable_files" => lang.pick(
            "hay archivos que no se pueden leer.",
            "there are files that cannot be read.",
        ),
        "lost_data" => lang.pick(
            "hay imágenes que parecen haber perdido una parte.",
            "there are images that seem to have lost a part.",
        ),
        "blank_images" => lang.pick("hay imágenes vacías.", "there are blank images."),
        "no_geometry" => lang.pick(
            "las imágenes no llevan su posición en el cuerpo; no sirven para 3D.",
            "the images carry no position in the body; they are not for 3D.",
        ),
        "lossy_compression" => lang.pick(
            "se guardaron con compresión que pierde detalle.",
            "they were saved with lossy compression.",
        ),
        "unsupported_compression" | "unsupported_image" => lang.pick(
            "usan un formato que Trasluz no sabe leer; puede que estén bien.",
            "they use a format Trasluz cannot read; they may be fine.",
        ),
        "unordered_series" => lang.pick(
            "los archivos se leen, pero no forman una serie ordenada.",
            "the files can be read, but do not form one ordered series.",
        ),
        // The numbers of one series would be wrong for the others.
        _ if issue.count.is_some() => lang.pick(
            "tienen el mismo aviso; mire cada serie.",
            "they share a note; see each series.",
        ),
        _ => return issue.message.clone(),
    }
    .to_string()
}

/// Everything found with this severity, one line each, whatever its number.
pub(crate) fn finding_lines(
    lang: Language,
    issues: &[Issue],
    studies: &[StudyReport],
    severity: Severity,
) -> Vec<String> {
    let mut lines: Vec<String> = issues
        .iter()
        .filter(|issue| issue.severity == severity)
        .map(|issue| issue.message.clone())
        .collect();
    let mut codes: Vec<&'static str> = Vec::new();
    // Name, number of images, whether it is a whole study, finding.
    let mut found: Vec<(String, usize, bool, &Issue)> = Vec::new();
    for (index, study) in studies.iter().enumerate() {
        let study_name = match lang {
            Language::Es => format!("Estudio {}", index + 1),
            Language::En => format!("Study {}", index + 1),
        };
        let several = studies.len() > 1;
        let of_study = study.issues.iter().map(|issue| {
            let name = if several {
                study_name.clone()
            } else {
                String::new()
            };
            (name, study.image_count, true, issue)
        });
        let of_series = study.series.iter().flat_map(|series| {
            let name = series_name(lang, series);
            let name = if several {
                format!("{study_name}, {name}")
            } else {
                name
            };
            series
                .issues
                .iter()
                .map(move |issue| (name.clone(), series.image_count, false, issue))
        });
        for entry in of_study.chain(of_series) {
            if entry.3.severity == severity {
                if !codes.contains(&entry.3.code) {
                    codes.push(entry.3.code);
                }
                found.push(entry);
            }
        }
    }
    for code in codes {
        let same: Vec<_> = found
            .iter()
            .filter(|(.., issue)| issue.code == code)
            .collect();
        if same.len() <= MAX_LINES_PER_KIND {
            lines.extend(same.iter().map(|(name, .., issue)| match name.as_str() {
                "" => issue.message.clone(),
                name => format!("{name}: {}", issue.message),
            }));
        } else {
            let total = same.iter().map(|(_, images, ..)| images).sum();
            let (_, _, whole_study, issue) = same[0];
            let group = if *whole_study {
                count(
                    lang,
                    same.len(),
                    ("estudio", "estudios"),
                    ("study", "studies"),
                )
            } else {
                count(lang, same.len(), ("serie", "series"), ("series", "series"))
            };
            lines.push(format!(
                "{group} ({}): {}",
                images(lang, total),
                general_message(lang, issue)
            ));
        }
    }
    lines
}

pub(crate) fn what_to_do(findings: &Findings<'_>) -> Vec<String> {
    let lang = findings.lang;
    let mut advice = Vec::new();
    let mut add = |es: &str, en: &str| advice.push(lang.pick(es, en).to_string());
    match findings.status {
        Status::Unchecked => add(
            "Pruebe a abrir la copia con otro programa (vea más abajo) antes de pedir otra.",
            "Try opening the copy with another program (see below) before asking for a new one.",
        ),
        Status::Problem | Status::Unusable => {
            if findings.has("multiple_patients") {
                add(
                    "Hay imágenes de otra persona: no comparta esta copia y avise a quien se la dio.",
                    "There are images of someone else: do not share this copy and tell whoever gave it to you.",
                );
            }
            if findings.has("unreadable_files") || findings.has("media_read_problem") {
                add(
                    "Si es un disco, límpielo y pruebe otra vez, o pruebe en otro ordenador.",
                    "If it is a disc, clean it and try again, or try another computer.",
                );
            }
            add(
                "Pida otra copia a la clínica u hospital que se la dio. Puede enviar este texto:",
                "Ask the clinic or hospital that gave it to you for another copy. You can send this text:",
            );
        }
        Status::Ok | Status::Notice | Status::NoStudies => {}
    }
    advice
}

pub(crate) fn request_text(findings: &Findings<'_>) -> String {
    let lang = findings.lang;
    let problems = finding_lines(lang, findings.issues, findings.studies, Severity::Defect);
    if problems.is_empty() || findings.status == Status::NoStudies {
        return String::new();
    }
    let problems = format!("- {}", problems.join("\n- "));
    match lang {
        Language::Es => format!(
            "Asunto: Necesito otra copia de mi prueba de imagen

Hola:

La copia que me dieron de mi prueba no está bien. ¿Pueden darme otra completa, en un disco nuevo o para descargar?

Nombre: ____________________
Fecha de la prueba: ____________________

Qué le pasa a la copia:
{problems}

Para su equipo técnico: por favor, exporten todos los archivos DICOM originales, con su DICOMDIR si va en un disco.

Gracias."
        ),
        Language::En => format!(
            "Subject: I need another copy of my imaging study

Hello,

The copy of my study you gave me is not right. Could you give me another complete one, on a new disc or as a download?

Name: ____________________
Date of the study: ____________________

What is wrong with the copy:
{problems}

For your technical team: please export all the original DICOM files, with their DICOMDIR if they go on a disc.

Thank you."
        ),
    }
}

pub(crate) fn how_to_view(findings: &Findings<'_>, has_viewer: bool) -> Vec<String> {
    let lang = findings.lang;
    if findings.opened == 0 && findings.status != Status::Unchecked {
        return Vec::new();
    }
    let mut advice = Vec::new();
    let mut add = |es: &str, en: &str| advice.push(lang.pick(es, en).to_string());
    add(
        "Este informe solo enseña una muestra de cada serie. Para ver todas las imágenes hace falta un visor.",
        "This report only shows a sample of each series. To see all the images you need a viewer.",
    );
    if has_viewer {
        add(
            "La copia trae programas; suele ser su propio visor. Si se fía de quien se la dio, es lo más sencillo: ábralo en un ordenador con Windows.",
            "The copy includes programs, usually its own viewer. If you trust who gave it to you, that is the simplest way: open it on a Windows computer.",
        );
    }
    add(
        "Visores gratuitos para uso personal: MicroDicom (Windows) y Weasis (Windows, Mac y Linux). Instale uno y abra con él esta misma carpeta; si es un ZIP, descomprímalo antes.",
        "Viewers that are free for personal use: MicroDicom (Windows) and Weasis (Windows, Mac and Linux). Install one and open this same folder with it; if it is a ZIP, extract it first.",
    );
    let volumes = findings
        .studies
        .iter()
        .flat_map(|study| &study.series)
        .filter(|series| series.use_for_3d)
        .count();
    if volumes > 0 {
        advice.push(sentence(
            lang,
            volumes,
            (
                "Para trabajar en 3D: 3D Slicer (gratuito), con la serie de tipo «Volumen 3D».",
                "Para trabajar en 3D: 3D Slicer (gratuito), con la serie marcada como «Mejor para 3D».",
            ),
            (
                "To work in 3D: 3D Slicer (free), with the series of type “3D volume”.",
                "To work in 3D: 3D Slicer (free), with the series marked “Best for 3D”.",
            ),
        ));
    }
    advice
}
