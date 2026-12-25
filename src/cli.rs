//! Command-line argument parsing and command execution.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::Error;
use crate::render::{
    Plane, Window, render_mip, render_slice, slice_required_native_slices, write_png,
};
use crate::volume::{
    SeriesSummary, SkippedEntry, Volume, load_selected_series_metadata, scan_series_metadata,
};

const USAGE: &str = "usage:
  voxel series <dir>
  voxel slice <dir> --series UID --plane axial|coronal|sagittal --index N --window C,W --out f.png
  voxel mip <dir> --series UID --plane P --window C,W --out f.png
  voxel probe <dir> --series UID --voxel x,y,z
  voxel doctor <path> [--lang es|en] [--out report.html] [--json-out report.json] [--show-free-text]
  voxel mcp <root-dir> [--max-size N] [--max-volume-mb N] [--max-cache-mb N] [--show-free-text]";

type Options = BTreeMap<String, OsString>;

#[derive(Serialize)]
struct SeriesJson {
    series: Vec<SeriesSummary>,
    skipped: Vec<SkippedEntry>,
}

fn usage(message: impl Into<String>) -> Error {
    Error::Usage(message.into())
}

fn parse_options(args: &[OsString]) -> Result<Options, Error> {
    let mut options: Options = BTreeMap::new();
    let mut index = 0usize;
    while index < args.len() {
        let argument = args[index]
            .to_str()
            .ok_or_else(|| usage("option is not valid UTF-8"))?;
        if !argument.starts_with("--") || argument.len() <= 2 {
            return Err(usage(format!("unexpected argument '{argument}'")));
        }
        let (name, inline_value) = match argument[2..].split_once('=') {
            Some((name, value)) => (name.to_string(), Some(OsString::from(value))),
            None => (argument[2..].to_string(), None),
        };
        if name.is_empty() {
            return Err(usage("empty option name"));
        }
        let value = if let Some(value) = inline_value {
            value
        } else {
            index += 1;
            let Some(next) = args.get(index) else {
                return Err(usage(format!("missing value for option --{name}")));
            };
            if let Some(next_text) = next.to_str()
                && next_text.starts_with("--")
            {
                return Err(usage(format!("missing value for option --{name}")));
            }
            next.clone()
        };
        if options.insert(name.clone(), value).is_some() {
            return Err(usage(format!("duplicate option --{name}")));
        }
        index += 1;
    }
    Ok(options)
}

fn required_string(options: &mut Options, name: &str) -> Result<String, Error> {
    let Some(value) = options.remove(name) else {
        return Err(usage(format!("missing required option --{name}")));
    };
    let text = value
        .into_string()
        .map_err(|_| usage(format!("option --{name} is not valid UTF-8")))?;
    if text.is_empty() {
        return Err(usage(format!("option --{name} must not be empty")));
    }
    Ok(text)
}

fn required_os(options: &mut Options, name: &str) -> Result<OsString, Error> {
    let Some(value) = options.remove(name) else {
        return Err(usage(format!("missing required option --{name}")));
    };
    if value.is_empty() {
        return Err(usage(format!("option --{name} must not be empty")));
    }
    Ok(value)
}

fn ensure_no_unknown(options: &Options) -> Result<(), Error> {
    if let Some(name) = options.keys().next() {
        return Err(usage(format!("unknown option --{name}")));
    }
    Ok(())
}

fn parse_nonnegative_integer(text: &str, name: &str) -> Result<usize, Error> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Err(usage(format!(
            "invalid {name} '{text}'; expected a non-negative integer"
        )));
    }
    trimmed
        .parse::<usize>()
        .map_err(|_| usage(format!("invalid {name} '{text}'; value is too large")))
}

fn parse_voxel(text: &str) -> Result<(usize, usize, usize), Error> {
    let parts: Vec<&str> = text.split(',').collect();
    if parts.len() != 3 {
        return Err(usage(format!(
            "invalid --voxel '{text}'; expected x,y,z non-negative integers"
        )));
    }
    let x = parse_nonnegative_integer(parts[0], "--voxel x")?;
    let y = parse_nonnegative_integer(parts[1], "--voxel y")?;
    let z = parse_nonnegative_integer(parts[2], "--voxel z")?;
    Ok((x, y, z))
}

fn write_stdout_line(line: &str) -> Result<(), Error> {
    let mut stdout = io::stdout().lock();
    stdout.write_all(line.as_bytes()).map_err(Error::Io)?;
    stdout.write_all(b"\n").map_err(Error::Io)?;
    stdout.flush().map_err(Error::Io)?;
    Ok(())
}

