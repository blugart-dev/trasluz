//! Use without a terminal: something dropped on the program, or a double
//! click. The browser is never opened here: at most, this plays its part.

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, Output, Stdio};

use common::doctor::*;
use common::*;

fn study(dir: &TempDir) {
    for slice in 0..3usize {
        let pixels = (0..16).map(|p| p * 10 + slice as i32).collect();
        let mut spec = ImageSpec::new("1.2.3.800.1", 4, 4, pixels);
        spec.ipp = [0.0, 0.0, slice as f64];
        tag_study_and_identity(&mut spec, "1.2.3.800", "ORIGINAL\\PRIMARY", "A^B", "ID");
        dir.write(&format!("mi estudio/IM{slice}"), &image_bytes(&spec));
    }
}

/// Runs the program with its own user folder and `typed` as keyboard input,
/// in Spanish unless `args` choose another language.
fn run(home: &TempDir, args: &[&str], typed: &str) -> (Output, String) {
    let asked = args.iter().any(|arg| arg.starts_with("--lang"));
    let lang: &[&str] = if asked { &[] } else { &["--lang=es"] };
    let mut child = Command::new(env!("CARGO_BIN_EXE_trasluz"))
        .args(lang)
        .args(args)
        .env("TRASLUZ_NO_BROWSER", "1")
        .env("LOCALAPPDATA", home.path())
        .env("XDG_DATA_HOME", home.path())
        .env("HOME", home.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(typed.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8(output.stderr.clone()).unwrap();
    (output, stderr)
}

fn files_under(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_under(&path));
        } else {
            found.push(path);
        }
    }
    found.sort();
    found
}

#[test]
fn a_dropped_folder_gets_a_report_in_the_user_folder() {
    let (media, home) = (TempDir::new("hand-media"), TempDir::new("hand-home"));
    study(&media);
    let before = files_under(media.path());
    let folder = media.path().join("mi estudio");
    let folder = folder.to_str().unwrap();
    let (output, said) = run(&home, &[folder], "");
    assert!(output.status.success(), "{said}");
    assert!(output.stdout.is_empty());
    let reports = files_under(home.path());
    assert_eq!(reports.len(), 1, "{reports:?}");
    let data = if cfg!(target_os = "macos") {
        home.path().join("Library").join("Application Support")
    } else {
        home.path().to_path_buf()
    };
    assert!(reports[0].starts_with(data.join("trasluz")), "{reports:?}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&reports[0]), 0o600);
        assert_eq!(mode(reports[0].parent().unwrap()), 0o700);
    }
    assert!(said.contains(reports[0].to_str().unwrap()), "{said}");
    assert!(said.contains("Contiene imágenes del paciente"), "{said}");
    assert!(said.contains("No he encontrado problemas"), "{said}");
    assert!(said.contains("Revisando 3/3 (100\u{a0}%)"), "{said}");
    let html = std::fs::read_to_string(&reports[0]).unwrap();
    assert!(html.contains("Se abren las 3 imágenes"));
    assert_eq!(files_under(media.path()), before, "the copy was changed");

    // Reports are never overwritten, and the language can be chosen.
    let (_, said) = run(&home, &[folder, "--lang", "en"], "");
    assert!(said.contains("Report saved in:"), "{said}");
    assert_eq!(files_under(home.path()).len(), 2);

    // The `doctor` command without --out saves it in the same place.
    let (output, said) = run(&home, &["doctor", folder], "");
    assert!(output.stdout.starts_with(b"{"), "JSON still goes to stdout");
    assert!(said.contains("Informe guardado en:"), "{said}");
    assert_eq!(files_under(home.path()).len(), 3);
}

#[test]
fn the_report_is_never_written_on_the_copy() {
    let media = TempDir::new("hand-inside");
    study(&media);
    let before = files_under(media.path());
    // The user folder is inside what is being checked.
    let (_, said) = run(&media, &[media.path().to_str().unwrap()], "");
    assert_eq!(files_under(media.path()), before, "{said}");
    remove_temporary_report(&said);
}

/// The report went to a temporary folder: leave nothing behind.
fn remove_temporary_report(said: &str) {
    let saved = said
        .lines()
        .map(str::trim)
        .find(|line| line.ends_with(".html"))
        .unwrap_or_else(|| panic!("{said}"));
    std::fs::remove_file(saved).unwrap();
    std::fs::remove_dir(Path::new(saved).parent().unwrap()).unwrap();
}

