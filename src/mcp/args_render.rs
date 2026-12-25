use serde_json::{Map, Value, json};

use crate::render::{CropRect, Plane, Window};

use super::args::{
    check_allowed_keys, has_non_null, integer_arg, number_arg, parse_common_directory,
    parse_max_size, parse_plane, parse_series_uid, parse_window_args,
};
use super::{MAX_IMAGE_SIZE, McpError, WindowChoice};

pub(super) fn parse_explicit_window(text: &str) -> Result<Window, McpError> {
    Window::parse(text).map_err(|err| {
        McpError::invalid_params(format!(
            "{err}; expected 'C,W' or preset lung, soft-tissue, bone, brain"
        ))
    })
}

pub(super) fn parse_boolish(value: &Value, name: &str) -> Result<bool, McpError> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "full" | "detail" | "detailed" => Ok(true),
            "false" | "0" | "no" | "compact" => Ok(false),
            _ => Err(McpError::invalid_params(format!(
                "argument '{name}' must be a boolean or 'compact'/'full'"
            ))),
        },
        _ => Err(McpError::invalid_params(format!(
            "argument '{name}' must be a boolean"
        ))),
    }
}

pub(super) fn parse_detail_arg(args: &Map<String, Value>) -> Result<bool, McpError> {
    let mut detail = false;
    if let Some(value) = args.get("detail").filter(|value| !value.is_null()) {
        detail = parse_boolish(value, "detail")?;
    }
    if let Some(value) = args.get("compact").filter(|value| !value.is_null()) {
        detail = !parse_boolish(value, "compact")?;
    }
    Ok(detail)
}

pub(super) fn finite_crop_number(value: &Value, name: &str) -> Result<f64, McpError> {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or_else(|| McpError::invalid_params(format!("crop field '{name}' must be finite")))
}

pub(super) fn parse_crop_value(value: &Value) -> Result<CropRect, McpError> {
    let (x, y, width, height) = match value {
        Value::Object(object) => {
            let x = object
                .get("x")
                .or_else(|| object.get("x0"))
                .or_else(|| object.get("left"))
                .ok_or_else(|| McpError::invalid_params("crop object requires 'x'"))?;
            let y = object
                .get("y")
                .or_else(|| object.get("y0"))
                .or_else(|| object.get("top"))
                .ok_or_else(|| McpError::invalid_params("crop object requires 'y'"))?;
            if let (Some(width), Some(height)) = (object.get("width"), object.get("height")) {
                (
                    finite_crop_number(x, "x")?,
                    finite_crop_number(y, "y")?,
                    finite_crop_number(width, "width")?,
                    finite_crop_number(height, "height")?,
                )
            } else if let (Some(x1), Some(y1)) = (object.get("x1"), object.get("y1")) {
                let x = finite_crop_number(x, "x")?;
                let y = finite_crop_number(y, "y")?;
                let x1 = finite_crop_number(x1, "x1")?;
                let y1 = finite_crop_number(y1, "y1")?;
                (x, y, x1 - x, y1 - y)
            } else {
                return Err(McpError::invalid_params(
                    "crop object requires x/y/width/height or x/y/x1/y1",
                ));
            }
        }
        Value::Array(items) if items.len() == 4 => (
            finite_crop_number(&items[0], "x")?,
            finite_crop_number(&items[1], "y")?,
            finite_crop_number(&items[2], "width")?,
            finite_crop_number(&items[3], "height")?,
        ),
        Value::String(text) => {
            let parts: Vec<&str> = text.split([',', 'x', 'X']).map(str::trim).collect();
            if parts.len() != 4 {
                return Err(McpError::invalid_params(
                    "crop string must be 'x,y,width,height'",
                ));
            }
            let parse = |part: &str, name: &str| -> Result<f64, McpError> {
                part.parse::<f64>()
                    .ok()
                    .filter(|number| number.is_finite())
                    .ok_or_else(|| {
                        McpError::invalid_params(format!("invalid crop {name} '{part}'"))
                    })
            };
            (
                parse(parts[0], "x")?,
                parse(parts[1], "y")?,
                parse(parts[2], "width")?,
                parse(parts[3], "height")?,
            )
        }
        _ => {
            return Err(McpError::invalid_params(
                "crop must be an object {x,y,width,height}, array [x,y,width,height], or string",
            ));
        }
    };
    if x < 0.0 || y < 0.0 || width <= 0.0 || height <= 0.0 {
        return Err(McpError::invalid_params(
            "crop requires x >= 0, y >= 0, width > 0, and height > 0",
        ));
    }
    Ok(CropRect {
        x,
        y,
        width,
        height,
    })
}

