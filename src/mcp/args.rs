use serde_json::{Map, Value};

use crate::render::{Plane, Window};

use super::args_render::{parse_boolish, parse_detail_arg, parse_explicit_window};
use super::{MAX_IMAGE_SIZE, McpError, WindowChoice, find_preset};

pub(super) fn find_arg<'a>(
    args: &'a Map<String, Value>,
    keys: &[&str],
) -> Result<Option<(usize, &'a Value)>, McpError> {
    let mut found: Option<(usize, &Value)> = None;
    for (index, key) in keys.iter().enumerate() {
        if let Some(value) = args.get(*key) {
            if value.is_null() {
                continue;
            }
            if found.is_some() {
                return Err(McpError::invalid_params(format!(
                    "specify only one of: {}",
                    keys.join(", ")
                )));
            }
            found = Some((index, value));
        }
    }
    Ok(found)
}

pub(super) fn string_arg(
    args: &Map<String, Value>,
    keys: &[&str],
    required: bool,
) -> Result<Option<String>, McpError> {
    match find_arg(args, keys)? {
        Some((index, value)) => match value.as_str() {
            Some(text) => Ok(Some(text.to_string())),
            None => Err(McpError::invalid_params(format!(
                "argument '{}' must be a string",
                keys[index]
            ))),
        },
        None if required => Err(McpError::invalid_params(format!(
            "missing required argument '{}'",
            keys[0]
        ))),
        None => Ok(None),
    }
}

pub(super) fn integer_arg(
    args: &Map<String, Value>,
    keys: &[&str],
    required: bool,
) -> Result<Option<usize>, McpError> {
    match find_arg(args, keys)? {
        Some((index, value)) => match value.as_u64() {
            Some(value) => usize::try_from(value).map(Some).map_err(|_| {
                McpError::invalid_params(format!("argument '{}' is too large", keys[index]))
            }),
            None => Err(McpError::invalid_params(format!(
                "argument '{}' must be a non-negative integer",
                keys[index]
            ))),
        },
        None if required => Err(McpError::invalid_params(format!(
            "missing required argument '{}'",
            keys[0]
        ))),
        None => Ok(None),
    }
}

pub(super) fn number_arg(
    args: &Map<String, Value>,
    keys: &[&str],
    required: bool,
) -> Result<Option<f64>, McpError> {
    match find_arg(args, keys)? {
        Some((index, value)) => match value.as_f64() {
            Some(number) if number.is_finite() => Ok(Some(number)),
            _ => Err(McpError::invalid_params(format!(
                "argument '{}' must be a finite number",
                keys[index]
            ))),
        },
        None if required => Err(McpError::invalid_params(format!(
            "missing required argument '{}'",
            keys[0]
        ))),
        None => Ok(None),
    }
}

pub(super) fn has_non_null(args: &Map<String, Value>, keys: &[&str]) -> bool {
    keys.iter()
        .any(|key| args.get(*key).is_some_and(|value| !value.is_null()))
}

pub(super) fn check_allowed_keys(
    args: &Map<String, Value>,
    allowed: &[&str],
) -> Result<(), McpError> {
    for key in args.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(McpError::invalid_params(format!(
                "unknown argument '{key}'"
            )));
        }
    }
    Ok(())
}

pub(super) fn parse_common_directory(args: &Map<String, Value>) -> Result<String, McpError> {
    Ok(string_arg(args, &["directory", "dir", "path"], false)?
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| ".".to_string()))
}

pub(super) fn parse_series_uid(args: &Map<String, Value>) -> Result<String, McpError> {
    let uid = string_arg(args, &["series_uid", "series"], true)?.expect("required string present");
    if uid.is_empty() {
        return Err(McpError::invalid_params(
            "argument 'series_uid' must not be empty",
        ));
    }
    Ok(uid)
}

pub(super) struct ListArgs {
    pub(super) directory: String,
    pub(super) detail: bool,
    pub(super) recursive: bool,
    pub(super) limit: usize,
    pub(super) offset: usize,
}

