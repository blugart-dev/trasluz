//! The study check from a terminal, and without one: a folder, disc or ZIP
//! dropped on the program, or a double click on it.

use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, BufRead, ErrorKind, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::doctor::{
    DoctorOptions, DoctorReport, InputProblem, Language, copy_root, diagnose_path, explain_error,
    render_html_report, to_json,
};
use crate::error::Error;

struct Options {
    lang: Language,
    show_free_text: bool,
    out: Option<PathBuf>,
    json_out: Option<PathBuf>,
}

fn say(lang: Language, es: &str, en: &str) -> Error {
    Error::Localized(lang.pick(es, en).to_string())
}

/// The language asked for, known before anything else can go wrong.
fn asked_language(args: &[OsString]) -> Language {
    let mut previous = "";
    for arg in args.iter().filter_map(|arg| arg.to_str()) {
        let value = ["--lang", "--language"].iter().find_map(|name| {
            if previous == *name {
                Some(arg)
            } else {
                arg.strip_prefix(name)?.strip_prefix('=')
            }
        });
        if let Some(lang) = value.and_then(|value| Language::parse(value).ok()) {
            return lang;
        }
        previous = arg;
    }
    Language::Es
}

fn parse_flag(lang: Language, name: &str, value: Option<&str>) -> Result<bool, Error> {
    match value
        .map(|value| value.trim().to_ascii_lowercase())
        .as_deref()
    {
        None | Some("true" | "1" | "yes" | "on") => Ok(true),
        Some("false" | "0" | "no" | "off") => Ok(false),
        Some(_) => Err(say(
            lang,
            &format!("La opción --{name} solo admite «true» o «false»."),
            &format!("Option --{name} takes only “true” or “false”."),
        )),
    }
}

fn parse_options(args: &[OsString]) -> Result<Options, Error> {
    let lang = asked_language(args);
    let mut options = Options {
        lang,
        show_free_text: false,
        out: None,
        json_out: None,
    };
    let mut lang_seen = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy();
        let Some(option) = text.strip_prefix("--").filter(|name| !name.is_empty()) else {
            return Err(say(
                lang,
                &format!(
                    "No entiendo «{text}». Si es una ruta con espacios, póngala entre comillas."
                ),
                &format!(
                    "I do not understand “{text}”. If it is a path with spaces, put it in quotes."
                ),
            ));
        };
        let (name, inline) = match option.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (option, None),
        };
        let mut value = || match inline {
            Some(value) => Ok(OsString::from(value)),
            None => args
                .next()
                .filter(|next| !next.to_string_lossy().starts_with("--"))
                .cloned()
                .ok_or_else(|| {
                    say(
                        lang,
                        &format!("Falta el valor de la opción --{name}."),
                        &format!("Option --{name} needs a value."),
                    )
                }),
        };
        let repeated = match name {
            "show-free-text" | "expose-free-text" | "allow-free-text" | "include-free-text"
            | "free-text" | "show-real-text" | "show-private-text" | "show-paths" => {
                options.show_free_text = parse_flag(lang, name, inline)?;
                false
            }
            "lang" | "language" => {
                let value = value()?;
                options.lang = Language::parse(&value.to_string_lossy()).map_err(|_| {
                    say(
                        lang,
                        "La opción --lang solo admite «es» o «en».",
                        "Option --lang takes only “es” or “en”.",
                    )
                })?;
                std::mem::replace(&mut lang_seen, true)
            }
            "out" | "html" | "report" => options.out.replace(value()?.into()).is_some(),
            "json-out" | "json" | "json-file" => {
                options.json_out.replace(value()?.into()).is_some()
            }
            _ => {
                return Err(say(
                    lang,
                    &format!("No existe la opción --{name}."),
                    &format!("There is no option --{name}."),
                ));
            }
        };
        if repeated {
            return Err(say(
                lang,
                &format!("La opción --{name} está repetida."),
                &format!("Option --{name} is repeated."),
            ));
        }
    }
    Ok(options)
}