pub(super) fn parse_crop_arg(args: &Map<String, Value>) -> Result<Option<CropRect>, McpError> {
    if let Some(value) = args.get("crop").filter(|value| !value.is_null()) {
        return parse_crop_value(value).map(Some);
    }
    let has_flat = ["crop_x", "crop_y", "crop_width", "crop_height"]
        .iter()
        .any(|key| args.get(*key).is_some_and(|value| !value.is_null()));
    if has_flat {
        let x = number_arg(args, &["crop_x"], true)?.expect("crop_x required");
        let y = number_arg(args, &["crop_y"], true)?.expect("crop_y required");
        let width = number_arg(args, &["crop_width"], true)?.expect("crop_width required");
        let height = number_arg(args, &["crop_height"], true)?.expect("crop_height required");
        if x < 0.0 || y < 0.0 || width <= 0.0 || height <= 0.0 {
            return Err(McpError::invalid_params(
                "crop requires crop_x >= 0, crop_y >= 0, crop_width > 0, and crop_height > 0",
            ));
        }
        return Ok(Some(CropRect {
            x,
            y,
            width,
            height,
        }));
    }
    Ok(None)
}

pub(super) fn parse_zoom_arg(args: &Map<String, Value>) -> Result<f64, McpError> {
    match number_arg(args, &["zoom"], false)? {
        Some(zoom) if zoom > 0.0 => Ok(zoom),
        Some(_) => Err(McpError::invalid_params("argument 'zoom' must be > 0")),
        None => Ok(1.0),
    }
}

pub(super) struct RenderArgs {
    pub(super) directory: String,
    pub(super) series_uid: String,
    pub(super) plane: Plane,
    pub(super) index: Option<usize>,
    pub(super) window: WindowChoice,
    pub(super) max_size: usize,
    pub(super) detail: bool,
    pub(super) crop: Option<CropRect>,
    pub(super) zoom: f64,
}

pub(super) fn parse_render_args(
    args: &Map<String, Value>,
    require_index: bool,
    default_max_size: usize,
) -> Result<RenderArgs, McpError> {
    let allowed: &[&str] = if require_index {
        &[
            "directory",
            "dir",
            "path",
            "series_uid",
            "series",
            "plane",
            "index",
            "window",
            "window_preset",
            "window_center",
            "window_width",
            "max_size",
            "detail",
            "compact",
            "crop",
            "crop_x",
            "crop_y",
            "crop_width",
            "crop_height",
            "zoom",
        ]
    } else {
        &[
            "directory",
            "dir",
            "path",
            "series_uid",
            "series",
            "plane",
            "window",
            "window_preset",
            "window_center",
            "window_width",
            "max_size",
            "detail",
            "compact",
            "crop",
            "crop_x",
            "crop_y",
            "crop_width",
            "crop_height",
            "zoom",
        ]
    };
    check_allowed_keys(args, allowed)?;
    let directory = parse_common_directory(args)?;
    let series_uid = parse_series_uid(args)?;
    let plane = parse_plane(args)?;
    let index = if require_index {
        Some(integer_arg(args, &["index"], true)?.expect("index required"))
    } else {
        None
    };
    let window = parse_window_args(args)?;
    let max_size = parse_max_size(args, default_max_size)?;
    let detail = parse_detail_arg(args)?;
    let crop = parse_crop_arg(args)?;
    let zoom = parse_zoom_arg(args)?;
    Ok(RenderArgs {
        directory,
        series_uid,
        plane,
        index,
        window,
        max_size,
        detail,
        crop,
        zoom,
    })
}

