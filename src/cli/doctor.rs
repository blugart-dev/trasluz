//! The study check from a terminal, and without one: a folder, disc or ZIP
//! dropped on the program, or a double click on it.

use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, BufRead, ErrorKind, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::doctor::{
    Checked, DoctorOptions, DoctorReport, InputProblem, Language, Reasons, Status, check_path,
    copy_root, esc, explain_error, reasons, render_html_report, to_json,
};
use crate::error::Error;
use crate::viewer::Viewer;

use super::messages::{heading, said, take_language};
use super::options::{option_value, parse_flag, shows_free_text, split_option};
use super::tone::{harmless, painted};

pub(super) struct Options {
    pub(super) lang: Language,
    show_free_text: bool,
    show_thumbnails: bool,
    pub(super) out: Option<PathBuf>,
    pub(super) json_out: Option<PathBuf>,
    /// The JSON goes to stdout, and nothing is saved that was not asked for.
    pub(super) json_only: bool,
    /// Where the table of several copies goes.
    pub(super) csv: Option<PathBuf>,
}

fn parse_options(args: &[OsString], lang: Language) -> Result<Options, Error> {
    let texts = &lang.texts().cli;
    let mut options = Options {
        lang,
        show_free_text: false,
        show_thumbnails: true,
        out: None,
        json_out: None,
        json_only: false,
        csv: None,
    };
    let mut args = args.iter().peekable();
    while let Some(arg) = args.next() {
        let (name, inline) = split_option(lang, &arg.to_string_lossy())?;
        if shows_free_text(&name) {
            options.show_free_text = parse_flag(lang, &name, inline.as_deref())?;
            continue;
        }
        if name == "no-thumbnails" {
            options.show_thumbnails = !parse_flag(lang, &name, inline.as_deref())?;
            continue;
        }
        let option = format!("--{name}");
        let is_value = |next: &&OsString| !next.to_string_lossy().starts_with("--");
        if name == "json" && inline.is_none() && !args.peek().is_some_and(is_value) {
            if std::mem::replace(&mut options.json_only, true) || options.json_out.is_some() {
                return Err(said((texts.repeated)(&option)));
            }
            continue;
        }
        let place = match name.as_str() {
            "out" | "html" | "report" => &mut options.out,
            "csv" => &mut options.csv,
            "json-out" | "json" | "json-file" => &mut options.json_out,
            _ => return Err(said((texts.no_such_option)(&option))),
        };
        let value = option_value(lang, &name, inline, &mut args)?;
        if place.replace(value.into()).is_some() || options.json_only && options.json_out.is_some()
        {
            return Err(said((texts.repeated)(&option)));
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
    base.filter(|base| base.is_absolute()).map(|base| {
        base.join("trasluz")
            .join(lang.texts().console.reports_folder)
    })
}

/// Options for a file only its owner can read; reports show the patient.
/// (On Windows the user's folders are already private.)
pub(super) fn private_file() -> OpenOptions {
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
    let name = lang.texts().console.report_file;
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

pub(super) fn cannot_save(lang: Language) -> Error {
    said(InputProblem::CannotSaveReport.message(lang).to_string())
}

pub(super) fn doctor_options(options: &Options) -> DoctorOptions {
    let mut doctor = DoctorOptions::new(options.lang, options.show_free_text);
    doctor.show_thumbnails = options.show_thumbnails;
    doctor.progress = true;
    doctor
}

/// Nothing is saved without studies, unless it was asked for: there is nothing
/// more to say, and it has nobody's images.
fn check(input: &Path, options: &Options) -> Result<(Checked, Option<PathBuf>), Error> {
    let lang = options.lang;
    let checked = check_path(input, &doctor_options(options))
        .map_err(|error| said(harmless(&explain_error(&error, lang))))?;
    if options.json_only && options.out.is_none() {
        return Ok((checked, None));
    }
    let html = render_html_report(&checked.report);
    let path = match &options.out {
        Some(path) => write_to(path, &html).map(|()| Some(path.clone())),
        None if checked.report.verdict_code == Status::NoStudies => Ok(None),
        None => save_report(input, lang, &html).map(Some),
    };
    Ok((checked, path.map_err(|_| cannot_save(lang))?))
}

/// Messages for a person go to stderr; stdout is for data.
pub(super) fn tell(text: &str) {
    let _ = writeln!(io::stderr(), "{text}");
}

pub(super) fn tell_result(lang: Language, report: &DoctorReport, path: Option<&Path>) {
    let texts = &lang.texts().console;
    let mut verdict = painted(report.verdict_code, &harmless(&report.summary.headline));
    if report.verdict_code == Status::NoStudies {
        let hints = report.issues.iter().map(|issue| &issue.message);
        for hint in hints.chain(&report.what_to_do) {
            verdict.push_str(&format!("\n{}", harmless(hint)));
        }
    }
    // The report has them all.
    let Reasons { shown, rest } = reasons(report, lang);
    for line in &shown {
        verdict.push_str(&format!("\n  - {}", harmless(&line.text)));
    }
    if !rest.is_empty() {
        let more = (lang.texts().page.and_more)(&lang.integer(rest.len()));
        verdict.push_str(&format!("\n  {more}"));
    }
    if let Some(path) = path {
        verdict.push_str(&format!("\n\n{}\n  {}", texts.saved_in, path.display()));
        if report.has_pictures() {
            verdict.push_str(&format!("\n{}", texts.keep_private));
        }
    }
    tell(&format!("\n{verdict}"));
}

/// What the program ends with after a check: whoever runs it from another
/// program does not have to read the report. One is for what could not be done.
pub(super) const fn exit_code(verdict: Status) -> u8 {
    match verdict {
        Status::Ok | Status::Notice => 0,
        Status::Problem => 2,
        Status::Unusable => 3,
        Status::Unchecked => 4,
        Status::NoStudies => 5,
    }
}

/// Of what can be used to look at it, with slices that are no volume.
pub(super) const NO_VOLUME: u8 = 6;

/// The one of its verdict, unless it would say that all is well when some series
/// is not for the other commands.
pub(super) fn code_of(report: &DoctorReport) -> u8 {
    match exit_code(report.verdict_code) {
        0 if report.summary.series_without_volume_count > 0 => NO_VOLUME,
        code => code,
    }
}

/// `trasluz doctor <path>... [options]`. Gives the exit code.
pub(super) fn command(args: &[OsString], lang: Language) -> Result<u8, Error> {
    let (inputs, rest) = paths_first(args);
    let options = match inputs {
        [] => return Err(said(lang.texts().cli.what_to_check.to_string())),
        _ => parse_options(rest, lang)?,
    };
    let input = match inputs {
        [only] if options.csv.is_none() => only,
        several => return super::batch::check_all(several, &options),
    };
    let (Checked { report, .. }, path) = check(&clean_path(input), &options)?;
    let json = to_json(&report)?;
    if let Some(json_path) = &options.json_out {
        write_to(json_path, &format!("{json}\n")).map_err(|_| cannot_save(options.lang))?;
    } else if !io::stdout().is_terminal() {
        super::write_json(&json)?;
    }
    if options.out.is_none() || io::stdout().is_terminal() {
        tell_result(options.lang, &report, path.as_deref());
    }
    Ok(code_of(&report))
}

/// Undoes what consoles do to dropped paths: quotes around them, and the
/// stray one Windows leaves when a quoted path ends in a backslash (`"D:\"`).
pub(super) fn clean_path(raw: &OsStr) -> PathBuf {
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

/// Terminals of macOS and Linux write a dropped path as a shell would need it:
/// `/Volumes/My\ disc` or `'/media/My disc'`.
fn without_escapes(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut quote = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' if quote != Some('\'') => clean.extend(chars.next()),
            '\'' | '"' if quote.is_none() => quote = Some(c),
            _ if quote == Some(c) => quote = None,
            _ => clean.push(c),
        }
    }
    clean
}

/// What was dropped on the window, or typed in it.
fn typed_path(line: &str) -> PathBuf {
    let path = clean_path(OsStr::new(line));
    if cfg!(windows) || path.exists() {
        return path;
    }
    PathBuf::from(without_escapes(line.trim()))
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
    is_by_hand(&take_language(args).1)
}

/// The same, once the language has been taken out.
pub(super) fn is_by_hand(args: &[OsString]) -> bool {
    args.first().is_none_or(|first| {
        let text = first.to_string_lossy();
        !text.starts_with("--") && !super::is_command(&text) && looks_like_path(first)
    })
}

/// What to do with what is ready to be seen, from `TRASLUZ_NO_BROWSER`.
#[derive(PartialEq, Eq)]
enum Show {
    InBrowser,
    /// Give the images, and leave opening their address to someone else.
    Address,
    /// Only save the report.
    Nothing,
}

impl Show {
    fn wanted() -> Self {
        match std::env::var_os("TRASLUZ_NO_BROWSER") {
            Some(value) if value == "address" => Self::Address,
            Some(value) if !value.is_empty() => Self::Nothing,
            _ => Self::InBrowser,
        }
    }
}

/// A page that leads to the images, next to the report and as private as it.
/// The address has a secret, and other users of the computer can see what a
/// program is started with.
fn save_launcher(report: &Path, lang: Language, address: &str) -> io::Result<PathBuf> {
    let path = report.with_extension(format!("open-{}.html", std::process::id()));
    let (code, text) = (lang.code(), esc(lang.texts().viewer.see_images));
    let page = format!(
        "<!doctype html>\n<html lang=\"{code}\">\n<meta charset=\"utf-8\">\n<meta http-equiv=\"refresh\" content=\"0;url={address}\">\n<title>Trasluz</title>\n<a href=\"{address}\">{text}</a>\n</html>\n"
    );
    let mut file = private_file().create_new(true).open(&path)?;
    file.write_all(page.as_bytes())?;
    Ok(path)
}

fn open_in_browser(path: &Path) -> bool {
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

/// Whether the person has closed the images, or has said that they are done:
/// then the window has nothing left to say.
static DONE: AtomicBool = AtomicBool::new(false);

fn check_and_open(input: &Path, options: &Options) -> Result<(), Error> {
    let (checked, path) = check(input, options)?;
    tell_result(options.lang, &checked.report, path.as_deref());
    let Some(path) = path else {
        return Ok(());
    };
    let show = Show::wanted();
    if show == Show::Nothing {
        return Ok(());
    }
    let texts = &options.lang.texts().console;
    let report = &checked.report;
    // In a blank image there is nothing to see.
    let has_images = report.summary.open_image_count > 0 && report.verdict_code != Status::Unusable;
    if has_images && let Ok(viewer) = Viewer::of(checked, options.lang) {
        let address = viewer.address();
        tell(&format!(
            "\n{}\n\n{}\n  {address}",
            texts.viewing, texts.address
        ));
        // If it fails, the address has just been said.
        let launcher = (show == Show::InBrowser)
            .then(|| save_launcher(&path, options.lang, address).ok())
            .flatten();
        if let Some(launcher) = &launcher {
            open_in_browser(launcher);
        }
        viewer.serve();
        // It leads nowhere any more.
        if let Some(launcher) = &launcher {
            let _ = fs::remove_file(launcher);
        }
        DONE.store(true, Ordering::Relaxed);
        return Ok(());
    }
    if show == Show::InBrowser && !open_in_browser(&path) {
        tell(texts.cannot_open);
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
    Err(said(lang.texts().console.several_things.to_string()))
}

fn ask_for_copies(options: &Options) -> Result<(), Error> {
    let lang = options.lang;
    let texts = lang.texts();
    tell(&format!("{}\n\n{}", heading(texts), texts.console.intro));
    let mut last = Err(said(texts.console.nothing_received.to_string()));
    // Whether the last thing given was nothing.
    let mut nothing = false;
    let mut line = String::new();
    loop {
        let _ = write!(io::stderr(), "\n> ");
        line.clear();
        if io::stdin().lock().read_line(&mut line).map_err(Error::Io)? == 0 {
            return last;
        }
        let path = typed_path(&line);
        if path.as_os_str().is_empty() {
            if nothing {
                tell(&format!("\n{}", texts.console.goodbye));
                DONE.store(true, Ordering::Relaxed);
                return Ok(());
            }
            nothing = true;
            last = Ok(());
            tell(&format!("\n{}", texts.console.nothing_received));
            continue;
        }
        nothing = false;
        last = check_and_open(&path, options);
        if let Err(error) = &last {
            tell(&format!("\n{error}"));
        }
        tell(&format!("\n{}", texts.console.another));
    }
}

/// The arguments until the first option, and the rest.
fn paths_first(args: &[OsString]) -> (&[OsString], &[OsString]) {
    let first_option = args
        .iter()
        .position(|arg| arg.to_string_lossy().starts_with("--"));
    args.split_at(first_option.unwrap_or(args.len()))
}

/// `trasluz` alone or with something dropped on it.
pub(super) fn by_hand(args: &[OsString], lang: Language) -> Result<(), Error> {
    let (paths, options) = paths_first(args);
    let options = parse_options(options, lang)?;
    if options.csv.is_some() {
        return Err(said((lang.texts().cli.no_such_option)("--csv")));
    }
    if paths.is_empty() {
        ask_for_copies(&options)
    } else {
        check_and_open(&dropped_path(options.lang, paths)?, &options)
    }
}

/// A window opened by a drop closes with the program, taking its messages
/// with it: wait until they have been read.
pub fn wait_before_closing(args: &[OsString]) {
    let (lang, args, _) = take_language(args);
    if DONE.load(Ordering::Relaxed)
        || !is_by_hand(&args)
        || !io::stdin().is_terminal()
        || !io::stderr().is_terminal()
    {
        return;
    }
    tell(&format!("\n{}", lang.texts().console.press_to_close));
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
    fn paths_dropped_on_a_terminal_lose_their_escapes() {
        for (raw, clean) in [
            (r"/Volumes/My\ disc\ \(1\)", "/Volumes/My disc (1)"),
            (r"'/media/ana/My disc'", "/media/ana/My disc"),
            (r"'/media/Ana'\''s disc'", "/media/Ana's disc"),
            (r#""/media/My \"disc\"""#, r#"/media/My "disc""#),
            (r"/media/a\\b", r"/media/a\b"),
            ("/Volumes/Imágenes", "/Volumes/Imágenes"),
            ("", ""),
        ] {
            assert_eq!(without_escapes(raw), clean, "{raw:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_with_spaces_is_found_as_the_terminal_writes_it() {
        let folder = std::env::temp_dir().join(format!("trasluz drop {}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let plain = folder.to_str().unwrap();
        for line in [
            format!("{} \n", plain.replace(' ', "\\ ")),
            format!("'{plain}' \n"),
            format!("{plain}\n"),
        ] {
            assert_eq!(typed_path(&line), folder, "{line:?}");
        }
        fs::remove_dir_all(&folder).unwrap();
    }

    /// Other users of the computer can see what a program is started with, but
    /// not what is in this file.
    #[test]
    fn the_address_goes_to_the_browser_in_a_private_file() {
        let folder = std::env::temp_dir().join(format!("trasluz-launch-{}", std::process::id()));
        private_folders().create(&folder).unwrap();
        let report = folder.join("informe-1.html");
        fs::write(&report, "report").unwrap();
        let address = "http://127.0.0.1:4000/0123/";
        let saved = save_launcher(&report, Language::Es, address).unwrap();
        assert_eq!(saved.parent(), Some(folder.as_path()));
        assert!(!saved.to_string_lossy().contains("0123"));
        let page = fs::read_to_string(&saved).unwrap();
        assert!(
            page.contains(&format!("content=\"0;url={address}\"")),
            "{page}"
        );
        #[cfg(unix)]
        {
            let metadata = fs::metadata(&saved).unwrap();
            let mode = std::os::unix::fs::PermissionsExt::mode(&metadata.permissions());
            assert_eq!(mode & 0o777, 0o600);
        }
        // It never replaces anything.
        assert!(save_launcher(&report, Language::Es, address).is_err());
        assert_eq!(fs::read_to_string(&report).unwrap(), "report");
        fs::remove_dir_all(&folder).unwrap();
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
        assert!(by_hand(&["--lang=xx"]));
        assert!(!by_hand(&["--lang", "en", "series"]));
        assert!(!by_hand(&["bogus"]));
        assert!(!by_hand(&["series", "C:\\"]));
        assert!(!by_hand(&["--bogus"]));
    }
}
