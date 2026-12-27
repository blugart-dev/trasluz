use serde_json::{Map, Value};

use super::McpError;
use super::args::{
    check_allowed_keys, has_non_null, integer_arg, number_arg, parse_common_directory,
    parse_series_uid, string_arg,
};
use super::args_render::{
    RenderRefArgs, lookup_value, nested_render_ref_map, parse_detail_arg, parse_image_ref,
};

pub(super) enum ProbeTarget {
    Voxel {
        x: usize,
        y: usize,
        z: usize,
    },
    Image {
        render: RenderRefArgs,
        column: usize,
        row: usize,
    },
}

pub(super) struct ProbeArgs {
    pub(super) directory: String,
    pub(super) series_uid: String,
    pub(super) target: ProbeTarget,
}

pub(super) fn parse_voxel_text(text: &str) -> Result<(usize, usize, usize), McpError> {
    let parts: Vec<&str> = text.split(',').collect();
    if parts.len() != 3 {
        return Err(McpError::invalid_params(format!(
            "invalid voxel '{text}'; expected x,y,z"
        )));
    }
    let parse_one = |part: &str, name: &str| -> Result<usize, McpError> {
        let trimmed = part.trim();
        if trimmed.is_empty() || !trimmed.chars().all(|c| c.is_ascii_digit()) {
            return Err(McpError::invalid_params(format!(
                "invalid --voxel {name}; expected a non-negative integer"
            )));
        }
        trimmed
            .parse::<usize>()
            .map_err(|_| McpError::invalid_params(format!("voxel {name} is too large")))
    };
    Ok((
        parse_one(parts[0], "x")?,
        parse_one(parts[1], "y")?,
        parse_one(parts[2], "z")?,
    ))
}

pub(super) fn parse_probe_args(args: &Map<String, Value>) -> Result<ProbeArgs, McpError> {
    check_allowed_keys(
        args,
        &[
            "directory",
            "dir",
            "path",
            "series_uid",
            "series",
            "x",
            "y",
            "z",
            "voxel",
            "detail",
            "compact",
            "plane",
            "image_plane",
            "render_plane",
            "index",
            "image_index",
            "render_index",
            "size",
            "image_size",
            "render_size",
            "width",
            "height",
            "image_width",
            "image_height",
            "render_width",
            "render_height",
            "max_size",
            "crop",
            "crop_x",
            "crop_y",
            "crop_width",
            "crop_height",
            "zoom",
            "column",
            "col",
            "row",
            "image_x",
            "image_y",
            "image_column",
            "image_row",
            "image_col",
            "image",
            "render",
            "image_ref",
            "render_ref",
            "render_reference",
        ],
    )?;
    let directory = parse_common_directory(args)?;
    let series_uid = parse_series_uid(args)?;
    // It is accepted, as in the other tools, and there is nothing more to say.
    parse_detail_arg(args)?;
    if let Some(render) = parse_image_ref(args, false)? {
        if has_non_null(args, &["voxel"]) {
            return Err(McpError::invalid_params(
                "specify either voxel or render image coordinates, not both",
            ));
        }
        let nested = nested_render_ref_map(args);
        let coord_map = args
            .get("image")
            .or_else(|| args.get("render"))
            .and_then(Value::as_object)
            .or(nested);
        let nested_col = coord_map.and_then(|object| {
            ["column", "col", "x", "image_x", "image_column"]
                .iter()
                .find_map(|key| object.get(*key).filter(|value| !value.is_null()))
        });
        let nested_row = coord_map.and_then(|object| {
            ["row", "y", "image_y", "image_row"]
                .iter()
                .find_map(|key| object.get(*key).filter(|value| !value.is_null()))
        });
        let top_col = lookup_value(
            args,
            None,
            &["image_column", "image_col", "column", "col", "image_x"],
        );
        let top_row = lookup_value(args, None, &["image_row", "row", "image_y"]);
        let col_value = nested_col
            .or(top_col)
            .or_else(|| lookup_value(args, None, &["x"]));
        let row_value = nested_row
            .or(top_row)
            .or_else(|| lookup_value(args, None, &["y"]));
        let parse_coord = |value: Option<&Value>, name: &str| -> Result<usize, McpError> {
            let value = value.ok_or_else(|| {
                McpError::invalid_params(format!(
                    "image coordinates require render image column and row ({name})"
                ))
            })?;
            let raw = value.as_u64().ok_or_else(|| {
                McpError::invalid_params(format!(
                    "image coordinate '{name}' must be a non-negative integer"
                ))
            })?;
            usize::try_from(raw).map_err(|_| {
                McpError::invalid_params(format!("image coordinate '{name}' is too large"))
            })
        };
        let column = parse_coord(col_value, "column")?;
        let row = parse_coord(row_value, "row")?;
        return Ok(ProbeArgs {
            directory,
            series_uid,
            target: ProbeTarget::Image {
                render,
                column,
                row,
            },
        });
    }
    let x_arg = integer_arg(args, &["x"], false)?;
    let y_arg = integer_arg(args, &["y"], false)?;
    let z_arg = integer_arg(args, &["z"], false)?;
    let voxel_arg = string_arg(args, &["voxel"], false)?;
    let has_coords = x_arg.is_some() || y_arg.is_some() || z_arg.is_some();
    let (x, y, z) = if let Some(text) = voxel_arg {
        if has_coords {
            return Err(McpError::invalid_params(
                "specify either voxel or x/y/z, not both",
            ));
        }
        parse_voxel_text(&text)?
    } else {
        let x = x_arg.ok_or_else(|| McpError::invalid_params("missing required argument 'x'"))?;
        let y = y_arg.ok_or_else(|| McpError::invalid_params("missing required argument 'y'"))?;
        let z = z_arg.ok_or_else(|| McpError::invalid_params("missing required argument 'z'"))?;
        (x, y, z)
    };
    Ok(ProbeArgs {
        directory,
        series_uid,
        target: ProbeTarget::Voxel { x, y, z },
    })
}

