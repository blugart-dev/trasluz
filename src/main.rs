use std::io::Write;
use std::process::ExitCode;

use trasluz::error::Error;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let code = match trasluz::cli::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let mut stderr = std::io::stderr().lock();
            // A finished sentence for the owner of the copy needs no label.
            let _ = match err {
                Error::Localized(sentence) => writeln!(stderr, "{sentence}"),
                err => writeln!(stderr, "error: {err}"),
            };
            ExitCode::FAILURE
        }
    };
    trasluz::cli::wait_before_closing(&args);
    code
}