pub(super) fn parse_list_args(
    args: &Map<String, Value>,
    default_limit: usize,
) -> Result<ListArgs, McpError> {
    check_allowed_keys(
        args,
        &[
            "directory",
            "dir",
            "path",
            "detail",
            "compact",
            "recursive",
            "limit",
            "page_size",
            "offset",
            "page",
        ],
    )?;
    let directory = parse_common_directory(args)?;
    let detail = parse_detail_arg(args)?;
    let recursive = match args.get("recursive").filter(|value| !value.is_null()) {
        Some(value) => parse_boolish(value, "recursive")?,
        None => false,
    };
    let limit = match integer_arg(args, &["limit", "page_size"], false)? {
        Some(0) => {
            return Err(McpError::invalid_params(
                "argument 'limit' must be at least 1",
            ));
        }
        Some(value) if value > 10_000 => {
            return Err(McpError::invalid_params(
                "argument 'limit' must be at most 10000",
            ));
        }
        Some(value) => value,
        None => default_limit,
    };
    let offset = if let Some(page) = integer_arg(args, &["page"], false)? {
        if page == 0 {
            return Err(McpError::invalid_params(
                "argument 'page' must be at least 1",
            ));
        }
        if has_non_null(args, &["offset"]) {
            return Err(McpError::invalid_params(
                "specify either page or offset, not both",
            ));
        }
        page.saturating_sub(1).saturating_mul(limit)
    } else {
        integer_arg(args, &["offset"], false)?.unwrap_or(0)
    };
    Ok(ListArgs {
        directory,
        detail,
        recursive,
        limit,
        offset,
    })
}

pub(super) fn parse_plane(args: &Map<String, Value>) -> Result<Plane, McpError> {
    let text = string_arg(args, &["plane"], true)?.expect("required string present");
    Plane::parse(&text).map_err(|err| McpError::invalid_params(err.to_string()))
}

pub(super) fn parse_max_size(
    args: &Map<String, Value>,
    default_max_size: usize,
) -> Result<usize, McpError> {
    match integer_arg(args, &["max_size"], false)? {
        None => Ok(default_max_size),
        Some(0) => Err(McpError::invalid_params(
            "argument 'max_size' must be at least 1",
        )),
        Some(value) if value > MAX_IMAGE_SIZE => Err(McpError::invalid_params(format!(
            "argument 'max_size' must be at most {MAX_IMAGE_SIZE}"
        ))),
        Some(value) => Ok(value),
    }
}

pub(super) fn parse_window_args(args: &Map<String, Value>) -> Result<WindowChoice, McpError> {
    let has_window = has_non_null(args, &["window"]);
    let has_preset = has_non_null(args, &["window_preset"]);
    let has_center = has_non_null(args, &["window_center"]);
    let has_width = has_non_null(args, &["window_width"]);
    if has_center != has_width {
        return Err(McpError::invalid_params(
            "window_center and window_width must be provided together",
        ));
    }
    let count = usize::from(has_window) + usize::from(has_preset) + usize::from(has_center);
    if count > 1 {
        return Err(McpError::invalid_params(
            "specify only one window form: window, window_preset, or window_center/window_width",
        ));
    }
    if let Some((_, value)) = find_arg(args, &["window"])? {
        return match value {
            Value::String(text) => {
                if let Some(preset) = find_preset(text) {
                    Ok(WindowChoice::Preset(preset))
                } else {
                    let window = parse_explicit_window(text)?;
                    Ok(WindowChoice::Explicit(window))
                }
            }
            Value::Object(object) => {
                if let Some(name) = object
                    .get("preset")
                    .or_else(|| object.get("name"))
                    .and_then(Value::as_str)
                {
                    let preset = find_preset(name).ok_or_else(|| {
                        McpError::invalid_params(format!(
                            "unknown window preset '{name}'; valid presets: lung, soft-tissue, bone, brain"
                        ))
                    })?;
                    return Ok(WindowChoice::Preset(preset));
                }
                let center = object
                    .get("center")
                    .and_then(Value::as_f64)
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| {
                        McpError::invalid_params(
                            "window object requires a finite 'center' and 'width' or a 'preset'",
                        )
                    })?;
                let width = object
                    .get("width")
                    .and_then(Value::as_f64)
                    .filter(|value| value.is_finite() && *value > 0.0)
                    .ok_or_else(|| {
                        McpError::invalid_params("window object requires a finite 'width' > 0")
                    })?;
                Ok(WindowChoice::Explicit(Window { center, width }))
            }
            _ => Err(McpError::invalid_params(
                "argument 'window' must be a preset name, 'C,W' string, or window object",
            )),
        };
    }
    if let Some(name) = string_arg(args, &["window_preset"], false)? {
        let preset = find_preset(&name).ok_or_else(|| {
            McpError::invalid_params(format!(
                "unknown window preset '{name}'; valid presets: lung, soft-tissue, bone, brain"
            ))
        })?;
        return Ok(WindowChoice::Preset(preset));
    }
    if has_center {
        let center = number_arg(args, &["window_center"], true)?.expect("center required");
        let width = number_arg(args, &["window_width"], true)?.expect("width required");
        if width <= 0.0 {
            return Err(McpError::invalid_params(
                "argument 'window_width' must be > 0",
            ));
        }
        return Ok(WindowChoice::Explicit(Window { center, width }));
    }
    Ok(WindowChoice::ModalityDefault)
}