#[derive(Clone)]
pub(super) enum RegionShape {
    Rectangle {
        x: usize,
        y: usize,
        width: usize,
        height: usize,
    },
    CirclePixels {
        center_x: f64,
        center_y: f64,
        radius: f64,
    },
    CircleMm {
        center_x: f64,
        center_y: f64,
        radius_mm: f64,
    },
}

pub(super) struct RegionArgs {
    pub(super) directory: String,
    pub(super) series_uid: String,
    pub(super) slice: usize,
    pub(super) shape: RegionShape,
    pub(super) image: Option<RenderRefArgs>,
}

pub(super) fn parse_region_args(args: &Map<String, Value>) -> Result<RegionArgs, McpError> {
    check_allowed_keys(
        args,
        &[
            "directory",
            "dir",
            "path",
            "series_uid",
            "series",
            "slice",
            "index",
            "z",
            "shape",
            "x",
            "y",
            "width",
            "height",
            "w",
            "h",
            "x0",
            "y0",
            "x1",
            "y1",
            "center_x",
            "center_y",
            "cx",
            "cy",
            "radius",
            "radius_mm",
            "detail",
            "compact",
            "plane",
            "image_plane",
            "render_plane",
            "image_index",
            "render_index",
            "size",
            "image_size",
            "render_size",
            "image_width",
            "image_height",
            "render_width",
            "render_height",
            "max_size",
            "crop",
            "crop_x",
            "crop_y",
            "crop_width",
            "crop_height",
            "zoom",
            "image",
            "render",
            "image_ref",
            "render_ref",
            "render_reference",
        ],
    )?;
    let directory = parse_common_directory(args)?;
    let series_uid = parse_series_uid(args)?;
    // It is accepted, as in the other tools, and there is nothing more to say.
    parse_detail_arg(args)?;
    let image = parse_image_ref(args, true)?;
    let slice = if image.is_some() {
        0
    } else {
        integer_arg(args, &["slice", "index", "z"], true)?.expect("slice required")
    };
    let shape_text = string_arg(args, &["shape"], true)?.expect("shape required");
    let shape_name = shape_text.trim().to_ascii_lowercase();
    let shape = match shape_name.as_str() {
        "rectangle" | "rect" => {
            let has_xywh = has_non_null(args, &["x", "y", "width", "height", "w", "h"]);
            let has_bounds = has_non_null(args, &["x0", "y0", "x1", "y1"]);
            if has_xywh && has_bounds {
                return Err(McpError::invalid_params(
                    "specify either x/y/width/height or x0/y0/x1/y1 for a rectangle",
                ));
            }
            if has_xywh {
                let x = integer_arg(args, &["x"], true)?.expect("x required");
                let y = integer_arg(args, &["y"], true)?.expect("y required");
                let width = integer_arg(args, &["width", "w"], true)?.expect("width required");
                let height = integer_arg(args, &["height", "h"], true)?.expect("height required");
                if width == 0 || height == 0 {
                    return Err(McpError::invalid_params(
                        "rectangle width and height must be positive",
                    ));
                }
                RegionShape::Rectangle {
                    x,
                    y,
                    width,
                    height,
                }
            } else if has_bounds {
                let x0 = integer_arg(args, &["x0"], true)?.expect("x0 required");
                let y0 = integer_arg(args, &["y0"], true)?.expect("y0 required");
                let x1 = integer_arg(args, &["x1"], true)?.expect("x1 required");
                let y1 = integer_arg(args, &["y1"], true)?.expect("y1 required");
                if x1 <= x0 || y1 <= y0 {
                    return Err(McpError::invalid_params(
                        "rectangle bounds require x1 > x0 and y1 > y0",
                    ));
                }
                RegionShape::Rectangle {
                    x: x0,
                    y: y0,
                    width: x1 - x0,
                    height: y1 - y0,
                }
            } else {
                return Err(McpError::invalid_params(
                    "rectangle requires x, y, width, height (or x0, y0, x1, y1)",
                ));
            }
        }
        "circle" => {
            let center_x = match number_arg(args, &["center_x", "cx"], false)? {
                Some(value) => value,
                None => number_arg(args, &["x"], false)?.ok_or_else(|| {
                    McpError::invalid_params("circle requires center_x (or x) and center_y (or y)")
                })?,
            };
            let center_y = match number_arg(args, &["center_y", "cy"], false)? {
                Some(value) => value,
                None => number_arg(args, &["y"], false)?.ok_or_else(|| {
                    McpError::invalid_params("circle requires center_x (or x) and center_y (or y)")
                })?,
            };
            let radius = number_arg(args, &["radius"], false)?;
            let radius_mm = number_arg(args, &["radius_mm"], false)?;
            match (radius, radius_mm) {
                (Some(radius), None) if radius > 0.0 => RegionShape::CirclePixels {
                    center_x,
                    center_y,
                    radius,
                },
                (None, Some(radius_mm)) if radius_mm > 0.0 => RegionShape::CircleMm {
                    center_x,
                    center_y,
                    radius_mm,
                },
                (Some(_), Some(_)) => {
                    return Err(McpError::invalid_params(
                        "specify only one of radius or radius_mm",
                    ));
                }
                _ => {
                    return Err(McpError::invalid_params(
                        "circle requires a finite radius > 0 or radius_mm > 0",
                    ));
                }
            }
        }
        other => {
            return Err(McpError::invalid_params(format!(
                "invalid shape '{other}'; expected rectangle or circle"
            )));
        }
    };
    Ok(RegionArgs {
        directory,
        series_uid,
        slice,
        shape,
        image,
    })
}