fn write_warnings(warnings: &[String]) -> Result<(), Error> {
    if warnings.is_empty() {
        return Ok(());
    }
    let mut stderr = io::stderr().lock();
    for warning in warnings {
        writeln!(stderr, "warning: {warning}").map_err(Error::Io)?;
    }
    stderr.flush().map_err(Error::Io)
}

fn command_series(dir: &Path) -> Result<(), Error> {
    let scan = scan_series_metadata(dir)?;
    let series = scan.volumes.iter().map(Volume::summary).collect();
    let payload = SeriesJson {
        series,
        skipped: scan.skipped,
    };
    let json = serde_json::to_string(&payload)
        .map_err(|err| Error::Render(format!("JSON serialization failed: {err}")))?;
    write_stdout_line(&json)
}

fn command_slice(dir: &Path, options: &mut Options) -> Result<(), Error> {
    let series_uid = required_string(options, "series")?;
    let plane = Plane::parse(&required_string(options, "plane")?)?;
    let index = parse_nonnegative_integer(&required_string(options, "index")?, "--index")?;
    let window = Window::parse(&required_string(options, "window")?)?;
    let out = required_os(options, "out")?;
    ensure_no_unknown(options)?;

    let mut selected = load_selected_series_metadata(dir, &series_uid)?;
    let required = slice_required_native_slices(&selected.volume, plane, index)?;
    selected.load_native_slices(&required)?;
    let image = render_slice(&selected.volume, plane, index, window)?;
    write_warnings(&selected.volume.warnings)?;
    write_png(&image, Path::new(&out))
}

fn command_mip(dir: &Path, options: &mut Options) -> Result<(), Error> {
    let series_uid = required_string(options, "series")?;
    let plane = Plane::parse(&required_string(options, "plane")?)?;
    let window = Window::parse(&required_string(options, "window")?)?;
    let out = required_os(options, "out")?;
    ensure_no_unknown(options)?;

    let mut selected = load_selected_series_metadata(dir, &series_uid)?;
    let all_slices: Vec<usize> = (0..selected.volume.slices).collect();
    selected.load_native_slices(&all_slices)?;
    let image = render_mip(&selected.volume, plane, window)?;
    write_warnings(&selected.volume.warnings)?;
    write_png(&image, Path::new(&out))
}

fn command_probe(dir: &Path, options: &mut Options) -> Result<(), Error> {
    let series_uid = required_string(options, "series")?;
    let (x, y, z) = parse_voxel(&required_string(options, "voxel")?)?;
    ensure_no_unknown(options)?;

    let mut selected = load_selected_series_metadata(dir, &series_uid)?;
    if z < selected.volume.slices {
        selected.load_native_slices(&[z])?;
    }
    let result = selected.volume.probe(x, y, z)?;
    let json = if let Some(channels) = result.channels {
        let mut payload = serde_json::Map::new();
        let values = serde_json::json!(channels);
        payload.insert("value".to_string(), values.clone());
        payload.insert("channels".to_string(), values.clone());
        payload.insert("channel_values".to_string(), values.clone());
        payload.insert("rgb".to_string(), values.clone());
        payload.insert("values".to_string(), values);
        payload.insert("color".to_string(), serde_json::json!(true));
        if let Some(photometric) = &selected.volume.photometric_interpretation {
            payload.insert(
                "photometric_interpretation".to_string(),
                serde_json::json!(photometric),
            );
        }
        payload.insert(
            "geometry_available".to_string(),
            serde_json::json!(selected.volume.has_geometry),
        );
        if selected.volume.has_geometry {
            payload.insert(
                "patient_mm".to_string(),
                serde_json::json!(result.patient_mm),
            );
        }
        payload.insert(
            "voxel".to_string(),
            serde_json::json!({"x": x, "y": y, "z": z}),
        );
        payload.insert("voxel_xyz".to_string(), serde_json::json!([x, y, z]));
        serde_json::to_string(&payload)
            .map_err(|err| Error::Render(format!("JSON serialization failed: {err}")))?
    } else {
        serde_json::to_string(&result)
            .map_err(|err| Error::Render(format!("JSON serialization failed: {err}")))?
    };
    write_stdout_line(&json)
}