#[test]
fn a_double_click_explains_what_to_do_and_accepts_a_dropped_path() {
    let (media, home) = (TempDir::new("hand-click"), TempDir::new("hand-click-home"));
    study(&media);
    let folder = media.path().join("mi estudio");
    let typed = format!("\n\"{}\"\nC:\\no\\existe\n", folder.display());
    let (_, said) = run(&home, &[], &typed);
    for expected in [
        "Arrastre la carpeta, el disco o el ZIP a esta ventana y pulse Intro",
        "Informe guardado en:",
        "No encuentro esa carpeta",
        "Para comprobar otra copia",
    ] {
        assert!(said.contains(expected), "missing {expected:?}: {said}");
    }
    assert_eq!(files_under(home.path()).len(), 1);
}

/// Someone who presses Enter to see what happens is not told to write
/// commands.
#[test]
fn enter_with_nothing_repeats_what_to_do_and_then_closes() {
    let home = TempDir::new("hand-enter");
    for (lang, again, bye) in [
        ("en", "Nothing has arrived. Drag the folder", "Goodbye"),
        (
            "es",
            "No ha llegado nada. Arrastre la carpeta",
            "Hasta otra",
        ),
        (
            "fr",
            "Rien n'est arrivé. Faites glisser le dossier",
            "Au revoir",
        ),
        (
            "de",
            "Es ist nichts angekommen. Ziehen Sie den Ordner",
            "Auf Wiedersehen",
        ),
        ("pt", "Não chegou nada. Arraste a pasta", "Até logo"),
        (
            "it",
            "Non è arrivato nulla. Trascini la cartella",
            "Arrivederci",
        ),
    ] {
        let lang = format!("--lang={lang}");
        // Not even once, once, and twice with more after it.
        for (typed, repeated, closes) in [("", 1, false), ("\n", 1, false), ("\r\n \n\n", 1, true)]
        {
            let (output, said) = run(&home, &[&lang], typed);
            // A program that starts it and gives nothing has to notice.
            let someone = !typed.is_empty();
            assert_eq!(output.status.success(), someone, "{lang} {typed:?}: {said}");
            assert_eq!(
                said.matches(again).count(),
                repeated,
                "{lang} {typed:?}: {said}"
            );
            assert_eq!(said.contains(bye), closes, "{lang} {typed:?}: {said}");
            assert!(!said.contains("trasluz doctor"), "{lang}: {said}");
        }
    }
    // Only when they follow each other: after a copy, it starts again.
    let (_, said) = run(&home, &[], "\nC:\\no\\existe\n\n");
    assert_eq!(said.matches("No ha llegado nada").count(), 2, "{said}");
    assert!(!said.contains("Hasta otra"), "{said}");
    assert!(files_under(home.path()).is_empty());
}

/// The window says what is wrong, not only that something is.
#[test]
fn the_window_says_why() {
    let (media, home) = (TempDir::new("hand-why"), TempDir::new("hand-why-home"));
    study(&media);
    let folder = media.path().join("mi estudio");
    let folder = folder.to_str().unwrap();
    let (_, said) = run(&home, &[folder], "");
    let good = if cfg!(windows) { "√ " } else { "✔ " };
    assert!(said.contains(&format!("\n{good}Completo hasta")), "{said}");
    // Without a console there are no colours.
    assert!(!said.contains('\x1b'), "{said}");

    let cut = media.path().join("mi estudio/IM1");
    let bytes = std::fs::read(&cut).unwrap();
    std::fs::write(&cut, &bytes[..bytes.len() - 9]).unwrap();
    let (_, said) = run(&home, &[folder], "");
    assert!(said.contains("\n! Se puede usar, con problemas"), "{said}");
    assert!(said.contains("1 imagen está cortada"), "{said}");
    // The fine print is in the report.
    assert!(!said.contains("suma de comprobación"), "{said}");
}

#[test]
fn mistakes_are_explained_in_the_chosen_language() {
    let home = TempDir::new("hand-wrong");
    for (args, expected) in [
        (&["C:\\a\\b", "C:\\c\\d"][..], "Ha arrastrado varias cosas"),
        (&["C:\\a\\b", "C:\\c\\d", "--lang", "en"], "several things"),
        (&["C:\\a\\b"], "No encuentro esa carpeta"),
        (&["doctor"], "Diga qué quiere comprobar"),
        (&["doctor", ".", "--lang", "xx"], "en, es, fr, de, pt, it"),
        (&["doctor", ".", "--nada"], "No existe la opción --nada"),
        (&["doctor", ".", "--out"], "Falta el valor"),
        (&["doctor", ".", "--lang=en", "--out"], "needs a value"),
        (&["doctor", ".", "--out", "a", "b"], "No entiendo «b»"),
    ] {
        let (output, said) = run(&home, args, "");
        assert!(!output.status.success(), "{args:?}: {said}");
        assert!(output.stdout.is_empty());
        assert!(said.contains(expected), "{args:?}: {said}");
        assert!(!said.contains("error:"), "{args:?}: {said}");
    }
    assert!(files_under(home.path()).is_empty());
}