pub(super) type BoxBounds = (usize, usize, usize, usize, usize, usize);

pub(super) struct ExtremaArgs {
    pub(super) directory: String,
    pub(super) series_uid: String,
    pub(super) bounds: Option<BoxBounds>,
}

pub(super) fn parse_usize_value(value: &Value, name: &str) -> Result<usize, McpError> {
    let raw = value.as_u64().ok_or_else(|| {
        McpError::invalid_params(format!("'{name}' must be a non-negative integer"))
    })?;
    usize::try_from(raw).map_err(|_| McpError::invalid_params(format!("'{name}' is too large")))
}

pub(super) fn parse_bounds_from_map(
    map: &Map<String, Value>,
) -> Result<Option<BoxBounds>, McpError> {
    let get_bound = |keys: &[&str]| -> Result<Option<usize>, McpError> {
        for key in keys {
            if let Some(value) = map.get(*key).filter(|value| !value.is_null()) {
                return parse_usize_value(value, key).map(Some);
            }
        }
        Ok(None)
    };
    if let (Some(x0), Some(y0), Some(z0), Some(x1), Some(y1), Some(z1)) = (
        get_bound(&["x0"])?,
        get_bound(&["y0"])?,
        get_bound(&["z0"])?,
        get_bound(&["x1"])?,
        get_bound(&["y1"])?,
        get_bound(&["z1"])?,
    ) {
        if x1 <= x0 || y1 <= y0 || z1 <= z0 {
            return Err(McpError::invalid_params(
                "box requires x1 > x0, y1 > y0, and z1 > z0",
            ));
        }
        return Ok(Some((x0, y0, z0, x1, y1, z1)));
    }
    if let (Some(x), Some(y), Some(z), Some(width), Some(height), Some(depth)) = (
        get_bound(&["x"])?,
        get_bound(&["y"])?,
        get_bound(&["z"])?,
        get_bound(&["width", "w"])?,
        get_bound(&["height", "h"])?,
        get_bound(&["depth", "d"])?,
    ) {
        if width == 0 || height == 0 || depth == 0 {
            return Err(McpError::invalid_params(
                "box width, height, and depth must be positive",
            ));
        }
        let x1 = x
            .checked_add(width)
            .ok_or_else(|| McpError::invalid_params("box x extent overflow"))?;
        let y1 = y
            .checked_add(height)
            .ok_or_else(|| McpError::invalid_params("box y extent overflow"))?;
        let z1 = z
            .checked_add(depth)
            .ok_or_else(|| McpError::invalid_params("box z extent overflow"))?;
        return Ok(Some((x, y, z, x1, y1, z1)));
    }
    let any = [
        "x0", "y0", "z0", "x1", "y1", "z1", "x", "y", "z", "width", "height", "depth",
    ]
    .iter()
    .any(|key| map.get(*key).is_some_and(|value| !value.is_null()));
    if any {
        return Err(McpError::invalid_params(
            "box requires x0,y0,z0,x1,y1,z1 or x,y,z,width,height,depth",
        ));
    }
    Ok(None)
}