pub(super) struct RenderRefArgs {
    pub(super) plane: Plane,
    pub(super) index: usize,
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) max_size: Option<usize>,
    pub(super) crop: Option<CropRect>,
    pub(super) zoom: f64,
}

pub(super) fn nested_render_ref_map(args: &Map<String, Value>) -> Option<&Map<String, Value>> {
    for key in [
        "image",
        "render",
        "image_ref",
        "render_ref",
        "render_reference",
    ] {
        if let Some(Value::Object(object)) = args.get(key)
            && (object.contains_key("plane")
                || object.contains_key("index")
                || object.contains_key("size"))
        {
            return Some(object);
        }
    }
    None
}

pub(super) fn lookup_value<'a>(
    args: &'a Map<String, Value>,
    nested: Option<&'a Map<String, Value>>,
    keys: &[&str],
) -> Option<&'a Value> {
    if let Some(nested) = nested {
        for key in keys {
            if let Some(value) = nested.get(*key)
                && !value.is_null()
            {
                return Some(value);
            }
        }
    }
    for key in keys {
        if let Some(value) = args.get(*key)
            && !value.is_null()
        {
            return Some(value);
        }
    }
    None
}

pub(super) fn parse_size_value(value: &Value) -> Result<(usize, usize), McpError> {
    match value {
        Value::Object(object) => {
            let width = object
                .get("width")
                .and_then(Value::as_u64)
                .or_else(|| object.get("cols").and_then(Value::as_u64))
                .ok_or_else(|| {
                    McpError::invalid_params("render size object requires integer 'width'")
                })?;
            let height = object
                .get("height")
                .and_then(Value::as_u64)
                .or_else(|| object.get("rows").and_then(Value::as_u64))
                .ok_or_else(|| {
                    McpError::invalid_params("render size object requires integer 'height'")
                })?;
            Ok((
                usize::try_from(width)
                    .map_err(|_| McpError::invalid_params("render size width is too large"))?,
                usize::try_from(height)
                    .map_err(|_| McpError::invalid_params("render size height is too large"))?,
            ))
        }
        Value::Array(items) if items.len() == 2 => {
            let width = items[0]
                .as_u64()
                .ok_or_else(|| McpError::invalid_params("render size width must be an integer"))?;
            let height = items[1]
                .as_u64()
                .ok_or_else(|| McpError::invalid_params("render size height must be an integer"))?;
            Ok((
                usize::try_from(width)
                    .map_err(|_| McpError::invalid_params("render size width is too large"))?,
                usize::try_from(height)
                    .map_err(|_| McpError::invalid_params("render size height is too large"))?,
            ))
        }
        Value::String(text) => {
            let parts: Vec<&str> = text
                .split(['x', 'X', ',', ' '])
                .filter(|p| !p.is_empty())
                .collect();
            if parts.len() != 2 {
                return Err(McpError::invalid_params(
                    "render size string must be 'WIDTHxHEIGHT'",
                ));
            }
            let parse = |part: &str| -> Result<usize, McpError> {
                part.parse::<usize>()
                    .ok()
                    .filter(|value| *value > 0)
                    .ok_or_else(|| {
                        McpError::invalid_params(format!("invalid render size '{part}'"))
                    })
            };
            Ok((parse(parts[0])?, parse(parts[1])?))
        }
        _ => Err(McpError::invalid_params(
            "render size must be an object {width,height}, [width,height], or 'WIDTHxHEIGHT'",
        )),
    }
}

