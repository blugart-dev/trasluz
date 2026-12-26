//! Symbol and colour of a verdict in a console, with the same meaning as in
//! the report and the viewer.

use std::io::IsTerminal;

use crate::doctor::{Status, tone};

/// Symbols that the fonts of the console of the system have.
fn symbol(status: Status) -> &'static str {
    match tone(status).1 {
        "✔" if cfg!(windows) => "√",
        "✖" if cfg!(windows) => "×",
        other => other,
    }
}

fn paint(status: Status, text: &str, colours: bool) -> String {
    let symbol = symbol(status);
    if symbol.is_empty() {
        return text.to_string();
    }
    let code = match tone(status).0 {
        "ok" => "32",
        "warn" => "33",
        "bad" => "31",
        _ => "36",
    };
    if colours {
        format!("\x1b[1;{code}m{symbol} {text}\x1b[0m")
    } else {
        format!("{symbol} {text}")
    }
}

/// Text that may come from a copy, without what a console would obey.
pub(super) fn harmless(text: &str) -> String {
    text.replace(char::is_control, "\u{fffd}")
}

/// The text with its symbol and, where the messages are read in a console that
/// can, its colour.
pub(super) fn painted(status: Status, text: &str) -> String {
    let asked_not_to = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty())
        || std::env::var_os("TERM").is_some_and(|value| value == "dumb");
    let colours = !asked_not_to && std::io::stderr().is_terminal() && understands_colours();
    paint(status, text, colours)
}

#[cfg(not(windows))]
fn understands_colours() -> bool {
    true
}

/// The console of Windows has to be asked, and an old one refuses.
#[cfg(windows)]
fn understands_colours() -> bool {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 4;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleMode(console: *mut c_void, mode: *mut u32) -> i32;
        fn SetConsoleMode(console: *mut c_void, mode: u32) -> i32;
    }

    let console = std::io::stderr().as_raw_handle();
    let mut mode = 0;
    // SAFETY: the handle is that of stderr, alive while the program is, and
    // the mode is written in a number of ours.
    unsafe {
        GetConsoleMode(console, &mut mode) != 0
            && SetConsoleMode(console, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn red_is_only_for_what_cannot_be_used() {
        let code = |status| paint(status, "x", true);
        assert!(code(Status::Unusable).starts_with("\x1b[1;31m"));
        for status in [
            Status::Ok,
            Status::Notice,
            Status::Problem,
            Status::Unchecked,
        ] {
            assert!(!code(status).contains("31m"), "{status:?}");
            assert!(code(status).ends_with("x\x1b[0m"));
            assert!(!paint(status, "x", false).contains('\x1b'));
        }
        assert!(code(Status::Problem).contains("[1;33m! x"));
        assert_eq!(code(Status::NoStudies), "x");
    }
}