#[test]
fn dropping_the_index_of_a_disc_does_not_write_on_it_either() {
    let media = TempDir::new("hand-index");
    study(&media);
    media.write("DICOMDIR", &dicomdir_bytes(&[]));
    let before = files_under(media.path());
    let index = media.path().join("DICOMDIR");
    let (_, said) = run(&media, &[index.to_str().unwrap()], "");
    assert_eq!(files_under(media.path()), before, "{said}");
    remove_temporary_report(&said);
}

/// Starts the program as if the browser were opened by hand, and returns what
/// it says until it gives an address, or until it ends.
fn start(home: &TempDir, args: &[&str]) -> (Child, BufReader<ChildStderr>, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_trasluz"))
        .args(["--lang=es"])
        .args(args)
        .env("TRASLUZ_NO_BROWSER", "address")
        .env("LOCALAPPDATA", home.path())
        .env("XDG_DATA_HOME", home.path())
        .env("HOME", home.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let mut said = String::new();
    while stderr.read_line(&mut said).unwrap() > 0 {
        if said.lines().last().unwrap().contains("http://") {
            break;
        }
    }
    (child, stderr, said)
}

#[test]
fn something_dropped_opens_its_images_until_they_are_closed() {
    let (media, home) = (TempDir::new("hand-view"), TempDir::new("hand-view-home"));
    study(&media);
    let before = files_under(media.path());
    let folder = media.path().join("mi estudio");
    let (mut child, mut stderr, said) = start(&home, &[folder.to_str().unwrap()]);
    assert!(said.contains("Informe guardado en:"), "{said}");
    assert!(said.contains("No cierre esta ventana"), "{said}");
    let address = said.lines().last().unwrap().trim();
    let (port, token) = viewer::parts(address);
    let page = viewer::get(port, &token, "").text();
    assert!(page.contains("No es un dispositivo médico"), "{page}");
    assert_eq!(viewer::get(port, &token, "i/1/2").status, 200);
    assert!(child.try_wait().unwrap().is_none(), "it waits");
    assert_eq!(viewer::get(port, &token, "close").status, 204);
    assert!(child.wait().unwrap().success());
    let mut rest = String::new();
    stderr.read_to_string(&mut rest).unwrap();
    assert_eq!(files_under(home.path()).len(), 1, "{rest}");
    assert_eq!(files_under(media.path()), before);
}

/// The command is for scripts too, and a copy without images has nothing to
/// show: only the report.
#[test]
fn images_are_not_opened_when_there_are_none_or_nobody_asked() {
    let (media, home) = (TempDir::new("hand-none"), TempDir::new("hand-none-home"));
    study(&media);
    let folder = media.path().join("mi estudio");
    let folder = folder.to_str().unwrap();
    let (mut child, _, said) = start(&home, &["doctor", folder]);
    assert!(child.wait().unwrap().success());
    assert!(!said.contains("http"), "{said}");

    for slice in 0..3 {
        let path = media.path().join(format!("mi estudio/IM{slice}"));
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() - 9]).unwrap();
    }
    let (mut child, _, said) = start(&home, &[folder]);
    assert!(child.wait().unwrap().success());
    assert!(!said.contains("http"), "{said}");
    // Nor does the report have them.
    assert!(said.contains("Informe guardado en:"), "{said}");
    assert!(!said.contains("imágenes del paciente"), "{said}");
    assert_eq!(files_under(home.path()).len(), 2);
}

/// Whoever asks for the texts of the files sees them in the reasons, and a
/// console would obey those that are orders to it.
#[test]
fn a_copy_cannot_give_orders_to_the_console() {
    let (media, home) = (TempDir::new("orders-media"), TempDir::new("orders-home"));
    study(&media);
    let mut spec = ImageSpec::new("1.2.3.801.1", 8, 8, vec![1; 64]);
    add_text(&mut spec, TAG_STUDY_UID, "UI", "1.2.3.801");
    let bytes = image_bytes(&spec);
    let data_set = &bytes[file_meta(spec.syntax.transfer_syntax_uid()).len()..];
    let orders = "1.2.840\x1b]0;own\x07\x1b[2J.9";
    media.write("otro/IM0", &[&file_meta(orders), data_set].concat());
    let folder = media.path().to_str().unwrap();
    let (output, said) = run(&home, &["doctor", folder, "--show-free-text"], "");
    // A scan that cannot be read here.
    assert_eq!(output.status.code(), Some(6), "{said}");
    assert!(said.contains("1.2.840"), "{said}");
    let order = said
        .chars()
        .find(|c| c.is_control() && !"\r\n".contains(*c));
    assert_eq!(order, None, "{said:?}");
}