pub(super) fn parse_image_ref(
    args: &Map<String, Value>,
    is_region: bool,
) -> Result<Option<RenderRefArgs>, McpError> {
    let nested = nested_render_ref_map(args);
    let has_render_keys = nested.is_some()
        || ["plane", "image_plane", "render_plane"]
            .iter()
            .any(|key| args.get(*key).is_some_and(|value| !value.is_null()));
    if !has_render_keys {
        return Ok(None);
    }
    let plane_value = lookup_value(args, nested, &["plane", "image_plane", "render_plane"])
        .ok_or_else(|| {
            McpError::invalid_params(
                "image coordinates require the render's plane, index, and size",
            )
        })?;
    let plane_text = plane_value
        .as_str()
        .ok_or_else(|| McpError::invalid_params("render plane must be a string"))?;
    let plane =
        Plane::parse(plane_text).map_err(|err| McpError::invalid_params(err.to_string()))?;
    let index_value = lookup_value(args, nested, &["index", "image_index", "render_index"])
        .ok_or_else(|| {
            McpError::invalid_params(
                "image coordinates require the render's plane, index, and size",
            )
        })?;
    let index_u64 = index_value
        .as_u64()
        .ok_or_else(|| McpError::invalid_params("render index must be a non-negative integer"))?;
    let index = usize::try_from(index_u64)
        .map_err(|_| McpError::invalid_params("render index is too large"))?;
    let size_value = lookup_value(args, nested, &["size", "image_size", "render_size"]);
    let (width, height) = if let Some(size_value) = size_value {
        parse_size_value(size_value)?
    } else if let Some(nested) = nested
        && let (Some(width), Some(height)) = (nested.get("width"), nested.get("height"))
    {
        parse_size_value(&json!({"width": width, "height": height}))?
    } else if is_region {
        let width = lookup_value(args, nested, &["image_width", "render_width"])
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                McpError::invalid_params(
                    "image coordinates require the render's plane, index, and size",
                )
            })?;
        let height = lookup_value(args, nested, &["image_height", "render_height"])
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                McpError::invalid_params(
                    "image coordinates require the render's plane, index, and size",
                )
            })?;
        (
            usize::try_from(width)
                .map_err(|_| McpError::invalid_params("render width is too large"))?,
            usize::try_from(height)
                .map_err(|_| McpError::invalid_params("render height is too large"))?,
        )
    } else {
        let width = lookup_value(args, nested, &["width", "image_width", "render_width"])
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                McpError::invalid_params(
                    "image coordinates require the render's plane, index, and size",
                )
            })?;
        let height = lookup_value(args, nested, &["height", "image_height", "render_height"])
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                McpError::invalid_params(
                    "image coordinates require the render's plane, index, and size",
                )
            })?;
        (
            usize::try_from(width)
                .map_err(|_| McpError::invalid_params("render width is too large"))?,
            usize::try_from(height)
                .map_err(|_| McpError::invalid_params("render height is too large"))?,
        )
    };
    if width == 0 || height == 0 || width > MAX_IMAGE_SIZE || height > MAX_IMAGE_SIZE {
        return Err(McpError::invalid_params(format!(
            "render size must be in 1..={MAX_IMAGE_SIZE} on each side"
        )));
    }
    let max_size = lookup_value(args, nested, &["max_size"])
        .map(|value| {
            let raw = value.as_u64().ok_or_else(|| {
                McpError::invalid_params("render max_size must be a positive integer")
            })?;
            let parsed = usize::try_from(raw)
                .map_err(|_| McpError::invalid_params("render max_size is too large"))?;
            if parsed == 0 || parsed > MAX_IMAGE_SIZE {
                return Err(McpError::invalid_params(format!(
                    "render max_size must be in 1..={MAX_IMAGE_SIZE}"
                )));
            }
            Ok(parsed)
        })
        .transpose()?;
    let crop = if has_non_null(
        args,
        &["crop", "crop_x", "crop_y", "crop_width", "crop_height"],
    ) {
        parse_crop_arg(args)?
    } else if let Some(nested) = nested {
        parse_crop_arg(nested)?
    } else {
        None
    };
    let zoom = lookup_value(args, nested, &["zoom"])
        .map(|value| {
            value
                .as_f64()
                .filter(|number| number.is_finite() && *number > 0.0)
                .ok_or_else(|| McpError::invalid_params("render zoom must be > 0"))
        })
        .transpose()?
        .unwrap_or(1.0);
    Ok(Some(RenderRefArgs {
        plane,
        index,
        width,
        height,
        max_size,
        crop,
        zoom,
    }))
}