fn command_mcp(args: &[OsString]) -> Result<(), Error> {
    if args.len() < 2 {
        return Err(usage(format!(
            "mcp expects <root-dir> [--max-size N] [--max-volume-mb N] [--max-cache-mb N]\n{USAGE}"
        )));
    }
    let root = PathBuf::from(&args[1]);
    let mut max_size = crate::mcp::DEFAULT_MAX_IMAGE_SIZE;
    let env_positive = |name: &str, default: usize| -> Result<usize, Error> {
        match std::env::var(name) {
            Ok(text) => {
                let parsed = text.trim().parse::<usize>().map_err(|_| {
                    usage(format!(
                        "invalid environment value '{text}' for {name}; expected a positive integer"
                    ))
                })?;
                if parsed == 0 {
                    return Err(usage(format!(
                        "environment value for {name} must be positive"
                    )));
                }
                Ok(parsed)
            }
            Err(_) => Ok(default),
        }
    };
    let mut max_volume_mb =
        env_positive("VOXEL_MCP_MAX_VOLUME_MB", crate::mcp::DEFAULT_MAX_VOLUME_MB)?;
    let mut max_cache_mb =
        env_positive("VOXEL_MCP_MAX_CACHE_MB", crate::mcp::DEFAULT_MAX_CACHE_MB)?;
    let mut show_free_text = false;
    let mut index = 2usize;
    while index < args.len() {
        let argument = args[index]
            .to_str()
            .ok_or_else(|| usage("option is not valid UTF-8"))?;
        let (name, inline_value) = match argument.split_once('=') {
            Some((name, value)) => (name.to_string(), Some(value.to_string())),
            None => (argument.to_string(), None),
        };
        if matches!(
            name.as_str(),
            "--show-free-text"
                | "--expose-free-text"
                | "--allow-free-text"
                | "--include-free-text"
                | "--free-text"
                | "--show-real-text"
                | "--show-private-text"
                | "--show-paths"
        ) {
            show_free_text = match inline_value {
                Some(value) => match value.trim().to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" | "on" => true,
                    "false" | "0" | "no" | "off" => false,
                    _ => {
                        return Err(usage(format!("invalid boolean value '{value}' for {name}")));
                    }
                },
                None => true,
            };
            index += 1;
            continue;
        }
        if !matches!(
            name.as_str(),
            "--max-size" | "--max-image-size" | "--max-volume-mb" | "--max-cache-mb"
        ) {
            return Err(usage(format!(
                "unknown option '{argument}' for mcp\n{USAGE}"
            )));
        }
        let value = if let Some(value) = inline_value {
            value
        } else {
            index += 1;
            let Some(next) = args.get(index) else {
                return Err(usage(format!("missing value for option {name}")));
            };
            next.to_str()
                .ok_or_else(|| usage("option value is not valid UTF-8"))?
                .to_string()
        };
        let parsed = value.trim().parse::<usize>().map_err(|_| {
            usage(format!(
                "invalid value '{value}' for {name}; expected a positive integer"
            ))
        })?;
        if parsed == 0 {
            return Err(usage(format!("{name} must be positive, found 0")));
        }
        match name.as_str() {
            "--max-size" | "--max-image-size" => {
                if parsed > 16_384 {
                    return Err(usage(format!(
                        "{name} must be in 1..=16384, found {parsed}"
                    )));
                }
                max_size = parsed;
            }
            "--max-volume-mb" => max_volume_mb = parsed,
            "--max-cache-mb" => max_cache_mb = parsed,
            _ => unreachable!("validated mcp option name"),
        }
        index += 1;
    }
    crate::mcp::serve_stdio_with_limits_and_privacy(
        &root,
        max_size,
        max_volume_mb,
        max_cache_mb,
        show_free_text,
    )
}

fn parse_bool_flag(value: Option<&str>, name: &str) -> Result<bool, Error> {
    match value {
        Some(value) => match value.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Ok(true),
            "false" | "0" | "no" | "off" => Ok(false),
            _ => Err(usage(format!("invalid boolean value '{value}' for {name}"))),
        },
        None => Ok(true),
    }
}

fn doctor_option_value(
    args: &[OsString],
    index: &mut usize,
    inline: Option<&str>,
    name: &str,
) -> Result<OsString, Error> {
    if let Some(value) = inline {
        return Ok(OsString::from(value));
    }
    *index += 1;
    let Some(next) = args.get(*index) else {
        return Err(usage(format!("missing value for option {name}")));
    };
    if let Some(text) = next.to_str()
        && text.starts_with("--")
    {
        return Err(usage(format!("missing value for option {name}")));
    }
    Ok(next.clone())
}

