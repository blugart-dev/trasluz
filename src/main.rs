use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let code = match trasluz::cli::run_for_code(&args) {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            // A finished sentence, in the language of the user.
            let _ = writeln!(std::io::stderr(), "{err}");
            ExitCode::FAILURE
        }
    };
    trasluz::cli::wait_before_closing(&args);
    code
}