/// The user's own folder for reports, if the system names one.
fn report_folder(lang: Language) -> Option<PathBuf> {
    let from = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    let home = |rest: &str| from("HOME").map(|home| PathBuf::from(home).join(rest));
    let base = if cfg!(windows) {
        from("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home("Library/Application Support")
    } else {
        from("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| home(".local/share"))
    };
    base.filter(|base| base.is_absolute())
        .map(|base| base.join("trasluz").join(lang.pick("informes", "reports")))
}

/// Options for a file only its owner can read; reports show the patient.
/// (On Windows the user's folders are already private.)
fn private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

fn private_folders() -> DirBuilder {
    #[allow(unused_mut)]
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
}

/// Writes where the user said. An existing file keeps its permissions.
fn write_to(path: &Path, text: &str) -> io::Result<()> {
    let mut file = private_file().create(true).truncate(true).open(path)?;
    file.write_all(text.as_bytes())
}

/// Whether something created at `folder` would end up on the copy.
fn is_on_copy(folder: &Path, input: &Path) -> io::Result<bool> {
    let input = copy_root(input);
    let existing = folder.ancestors().find(|parent| parent.exists());
    let existing = fs::canonicalize(existing.ok_or(ErrorKind::NotFound)?)?;
    Ok(existing.starts_with(fs::canonicalize(input)?))
}

fn save_new(folder: &Path, lang: Language, html: &str) -> io::Result<PathBuf> {
    let name = lang.pick("informe", "report");
    let mut number = fs::read_dir(folder)?.count() + 1;
    loop {
        let path = folder.join(format!("{name}-{number}.html"));
        match private_file().create_new(true).open(&path) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(html.as_bytes()) {
                    // Half a report is worse than none.
                    drop(file);
                    let _ = fs::remove_file(&path);
                    return Err(error);
                }
                return Ok(path);
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

/// Saves in the user's folder or, failing that, in a new temporary one: never
/// on the folder or disc being checked.
fn save_report(input: &Path, lang: Language, html: &str) -> io::Result<PathBuf> {
    if let Some(folder) = report_folder(lang)
        && !is_on_copy(&folder, input)?
        && private_folders().recursive(true).create(&folder).is_ok()
        && let Ok(path) = save_new(&folder, lang, html)
    {
        return Ok(path);
    }
    // Others may write in the temporary folder: only a folder that did not
    // exist, with a name nobody can guess, is sure to be ours.
    let number = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), 0u8);
    let folder = std::env::temp_dir().join(format!("trasluz-{number:016x}"));
    if is_on_copy(&folder, input)? {
        return Err(ErrorKind::PermissionDenied.into());
    }
    private_folders().create(&folder)?;
    save_new(&folder, lang, html)
}

fn cannot_save(lang: Language) -> Error {
    Error::Localized(InputProblem::CannotSaveReport.message(lang).to_string())
}

fn check(input: &Path, options: &Options) -> Result<(DoctorReport, PathBuf), Error> {
    let lang = options.lang;
    let mut doctor = DoctorOptions::new(lang, options.show_free_text);
    doctor.progress = true;
    let report = diagnose_path(input, &doctor)
        .map_err(|error| Error::Localized(explain_error(&error, lang)))?;
    let html = render_html_report(&report);
    let path = match &options.out {
        Some(path) => write_to(path, &html).map(|()| path.clone()),
        None => save_report(input, lang, &html),
    };
    Ok((report, path.map_err(|_| cannot_save(lang))?))
}

/// Messages for a person go to stderr; stdout is for data.
fn tell(text: &str) {
    let _ = writeln!(io::stderr(), "{text}");
}

fn tell_result(lang: Language, report: &DoctorReport, path: &Path) {
    let limits = match report.summary.open_image_count {
        0 => String::new(),
        _ => format!("\n{}", report.disclaimers.integrity),
    };
    tell(&format!(
        "\n{}{limits}\n\n{}\n  {}\n{}",
        report.summary.headline,
        lang.pick("Informe guardado en:", "Report saved in:"),
        path.display(),
        lang.pick(
            "Contiene imágenes del paciente: guárdelo y compártalo como un documento médico.",
            "It contains images of the patient: keep and share it as a medical document."
        )
    ));
}

/// `trasluz doctor <path> [options]`.
pub(super) fn command(args: &[OsString]) -> Result<(), Error> {
    let lang = asked_language(args);
    let Some((input, rest)) = args
        .split_first()
        .filter(|(input, _)| !input.to_string_lossy().starts_with("--"))
    else {
        return Err(say(
            lang,
            "Diga qué quiere comprobar: trasluz doctor <carpeta, disco o ZIP>",
            "Say what to check: trasluz doctor <folder, disc or ZIP> --lang en",
        ));
    };
    let options = parse_options(rest)?;
    let (report, path) = check(&clean_path(input), &options)?;
    let json = to_json(&report)?;
    if let Some(json_path) = &options.json_out {
        write_to(json_path, &format!("{json}\n")).map_err(|_| cannot_save(options.lang))?;
    } else if !io::stdout().is_terminal() {
        super::write_stdout_line(&json)?;
    }
    if options.out.is_none() || io::stdout().is_terminal() {
        tell_result(options.lang, &report, &path);
    }
    Ok(())
}

/// Undoes what consoles do to dropped paths: quotes around them, and the
/// stray one Windows leaves when a quoted path ends in a backslash (`"D:\"`).
fn clean_path(raw: &OsStr) -> PathBuf {
    let Some(text) = raw.to_str() else {
        return raw.into();
    };
    if cfg!(not(windows)) && Path::new(raw).exists() {
        return raw.into();
    }
    let text = text.trim().trim_matches('"').trim();
    match text.as_bytes() {
        [drive, b':'] if drive.is_ascii_alphabetic() => PathBuf::from(format!("{text}\\")),
        _ => PathBuf::from(text),
    }
}

fn looks_like_path(arg: &OsStr) -> bool {
    let path = clean_path(arg);
    !path.as_os_str().is_empty()
        && (path.exists()
            || path
                .to_string_lossy()
                .contains(['/', '\\', ':', '.', '"', ' ']))
}

/// Whether the program was started by hand, with no command: by dropping
/// something on it or with a double click.
pub fn started_by_hand(args: &[OsString]) -> bool {
    match args.first() {
        None => true,
        Some(first) => {
            let text = first.to_string_lossy();
            match text.strip_prefix("--") {
                Some(option) => option.starts_with("lang"),
                None => !super::is_command(&text) && looks_like_path(first),
            }
        }
    }
}

fn open_in_browser(path: &Path) -> bool {
    if std::env::var_os("TRASLUZ_NO_BROWSER").is_some_and(|value| !value.is_empty()) {
        return true;
    }
    // Full paths, so that nothing next to the study is run instead.
    let opener = if cfg!(windows) {
        std::env::var_os("SystemRoot").map(|root| PathBuf::from(root).join("explorer.exe"))
    } else if cfg!(target_os = "macos") {
        Some("/usr/bin/open".into())
    } else {
        Some("xdg-open".into())
    };
    opener.is_some_and(|opener| {
        Command::new(opener)
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    })
}

fn check_and_open(input: &Path, options: &Options) -> Result<(), Error> {
    let (report, path) = check(input, options)?;
    tell_result(options.lang, &report, &path);
    if !open_in_browser(&path) {
        tell(options.lang.pick(
            "No he podido abrirlo: búsquelo en esa carpeta y haga doble clic.",
            "I could not open it: find it in that folder and double-click it.",
        ));
    }
    Ok(())
}

/// Several arguments are several dropped things, or one path with spaces
/// typed without quotes.
fn dropped_path(lang: Language, paths: &[OsString]) -> Result<PathBuf, Error> {
    if let [only] = paths {
        return Ok(clean_path(only));
    }
    let joined = clean_path(&paths.join(OsStr::new(" ")));
    if joined.exists() {
        return Ok(joined);
    }
    Err(say(
        lang,
        "Ha arrastrado varias cosas. Arrastre solo una: la carpeta, el disco o el ZIP.",
        "You dropped several things. Drop just one: the folder, the disc or the ZIP.",
    ))
}

fn ask_for_copies(options: &Options) -> Result<(), Error> {
    let lang = options.lang;
    tell(lang.pick(
        "Trasluz: compruebe sus imágenes médicas. No es un dispositivo médico.

Este programa comprueba la copia de una prueba médica (TAC, resonancia,
radiografía…) que le dieron en un disco, una carpeta o un ZIP.

Cómo se usa:
  - Arrastre la carpeta, el disco o el ZIP a esta ventana y pulse Intro.
  - O, la próxima vez, suéltelo encima del icono del programa.

No cambia nada en la copia ni envía nada por internet.",
        "Trasluz: check your medical images. Not a medical device.

This program checks the copy of a medical imaging study (CT, MRI, X-ray…)
you were given on a disc, in a folder or as a ZIP.

How to use it:
  - Drag the folder, the disc or the ZIP into this window and press Enter.
  - Or, next time, drop it on the icon of the program.

It changes nothing in the copy and sends nothing over the internet.",
    ));
    let mut last = Err(Error::Usage(format!("missing command\n{}", super::USAGE)));
    let mut line = String::new();
    loop {
        let _ = write!(io::stderr(), "\n> ");
        line.clear();
        if io::stdin().lock().read_line(&mut line).map_err(Error::Io)? == 0 {
            return last;
        }
        let path = clean_path(OsStr::new(&line));
        if path.as_os_str().is_empty() {
            continue;
        }
        last = check_and_open(&path, options);
        if let Err(error) = &last {
            tell(&format!("\n{error}"));
        }
        tell(lang.pick(
            "\nPara comprobar otra copia, arrástrela aquí y pulse Intro. Para terminar, cierre la ventana.",
            "\nTo check another copy, drag it here and press Enter. To finish, close the window.",
        ));
    }
}

/// `trasluz` alone or with something dropped on it.
pub(super) fn by_hand(args: &[OsString]) -> Result<(), Error> {
    let first_option = args
        .iter()
        .position(|arg| arg.to_string_lossy().starts_with("--"))
        .unwrap_or(args.len());
    let (paths, options) = args.split_at(first_option);
    let options = parse_options(options)?;
    if paths.is_empty() {
        ask_for_copies(&options)
    } else {
        check_and_open(&dropped_path(options.lang, paths)?, &options)
    }
}

/// A window opened by a drop closes with the program, taking its messages
/// with it: wait until they have been read.
pub fn wait_before_closing(args: &[OsString]) {
    if !started_by_hand(args) || !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return;
    }
    tell(asked_language(args).pick(
        "\nPulse Intro para cerrar esta ventana.",
        "\nPress Enter to close this window.",
    ));
    let _ = io::stdin().lock().read_line(&mut String::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_paths_lose_their_quotes() {
        for (raw, clean) in [
            ("\"C:\\Mi estudio\"\r\n", "C:\\Mi estudio"),
            ("D:\"", "D:\\"),
            ("D:", "D:\\"),
            ("  study.zip ", "study.zip"),
            ("\n", ""),
        ] {
            assert_eq!(clean_path(OsStr::new(raw)), PathBuf::from(clean), "{raw:?}");
        }
    }

    #[test]
    fn commands_are_not_paths() {
        let by_hand = |args: &[&str]| {
            let args: Vec<OsString> = args.iter().map(OsString::from).collect();
            started_by_hand(&args)
        };
        assert!(by_hand(&[]));
        assert!(by_hand(&["E:\\"]));
        assert!(by_hand(&["C:\\Users\\Ana\\TAC"]));
        assert!(by_hand(&["--lang", "en"]));
        assert!(!by_hand(&["bogus"]));
        assert!(!by_hand(&["series", "C:\\"]));
        assert!(!by_hand(&["--bogus"]));
    }
}