pub(super) fn parse_extrema_args(args: &Map<String, Value>) -> Result<ExtremaArgs, McpError> {
    check_allowed_keys(
        args,
        &[
            "directory",
            "dir",
            "path",
            "series_uid",
            "series",
            "detail",
            "compact",
            "box",
            "x0",
            "y0",
            "z0",
            "x1",
            "y1",
            "z1",
            "x",
            "y",
            "z",
            "width",
            "height",
            "depth",
            "w",
            "h",
            "d",
        ],
    )?;
    let directory = parse_common_directory(args)?;
    let series_uid = parse_series_uid(args)?;
    // It is accepted, as in the other tools, and there is nothing more to say.
    parse_detail_arg(args)?;
    let bounds = if let Some(box_value) = args.get("box").filter(|value| !value.is_null()) {
        match box_value {
            Value::Object(object) => parse_bounds_from_map(object)?,
            Value::Array(items) if items.len() == 6 => {
                let values: Vec<usize> = items
                    .iter()
                    .enumerate()
                    .map(|(index, value)| parse_usize_value(value, &format!("box[{index}]")))
                    .collect::<Result<_, _>>()?;
                if values[3] <= values[0] || values[4] <= values[1] || values[5] <= values[2] {
                    return Err(McpError::invalid_params(
                        "box requires x1 > x0, y1 > y0, and z1 > z0",
                    ));
                }
                Some((
                    values[0], values[1], values[2], values[3], values[4], values[5],
                ))
            }
            Value::String(text) => {
                let parts: Vec<&str> = text.split(',').map(str::trim).collect();
                if parts.len() != 6 {
                    return Err(McpError::invalid_params(
                        "box string must be 'x0,y0,z0,x1,y1,z1'",
                    ));
                }
                let mut values = Vec::new();
                for (index, part) in parts.iter().enumerate() {
                    values.push(part.parse::<usize>().map_err(|_| {
                        McpError::invalid_params(format!("invalid box coordinate {index}"))
                    })?);
                }
                if values[3] <= values[0] || values[4] <= values[1] || values[5] <= values[2] {
                    return Err(McpError::invalid_params(
                        "box requires x1 > x0, y1 > y0, and z1 > z0",
                    ));
                }
                Some((
                    values[0], values[1], values[2], values[3], values[4], values[5],
                ))
            }
            _ => {
                return Err(McpError::invalid_params(
                    "box must be an object, [x0,y0,z0,x1,y1,z1] array, or comma-separated string",
                ));
            }
        }
    } else {
        parse_bounds_from_map(args)?
    };
    Ok(ExtremaArgs {
        directory,
        series_uid,
        bounds,
    })
}