fn command_doctor(args: &[OsString]) -> Result<(), Error> {
    if args.len() < 2 {
        return Err(usage(format!(
            "doctor expects <path> [--lang es|en] [--out report.html] [--json-out report.json]\n{USAGE}"
        )));
    }
    let input = PathBuf::from(&args[1]);
    let mut lang = crate::doctor::Language::Es;
    let mut out: Option<OsString> = None;
    let mut json_out: Option<OsString> = None;
    let mut show_free_text = false;
    let mut seen: BTreeMap<String, ()> = BTreeMap::new();
    let mut index = 2usize;
    while index < args.len() {
        let argument = args[index]
            .to_str()
            .ok_or_else(|| usage("option is not valid UTF-8"))?;
        if !argument.starts_with("--") || argument.len() <= 2 {
            return Err(usage(format!("unexpected argument '{argument}'")));
        }
        let (name, inline) = match argument[2..].split_once('=') {
            Some((name, value)) => (name.to_string(), Some(value)),
            None => (argument[2..].to_string(), None),
        };
        match name.as_str() {
            "show-free-text" | "expose-free-text" | "allow-free-text" | "include-free-text"
            | "free-text" | "show-real-text" | "show-private-text" | "show-paths" => {
                show_free_text = parse_bool_flag(inline, &name)?;
            }
            "lang" | "language" => {
                if seen.insert("lang".to_string(), ()).is_some() {
                    return Err(usage(format!("duplicate option --{name}")));
                }
                let value = doctor_option_value(args, &mut index, inline, &format!("--{name}"))?;
                let text = value
                    .into_string()
                    .map_err(|_| usage(format!("option --{name} is not valid UTF-8")))?;
                lang = crate::doctor::Language::parse(&text)?;
            }
            "out" | "html" | "report" => {
                if seen.insert("out".to_string(), ()).is_some() {
                    return Err(usage(format!("duplicate option --{name}")));
                }
                out = Some(doctor_option_value(
                    args,
                    &mut index,
                    inline,
                    &format!("--{name}"),
                )?);
            }
            "json-out" | "json" | "json-file" => {
                if seen.insert("json".to_string(), ()).is_some() {
                    return Err(usage(format!("duplicate option --{name}")));
                }
                json_out = Some(doctor_option_value(
                    args,
                    &mut index,
                    inline,
                    &format!("--{name}"),
                )?);
            }
            _ => return Err(usage(format!("unknown option --{name}"))),
        }
        index += 1;
    }
    let mut options = crate::doctor::DoctorOptions::new(lang, show_free_text);
    options.progress = true;
    let report = crate::doctor::diagnose_path(&input, &options)
        .map_err(|error| Error::Localized(crate::doctor::explain_error(&error, lang)))?;
    let html = crate::doctor::render_html_report(&report);
    let json = crate::doctor::to_json(&report)?;
    let html_path = match out {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from("voxel-doctor-report.html"),
    };
    std::fs::write(&html_path, html).map_err(|err| Error::Io(err).with_path(&html_path))?;
    if let Some(json_path) = json_out {
        let json_path = PathBuf::from(json_path);
        std::fs::write(&json_path, format!("{json}\n"))
            .map_err(|err| Error::Io(err).with_path(&json_path))?;
    } else {
        write_stdout_line(&json)?;
    }
    Ok(())
}

/// Run the `voxel` CLI with arguments excluding the program name.
pub fn run(args: &[OsString]) -> Result<(), Error> {
    let Some(command_os) = args.first() else {
        return Err(usage(format!("missing command\n{USAGE}")));
    };
    let command = command_os
        .to_str()
        .ok_or_else(|| usage(format!("command is not valid UTF-8\n{USAGE}")))?;
    match command {
        "series" => {
            if args.len() != 2 {
                return Err(usage(format!(
                    "series expects exactly one <dir> argument\n{USAGE}"
                )));
            }
            command_series(&PathBuf::from(&args[1]))
        }
        "slice" => {
            if args.len() < 2 {
                return Err(usage(format!("slice expects <dir> and options\n{USAGE}")));
            }
            let dir = PathBuf::from(&args[1]);
            let mut options = parse_options(&args[2..])?;
            command_slice(&dir, &mut options)
        }
        "mip" => {
            if args.len() < 2 {
                return Err(usage(format!("mip expects <dir> and options\n{USAGE}")));
            }
            let dir = PathBuf::from(&args[1]);
            let mut options = parse_options(&args[2..])?;
            command_mip(&dir, &mut options)
        }
        "probe" => {
            if args.len() < 2 {
                return Err(usage(format!("probe expects <dir> and options\n{USAGE}")));
            }
            let dir = PathBuf::from(&args[1]);
            let mut options = parse_options(&args[2..])?;
            command_probe(&dir, &mut options)
        }
        "doctor" => command_doctor(args),
        "mcp" => command_mcp(args),
        other => Err(usage(format!("unknown command '{other}'\n{USAGE}"))),
    }
}
