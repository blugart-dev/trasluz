use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

/// Runs do not depend on the language of the computer: unless a test asks for
/// one, the report is in Spanish and everything else in English.
fn chosen_language(args: &[&OsStr]) -> &'static [&'static str] {
    let asked = args
        .iter()
        .any(|arg| arg.to_str().is_some_and(|arg| arg.starts_with("--lang")));
    match args.first() {
        _ if asked => &[],
        Some(command) if *command == "doctor" => &["--lang", "es"],
        _ => &["--lang", "en"],
    }
}

fn command(args: &[&OsStr]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_trasluz"));
    command.args(args).args(chosen_language(args));
    command
}

fn as_os(args: &[String]) -> Vec<&OsStr> {
    args.iter().map(OsStr::new).collect()
}

pub fn trasluz(args: &[String]) -> Output {
    command(&as_os(args))
        .output()
        .expect("spawn trasluz binary")
}

pub fn trasluz_with_env(args: &[String], key: &str, value: &str) -> Output {
    command(&as_os(args))
        .env(key, value)
        .output()
        .expect("spawn trasluz binary")
}

pub fn trasluz_os(args: &[&OsStr]) -> Output {
    command(args).output().expect("spawn trasluz binary")
}

pub fn out_arg(path: &Path) -> &OsStr {
    path.as_os_str()
}

pub fn dir_arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Whether it did what it was asked, whatever it found: one is for what could
/// not be done.
pub fn was_done(output: &Output) -> bool {
    matches!(output.status.code(), Some(0 | 2..=5))
}

pub fn series_json(dir: &Path) -> Value {
    let output = trasluz(&["series".to_string(), dir_arg(dir)]);
    assert!(
        was_done(&output),
        "series failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("series JSON")
}
