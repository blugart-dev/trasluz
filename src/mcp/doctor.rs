use serde_json::{Map, Value};

use crate::doctor::{DoctorOptions, InputProblem, Language, diagnose_path, render_html_report};

use super::args::{check_allowed_keys, parse_common_directory, string_arg};
use super::args_render::parse_boolish;
use super::{McpError, McpServer};

pub(super) struct DoctorArgs {
    directory: String,
    lang: Language,
    /// Most of the answer, and of little use to who reads text: only if asked.
    thumbnails: bool,
    html: bool,
}

pub(super) fn parse_doctor_args(args: &Map<String, Value>) -> Result<DoctorArgs, McpError> {
    const THUMBNAILS: &str = "include_thumbnails";
    const HTML: &str = "include_html";
    check_allowed_keys(
        args,
        &[
            "directory",
            "dir",
            "path",
            "lang",
            "language",
            THUMBNAILS,
            HTML,
        ],
    )?;
    let directory = parse_common_directory(args)?;
    // English like the rest of the server, not the language of the system: the
    // reader is a program, which can ask for the one its user speaks.
    let lang = match string_arg(args, &["lang", "language"], false)? {
        Some(text) => {
            Language::parse(&text).map_err(|err| McpError::invalid_params(err.to_string()))?
        }
        None => Language::En,
    };
    let asked = |name: &str| match args.get(name).filter(|value| !value.is_null()) {
        Some(value) => parse_boolish(value, name),
        None => Ok(false),
    };
    Ok(DoctorArgs {
        directory,
        lang,
        thumbnails: asked(THUMBNAILS)?,
        html: asked(HTML)?,
    })
}

impl McpServer {
    pub(super) fn tool_doctor(&mut self, args: &DoctorArgs) -> Result<String, String> {
        let path = self.resolve_input_path(&args.directory)?;
        let mut options = DoctorOptions::new(args.lang, self.show_free_text);
        options.salt = self.salt;
        // `list_series` shows them too, and the other tools ask for them.
        options.show_uids = true;
        options.show_thumbnails = args.thumbnails;
        let report = diagnose_path(&path, &options).map_err(|err| {
            if self.show_free_text {
                return err.to_string();
            }
            InputProblem::behind(&err)
                .map_or("failed to check input", |problem| {
                    problem.message(Language::En)
                })
                .to_string()
        })?;
        let mut value = serde_json::to_value(&report)
            .map_err(|err| format!("JSON serialization failed: {err}"))?;
        if let Value::Object(map) = &mut value
            && args.html
        {
            let html = render_html_report(&report);
            map.insert("html_report".to_string(), Value::String(html));
        }
        serde_json::to_string(&value).map_err(|err| format!("JSON serialization failed: {err}"))
    }
}
