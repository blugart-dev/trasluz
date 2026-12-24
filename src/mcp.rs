//! Read-only Model Context Protocol (MCP) server over newline-delimited
//! JSON-RPC 2.0 on stdio, implemented with `serde_json` only.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use crate::error::Error;
use crate::render::{
    CropRect, Plane, RenderMetadata, RenderedImage, Window, encode_png, render_mip_capped_view,
    render_slice_capped_view, view_display_values, view_metadata,
};
use crate::volume::{
    Volume, load_selected_series_metadata, load_selected_series_metadata_private, safe_skip_reason,
    scan_series_metadata, scan_series_metadata_recursive, series_uid_appears_in_other_directory,
};

const LATEST_PROTOCOL_VERSION: &str = "2025-11-25";
const SUPPORTED_PROTOCOL_VERSIONS: [&str; 4] =
    ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
pub(crate) const DEFAULT_MAX_IMAGE_SIZE: usize = 768;
const MAX_IMAGE_SIZE: usize = 16_384;
pub(crate) const DEFAULT_MAX_VOLUME_MB: usize = 512;
pub(crate) const DEFAULT_MAX_CACHE_MB: usize = 1024;
const MAX_MESSAGE_BYTES: usize = 8 * 1024 * 1024;
static SERVER_SALT_COUNTER: AtomicU64 = AtomicU64::new(1);

const LIST_SERIES_TOOL: &str = "list_series";
const LIST_STUDIES_TOOL: &str = "list_studies";
const RENDER_SLICE_TOOL: &str = "render_slice";
const RENDER_MIP_TOOL: &str = "render_mip";
const PROBE_VOXEL_TOOL: &str = "probe_voxel";
const REGION_STATISTICS_TOOL: &str = "region_statistics";
const VOLUME_EXTREMA_TOOL: &str = "volume_extrema";
const LINE_PROFILE_TOOL: &str = "line_profile";

#[derive(Debug)]
struct McpError {
    code: i64,
    message: String,
}

impl McpError {
    fn invalid_params(message: impl Into<String>) -> Self {
        Self {
            code: -32602,
            message: message.into(),
        }
    }

    fn method_not_found(method: &str) -> Self {
        Self {
            code: -32601,
            message: format!("method not found: {method}"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Preset {
    name: &'static str,
    center: f64,
    width: f64,
}

const PRESETS: [Preset; 4] = [
    Preset {
        name: "lung",
        center: -600.0,
        width: 1500.0,
    },
    Preset {
        name: "soft-tissue",
        center: 40.0,
        width: 400.0,
    },
    Preset {
        name: "bone",
        center: 400.0,
        width: 1800.0,
    },
    Preset {
        name: "brain",
        center: 40.0,
        width: 80.0,
    },
];

fn find_preset(text: &str) -> Option<Preset> {
    let normalized = text.trim().to_ascii_lowercase().replace('_', "-");
    let normalized = if normalized == "soft tissue" {
        "soft-tissue".to_string()
    } else {
        normalized
    };
    PRESETS
        .iter()
        .copied()
        .find(|preset| preset.name == normalized)
}

#[derive(Debug, Clone, Copy)]
enum WindowChoice {
    Explicit(Window),
    Preset(Preset),
    ModalityDefault,
}

#[derive(Debug, Clone)]
struct WindowInfo {
    center: f64,
    width: f64,
    source: &'static str,
    name: Option<&'static str>,
    modality: Option<String>,
    background_ignored: Option<usize>,
    sample_count: Option<usize>,
}

fn window_json(info: &WindowInfo) -> Value {
    let mut map = Map::new();
    map.insert("center".to_string(), json!(info.center));
    map.insert("width".to_string(), json!(info.width));
    map.insert("source".to_string(), json!(info.source));
    if let Some(name) = info.name {
        map.insert("name".to_string(), json!(name));
        map.insert("preset".to_string(), json!(name));
    }
    if let Some(modality) = &info.modality {
        map.insert("modality".to_string(), json!(modality));
    }
    if let Some(count) = info.background_ignored {
        map.insert("background_ignored".to_string(), json!(count));
    }
    if let Some(count) = info.sample_count {
        map.insert("sample_count".to_string(), json!(count));
    }
    Value::Object(map)
}

fn quantile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.len() == 1 {
        return sorted[0];
    }
    let position = fraction * (sorted.len() - 1) as f64;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    let lower_value = sorted[lower];
    if lower == upper {
        lower_value
    } else {
        lower_value + (sorted[upper] - lower_value) * (position - lower as f64)
    }
}

fn compute_auto_window_from_values(
    values: &[f64],
    modality: &str,
) -> Result<(Window, WindowInfo), String> {
    let mut clean: Vec<f64> = values
        .iter()
        .copied()
        .filter(|value| value.is_finite())
        .collect();
    if clean.is_empty() {
        return Err("cannot compute automatic window: no finite displayed values".to_string());
    }
    clean.sort_by(f64::total_cmp);
    let total = clean.len();
    // Background in projected slices (zero-filled outside the body or a
    // constant low-signal value) dominates the naive percentiles. Find the
    // largest repeated value in the lowest quartile and ignore it when it is
    // a clear background cluster (or an exact zero background).
    let low_quartile = clean[total / 4];
    let mut background: Option<(f64, usize)> = None;
    let mut index = 0usize;
    while index < total {
        let value = clean[index];
        let tolerance = 1e-12 * value.abs().max(1.0);
        let mut end = index + 1;
        while end < total && (clean[end] - value).abs() <= tolerance {
            end += 1;
        }
        let count = end - index;
        if value <= low_quartile
            && (value == 0.0 || count >= 2)
            && background.is_none_or(|(_, best)| count > best)
        {
            background = Some((value, count));
        }
        index = end;
    }
    let mut ignored = 0usize;
    let filtered: Vec<f64> = match background {
        Some((bg, count)) if bg == 0.0 || count >= 2 => {
            ignored = count;
            let tolerance = 1e-12 * bg.abs().max(1.0);
            clean
                .iter()
                .copied()
                .filter(|value| (*value - bg).abs() > tolerance)
                .collect()
        }
        _ => clean.clone(),
    };
    let data = if filtered.is_empty() {
        &clean
    } else {
        &filtered
    };
    let low = quantile(data, 0.02);
    let high = quantile(data, 0.98);
    let center = (low + high) * 0.5;
    let mut width = high - low;
    if !center.is_finite() || !width.is_finite() || width < 0.0 {
        return Err("cannot compute automatic window: non-finite percentiles".to_string());
    }
    if width == 0.0 {
        width = 1.0;
    }
    Ok((
        Window { center, width },
        WindowInfo {
            center,
            width,
            source: "auto",
            name: Some("auto"),
            modality: Some(modality.to_string()),
            background_ignored: Some(ignored),
            sample_count: Some(total),
        },
    ))
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        out.push(TABLE[(b0 >> 2) as usize] as char);
        match chunk.len() {
            1 => {
                out.push(TABLE[((b0 & 0x03) << 4) as usize] as char);
                out.push('=');
                out.push('=');
            }
            2 => {
                let b1 = chunk[1];
                out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
                out.push(TABLE[((b1 & 0x0F) << 2) as usize] as char);
                out.push('=');
            }
            _ => {
                let b1 = chunk[1];
                let b2 = chunk[2];
                out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
                out.push(TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char);
                out.push(TABLE[(b2 & 0x3F) as usize] as char);
            }
        }
    }
    out
}

fn success_response(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message}
    })
}

fn tool_text(text: impl Into<String>) -> Value {
    json!({"content": [{"type": "text", "text": text.into()}]})
}

fn tool_error(message: impl Into<String>) -> Value {
    json!({
        "content": [{"type": "text", "text": message.into()}],
        "isError": true
    })
}

fn tool_image_and_text(image: &RenderedImage, metadata: &Value) -> Result<Value, String> {
    let png = encode_png(image).map_err(|err| err.to_string())?;
    let text = serde_json::to_string(metadata)
        .map_err(|err| format!("JSON serialization failed: {err}"))?;
    Ok(json!({
        "content": [
            {
                "type": "image",
                "data": base64_encode(&png),
                "mimeType": "image/png"
            },
            {"type": "text", "text": text}
        ]
    }))
}

fn negotiate_protocol_version(requested: &str) -> &'static str {
    SUPPORTED_PROTOCOL_VERSIONS
        .iter()
        .copied()
        .find(|version| *version == requested)
        .unwrap_or(LATEST_PROTOCOL_VERSION)
}

fn voxel_axis_name(axis: usize) -> &'static str {
    match axis {
        0 => "x",
        1 => "y",
        _ => "z",
    }
}

#[allow(clippy::too_many_arguments)]
fn render_metadata_json(
    plane: Plane,
    index: Option<usize>,
    image: &RenderedImage,
    metadata: &RenderMetadata,
    window_info: &WindowInfo,
    warnings: &[String],
    detail: bool,
    crop: Option<CropRect>,
    zoom: Option<f64>,
) -> Value {
    let edge_json = |edge: crate::render::EdgeDirection| json!({"direction": edge.direction, "code": edge.code});
    let edges = metadata.screen_edges;
    let mapping = &metadata.image_mapping;
    let size = json!({"width": image.width, "height": image.height});
    let mut mapping_json = Map::new();
    mapping_json.insert("width".to_string(), json!(image.width));
    mapping_json.insert("height".to_string(), json!(image.height));
    mapping_json.insert("mm_per_pixel".to_string(), json!(metadata.mm_per_pixel));
    mapping_json.insert(
        "column_axis".to_string(),
        json!(voxel_axis_name(mapping.column_axis)),
    );
    mapping_json.insert(
        "row_axis".to_string(),
        json!(voxel_axis_name(mapping.row_axis)),
    );
    mapping_json.insert(
        "normal_axis".to_string(),
        json!(voxel_axis_name(mapping.normal_axis)),
    );
    mapping_json.insert(
        "column_direction".to_string(),
        json!(mapping.column_direction),
    );
    mapping_json.insert("row_direction".to_string(), json!(mapping.row_direction));
    mapping_json.insert(
        "normal_projection".to_string(),
        json!(mapping.normal_projection),
    );
    mapping_json.insert(
        "fixed_normal_voxel_index".to_string(),
        json!(mapping.fixed_normal_voxel_index),
    );
    mapping_json.insert(
        "voxel_affine_exact".to_string(),
        json!(mapping.voxel_affine_exact),
    );
    mapping_json.insert("origin_voxel".to_string(), json!(mapping.origin_voxel));
    mapping_json.insert(
        "column_step_voxel".to_string(),
        json!(mapping.column_step_voxel),
    );
    mapping_json.insert("row_step_voxel".to_string(), json!(mapping.row_step_voxel));
    mapping_json.insert("origin_axis_mm".to_string(), json!(mapping.origin_axis_mm));
    mapping_json.insert("column_step_mm".to_string(), json!(mapping.column_step_mm));
    mapping_json.insert("row_step_mm".to_string(), json!(mapping.row_step_mm));
    mapping_json.insert(
        "origin_patient_mm".to_string(),
        json!(mapping.origin_patient_mm),
    );
    mapping_json.insert(
        "column_step_patient_mm".to_string(),
        json!(mapping.column_step_patient_mm),
    );
    mapping_json.insert(
        "row_step_patient_mm".to_string(),
        json!(mapping.row_step_patient_mm),
    );
    mapping_json.insert(
        "pixel_axis_spacing_mm".to_string(),
        json!({
            "x": mapping.pixel_axis_spacing_mm[0],
            "y": mapping.pixel_axis_spacing_mm[1]
        }),
    );
    if detail {
        mapping_json.insert(
            "pixel_center_convention".to_string(),
            json!("integer (col,row) coordinates are pixel centers; col increases left-to-right, row increases top-to-bottom"),
        );
        mapping_json.insert(
            "slice_positions_mm".to_string(),
            json!(mapping.slice_positions_mm),
        );
        mapping_json.insert(
            "voxel_formula".to_string(),
            json!("voxel = origin_voxel + col * column_step_voxel + row * row_step_voxel (when voxel_affine_exact is true; for non-uniform slice positions use origin_axis_mm + col*column_step_mm + row*row_step_mm and slice_positions_mm)"),
        );
        mapping_json.insert(
            "patient_formula".to_string(),
            json!("patient_mm = origin_patient_mm + col * column_step_patient_mm + row * row_step_patient_mm"),
        );
    }
    if let Some(tilt) = mapping.gantry_tilt_deg {
        mapping_json.insert("gantry_tilt_deg".to_string(), json!(tilt));
        mapping_json.insert(
            "shear_slope_mm_per_mm".to_string(),
            json!(mapping.shear_slope_mm_per_mm.unwrap_or([0.0, 0.0])),
        );
        mapping_json.insert(
            "shear_corrected".to_string(),
            json!(mapping.shear_corrected),
        );
        mapping_json.insert("background_outside_data".to_string(), json!(true));
        if detail || mapping.shear_corrected {
            mapping_json.insert(
                "slice_drift_mm".to_string(),
                json!(mapping.slice_drift_mm.as_deref().unwrap_or(&[])),
            );
        }
        if detail {
            mapping_json.insert(
                "slice_origins_mm".to_string(),
                json!(mapping.slice_origins_mm.as_deref().unwrap_or(&[])),
            );
        }
        if mapping.shear_corrected {
            let formula = "virtual_mm = origin_axis_mm + col * column_step_mm + row * row_step_mm; locate the native slice index k (and interpolation weight) from virtual_mm along the slice axis (volume K) using slice_positions_mm; for each bracketing slice k, acquired_i = (virtual_mm[I] - slice_drift_mm[k][0]) / pixel_axis_spacing_mm.x and acquired_j = (virtual_mm[J] - slice_drift_mm[k][1]) / pixel_axis_spacing_mm.y, then blend acquired samples by the slice weight";
            mapping_json.insert("voxel_formula".to_string(), json!(formula));
            mapping_json.insert("shear_fallback_formula".to_string(), json!(formula));
        }
    }
    let mut metadata_json = json!({
        "plane": plane.as_str(),
        "index": index,
        "width": image.width,
        "height": image.height,
        "size": size,
        "mm_per_pixel": metadata.mm_per_pixel,
        "window": window_json(window_info),
        "screen_edges": {
            "left": edge_json(edges.left),
            "right": edge_json(edges.right),
            "top": edge_json(edges.top),
            "bottom": edge_json(edges.bottom)
        },
        "warnings": warnings,
        "image_mapping": Value::Object(mapping_json)
    });
    if detail {
        metadata_json["screen_edge_codes"] = json!({
            "left": edges.left.code,
            "right": edges.right.code,
            "top": edges.top.code,
            "bottom": edges.bottom.code
        });
        metadata_json["patient_directions"] = json!({
            "left": edges.left.direction,
            "right": edges.right.direction,
            "top": edges.top.direction,
            "bottom": edges.bottom.direction
        });
    }
    if let Some(tilt) = mapping.gantry_tilt_deg {
        metadata_json["gantry_tilt_deg"] = json!(tilt);
        metadata_json["shear_corrected"] = json!(mapping.shear_corrected);
    }
    if let Some(crop) = crop {
        metadata_json["crop"] = json!({
            "x": crop.x,
            "y": crop.y,
            "width": crop.width,
            "height": crop.height
        });
    }
    if let Some(zoom) = zoom
        && (zoom - 1.0).abs() > 1e-12
    {
        metadata_json["zoom"] = json!(zoom);
    }
    metadata_json
}

fn tools_list() -> Value {
    let directory_schema = json!({
        "type": "string",
        "description": "Directory relative to the server root (default '.'). Absolute paths, '..' components, and symbolic links/reparse points are rejected."
    });
    let window_properties = json!({
        "window": {
            "type": "string",
            "description": "Preset name (lung, soft-tissue, bone, brain) or explicit 'C,W' window."
        },
        "window_preset": {
            "type": "string",
            "enum": ["lung", "soft-tissue", "bone", "brain"],
            "description": "Named window preset (alternative to 'window')."
        },
        "window_center": {
            "type": "number",
            "description": "Explicit window center (requires window_width)."
        },
        "window_width": {
            "type": "number",
            "description": "Explicit window width > 0 (requires window_center)."
        }
    });
    let max_size_schema = json!({
        "type": "integer",
        "minimum": 1,
        "maximum": MAX_IMAGE_SIZE,
        "description": "Maximum returned image side in pixels (default 768 or server --max-size)."
    });
    let detail_schema = json!({
        "type": ["boolean", "string"],
        "description": "Compact by default; true/'full' includes verbose mapping arrays, slice positions, formulas, warnings and skipped entries."
    });
    let crop_schema = json!({
        "description": "Optional crop rectangle in pixels of the uncropped rendered image: {x,y,width,height}, {x,y,x1,y1}, [x,y,width,height], or 'x,y,width,height'."
    });
    let zoom_schema = json!({
        "type": "number",
        "exclusiveMinimum": 0,
        "description": "Optional magnification factor applied to the cropped region (default 1)."
    });
    let mut render_slice_props = Map::new();
    render_slice_props.insert("directory".to_string(), directory_schema.clone());
    render_slice_props.insert(
        "series_uid".to_string(),
        json!({"type": "string", "description": "SeriesInstanceUID to load."}),
    );
    render_slice_props.insert(
        "plane".to_string(),
        json!({"type": "string", "enum": ["axial", "coronal", "sagittal"]}),
    );
    render_slice_props.insert(
        "index".to_string(),
        json!({"type": "integer", "minimum": 0}),
    );
    if let Value::Object(window_map) = window_properties.clone() {
        for (key, value) in window_map {
            render_slice_props.insert(key, value);
        }
    }
    render_slice_props.insert("max_size".to_string(), max_size_schema.clone());
    render_slice_props.insert("detail".to_string(), detail_schema.clone());
    render_slice_props.insert("crop".to_string(), crop_schema.clone());
    render_slice_props.insert("zoom".to_string(), zoom_schema.clone());
    let mut render_mip_props = render_slice_props.clone();
    render_mip_props.remove("index");
    let pagination_props = json!({
        "detail": detail_schema,
        "recursive": {"type": "boolean", "description": "Traverse subdirectories recursively."},
        "limit": {"type": "integer", "minimum": 1, "maximum": 10000},
        "offset": {"type": "integer", "minimum": 0},
        "page": {"type": "integer", "minimum": 1},
        "page_size": {"type": "integer", "minimum": 1, "maximum": 10000}
    });
    let mut list_props = Map::new();
    list_props.insert("directory".to_string(), directory_schema.clone());
    if let Value::Object(map) = pagination_props {
        for (key, value) in map {
            list_props.insert(key, value);
        }
    }
    json!([
        {
            "name": LIST_SERIES_TOOL,
            "title": "List DICOM series",
            "description": "List usable series in a directory relative to the server root (compact by default; pass detail=true for skipped entries and verbose fields). Supplying recursive=true traverses subdirectories. Metadata only; never decodes pixel data.",
            "inputSchema": {
                "type": "object",
                "properties": Value::Object(list_props.clone())
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": LIST_STUDIES_TOOL,
            "title": "Discover studies and series recursively",
            "description": "Recursively discover studies and series under a directory with study/series descriptions and body part, date-free and without patient identifiers. Paginated by study and compact by default (detail=true adds warnings/skipped entries).",
            "inputSchema": {
                "type": "object",
                "properties": Value::Object(list_props.clone())
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": RENDER_SLICE_TOOL,
            "title": "Render a slice",
            "description": "Render an axial, coronal, or sagittal slice as an 8-bit grayscale PNG plus JSON metadata (plane, index, width/height, mm_per_pixel, window, and patient directions at screen edges). Images are capped on the long side (default 768 px) and mm_per_pixel matches the returned PNG.",
            "inputSchema": {
                "type": "object",
                "properties": Value::Object(render_slice_props),
                "required": ["series_uid", "plane", "index"]
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": RENDER_MIP_TOOL,
            "title": "Render a maximum-intensity projection",
            "description": "Render a maximum-intensity projection along the selected plane's normal axis as an 8-bit grayscale PNG plus JSON metadata (plane, null index, width/height, mm_per_pixel, window, and patient directions at screen edges). Images are capped on the long side (default 768 px) and mm_per_pixel matches the returned PNG.",
            "inputSchema": {
                "type": "object",
                "properties": Value::Object(render_mip_props),
                "required": ["series_uid", "plane"]
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": PROBE_VOXEL_TOOL,
            "title": "Probe a voxel",
            "description": "Return the rescaled value, patient-space millimetre position, and voxel used for native voxel coordinates (x=column, y=row, z=slice) or for image pixel coordinates supplied together with the render they refer to (plane, index, size; use x/y or column/row in that rendered image).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": directory_schema,
                    "series_uid": {"type": "string"},
                    "x": {"type": "integer", "minimum": 0},
                    "y": {"type": "integer", "minimum": 0},
                    "z": {"type": "integer", "minimum": 0},
                    "column": {"type": "integer", "minimum": 0},
                    "row": {"type": "integer", "minimum": 0},
                    "plane": {"type": "string", "enum": ["axial", "coronal", "sagittal"]},
                    "index": {"type": "integer", "minimum": 0},
                    "size": {"description": "Size {width,height} of the render being referred to."},
                    "max_size": max_size_schema.clone(),
                    "detail": detail_schema.clone()
                },
                "required": ["series_uid"]
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": REGION_STATISTICS_TOOL,
            "title": "Native-slice region statistics",
            "description": "Compute min, max, mean, population standard deviation, count and area in mm2 of a rectangle or circle in rescaled units. Coordinates are native slice pixels, or rendered-image pixels when plane, index, and size of the render are supplied (the mapped native voxel region is returned). Circles extending outside the slice/image are rejected rather than silently clipped.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": directory_schema,
                    "series_uid": {"type": "string"},
                    "slice": {"type": "integer", "minimum": 0, "description": "Native slice index."},
                    "shape": {"type": "string", "enum": ["rectangle", "circle"]},
                    "x": {"type": "integer", "minimum": 0},
                    "y": {"type": "integer", "minimum": 0},
                    "width": {"type": "integer", "minimum": 1},
                    "height": {"type": "integer", "minimum": 1},
                    "x0": {"type": "integer", "minimum": 0},
                    "y0": {"type": "integer", "minimum": 0},
                    "x1": {"type": "integer", "minimum": 1},
                    "y1": {"type": "integer", "minimum": 1},
                    "center_x": {"type": "number"},
                    "center_y": {"type": "number"},
                    "radius": {"type": "number", "exclusiveMinimum": 0},
                    "radius_mm": {"type": "number", "exclusiveMinimum": 0},
                    "plane": {"type": "string", "enum": ["axial", "coronal", "sagittal"]},
                    "index": {"type": "integer", "minimum": 0},
                    "size": {"description": "Size {width,height} of the render being referred to."},
                    "max_size": max_size_schema.clone(),
                    "detail": detail_schema.clone()
                },
                "required": ["series_uid", "shape"]
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": VOLUME_EXTREMA_TOOL,
            "title": "Volume or box maximum and minimum",
            "description": "Find the maximum and minimum rescaled values of a whole volume or an x0,y0,z0..x1,y1,z1 box (x1/y1/z1 exclusive), returning each value with its native voxel and patient-space millimetre position.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": directory_schema,
                    "series_uid": {"type": "string"},
                    "box": {"description": "{x0,y0,z0,x1,y1,z1}, {x,y,z,width,height,depth}, [x0,y0,z0,x1,y1,z1], or comma-separated string."},
                    "x0": {"type": "integer", "minimum": 0},
                    "y0": {"type": "integer", "minimum": 0},
                    "z0": {"type": "integer", "minimum": 0},
                    "x1": {"type": "integer", "minimum": 1},
                    "y1": {"type": "integer", "minimum": 1},
                    "z1": {"type": "integer", "minimum": 1},
                    "detail": detail_schema.clone()
                },
                "required": ["series_uid"]
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": LINE_PROFILE_TOOL,
            "title": "Line profile between two points",
            "description": "Sample rescaled values along a straight line between two voxel or patient-space millimetre points, returning each sample's patient position, nearest voxel, value, and cumulative distance in millimetres plus the total length_mm.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": directory_schema,
                    "series_uid": {"type": "string"},
                    "start": {"description": "Start point {x,y,z} voxel indices or {patient_mm:[x,y,z]}."},
                    "end": {"description": "End point {x,y,z} voxel indices or {patient_mm:[x,y,z]}."},
                    "start_mm": {"description": "Start patient-space point [x,y,z] in mm."},
                    "end_mm": {"description": "End patient-space point [x,y,z] in mm."},
                    "step_mm": {"type": "number", "exclusiveMinimum": 0},
                    "samples": {"type": "integer", "minimum": 2},
                    "detail": detail_schema.clone()
                },
                "required": ["series_uid"]
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }
    ])
}

fn write_json_line<W: Write>(writer: &mut W, value: &Value) -> io::Result<()> {
    let text = serde_json::to_string(value)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    writer.write_all(text.as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()
}

enum LineRead {
    Eof,
    TooLong,
    Line(Vec<u8>),
}

fn read_message_line<R: BufRead>(reader: &mut R, max_len: usize) -> io::Result<LineRead> {
    let mut line = Vec::new();
    let mut too_long = false;
    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            if too_long {
                return Ok(LineRead::TooLong);
            }
            if line.is_empty() {
                return Ok(LineRead::Eof);
            }
            return Ok(LineRead::Line(line));
        }
        let newline = buffer.iter().position(|&byte| byte == b'\n');
        let take = newline.map(|index| index + 1).unwrap_or(buffer.len());
        if !too_long {
            if line.len().saturating_add(take) > max_len {
                too_long = true;
                line.clear();
            } else {
                line.extend_from_slice(&buffer[..take]);
            }
        }
        reader.consume(take);
        if newline.is_some() {
            return Ok(if too_long {
                LineRead::TooLong
            } else {
                LineRead::Line(line)
            });
        }
    }
}

fn is_link_like(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

fn bytes_to_mib(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

fn volume_memory_bytes(volume: &Volume) -> Result<usize, String> {
    let slice_samples = volume
        .rows
        .checked_mul(volume.cols)
        .ok_or_else(|| "volume dimensions overflow while estimating memory".to_string())?;
    let samples = slice_samples
        .checked_mul(volume.slices)
        .ok_or_else(|| "volume sample count overflow while estimating memory".to_string())?;
    samples
        .checked_mul(std::mem::size_of::<i32>())
        .ok_or_else(|| "volume memory estimate overflow".to_string())
}

fn directory_fingerprint(dir: &Path) -> Result<u64, String> {
    let entries =
        fs::read_dir(dir).map_err(|err| format!("failed to revalidate directory: {err}"))?;
    let mut records: Vec<(String, u8, u64, i64, u32)> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| format!("failed to revalidate directory: {err}"))?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(|err| {
            format!(
                "failed to revalidate directory entry '{}': {err}",
                entry.file_name().to_string_lossy()
            )
        })?;
        let kind = if metadata.file_type().is_symlink() {
            3
        } else if metadata.is_file() {
            1
        } else if metadata.is_dir() {
            2
        } else {
            4
        };
        let (seconds, nanos) = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| (duration.as_secs() as i64, duration.subsec_nanos()))
            .unwrap_or((0, 0));
        records.push((
            entry.file_name().to_string_lossy().into_owned(),
            kind,
            metadata.len(),
            seconds,
            nanos,
        ));
    }
    records.sort();
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut feed = |bytes: &[u8]| {
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for (name, kind, length, seconds, nanos) in records {
        feed(name.as_bytes());
        feed(&[0]);
        feed(&[kind]);
        feed(&length.to_le_bytes());
        feed(&seconds.to_le_bytes());
        feed(&nanos.to_le_bytes());
    }
    Ok(hash)
}

struct McpServer {
    root: PathBuf,
    default_max_size: usize,
    show_free_text: bool,
    salt: u64,
    directory_ids: HashMap<String, PathBuf>,
    uid_to_token: HashMap<String, String>,
    token_to_uid: HashMap<String, String>,
    modality_to_token: HashMap<String, String>,
    modality_token_owner: HashMap<String, String>,
    cache: HashMap<(PathBuf, String), CachedVolume>,
    max_volume_bytes: usize,
    max_cache_bytes: usize,
    cache_bytes: usize,
    use_counter: u64,
}

struct CachedVolume {
    volume: Volume,
    display_modality: String,
    auto_windows: HashMap<String, AutoWindow>,
    fingerprint: u64,
    bytes: usize,
    last_used: u64,
}

#[derive(Debug, Clone)]
struct AutoWindow {
    window: Window,
    info: WindowInfo,
}

impl CachedVolume {
    fn is_ct(&self) -> bool {
        self.display_modality.trim().eq_ignore_ascii_case("CT")
    }

    fn resolve_fixed_window(
        &self,
        choice: WindowChoice,
    ) -> Result<Option<(Window, WindowInfo)>, String> {
        match choice {
            WindowChoice::Explicit(window) => Ok(Some((
                window,
                WindowInfo {
                    center: window.center,
                    width: window.width,
                    source: "explicit",
                    name: None,
                    modality: None,
                    background_ignored: None,
                    sample_count: None,
                },
            ))),
            WindowChoice::Preset(preset) => {
                if !self.is_ct() {
                    return Err(format!(
                        "window preset '{}' is a CT Hounsfield preset and cannot be used for non-CT modality '{}'; omit 'window' for an automatic window or supply an explicit 'C,W' window",
                        preset.name, self.display_modality
                    ));
                }
                Ok(Some((
                    Window {
                        center: preset.center,
                        width: preset.width,
                    },
                    WindowInfo {
                        center: preset.center,
                        width: preset.width,
                        source: "preset",
                        name: Some(preset.name),
                        modality: None,
                        background_ignored: None,
                        sample_count: None,
                    },
                )))
            }
            WindowChoice::ModalityDefault => {
                if self.is_ct() {
                    let preset = find_preset("soft-tissue").expect("soft-tissue preset exists");
                    Ok(Some((
                        Window {
                            center: preset.center,
                            width: preset.width,
                        },
                        WindowInfo {
                            center: preset.center,
                            width: preset.width,
                            source: "modality_default",
                            name: Some(preset.name),
                            modality: Some(self.display_modality.clone()),
                            background_ignored: None,
                            sample_count: None,
                        },
                    )))
                } else {
                    Ok(None)
                }
            }
        }
    }
}

fn auto_window_key(
    plane: Plane,
    index: Option<usize>,
    is_mip: bool,
    max_size: usize,
    crop: Option<CropRect>,
    zoom: f64,
) -> String {
    format!(
        "{}:{:?}:{}:{}:{:?}:{:016x}",
        plane.as_str(),
        index,
        is_mip,
        max_size,
        crop.map(|rect| (rect.x, rect.y, rect.width, rect.height)),
        zoom.to_bits()
    )
}

#[allow(clippy::too_many_arguments)]
fn resolve_view_window(
    cached: &mut CachedVolume,
    choice: WindowChoice,
    plane: Plane,
    index: Option<usize>,
    is_mip: bool,
    max_size: usize,
    crop: Option<CropRect>,
    zoom: f64,
) -> Result<(Window, WindowInfo), ToolCallError> {
    let fixed = cached
        .resolve_fixed_window(choice)
        .map_err(ToolCallError::InvalidParams)?;
    if let Some(window) = fixed {
        return Ok(window);
    }
    let key = auto_window_key(plane, index, is_mip, max_size, crop, zoom);
    if let Some(auto) = cached.auto_windows.get(&key) {
        return Ok((auto.window, auto.info.clone()));
    }
    let values = view_display_values(&cached.volume, plane, index, is_mip, max_size, crop, zoom)
        .map_err(|err| ToolCallError::Operational(err.to_string()))?;
    let (window, info) = compute_auto_window_from_values(&values, &cached.display_modality)
        .map_err(ToolCallError::Operational)?;
    cached.auto_windows.insert(
        key,
        AutoWindow {
            window,
            info: info.clone(),
        },
    );
    Ok((window, info))
}

fn insert_diffusion_json(map: &mut Map<String, Value>, volume: &Volume) {
    if let Some(b_value) = volume.diffusion_b_value {
        map.insert("b_value".to_string(), json!(b_value));
        map.insert("diffusion_b_value".to_string(), json!(b_value));
    }
    if let Some(gradient) = volume.diffusion_gradient_orientation {
        map.insert(
            "diffusion_gradient_orientation".to_string(),
            json!(gradient),
        );
        map.insert("diffusion_gradient".to_string(), json!(gradient));
    }
}

fn is_allow_listed_body_part(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_uppercase().as_str(),
        "ABDOMEN"
            | "ABDOMENPELVIS"
            | "ADRENAL"
            | "ANKLE"
            | "AORTA"
            | "ARM"
            | "AXILLA"
            | "BLADDER"
            | "BRAIN"
            | "BREAST"
            | "CALF"
            | "CAROTID"
            | "CHEST"
            | "CLAVICLE"
            | "COCHLEA"
            | "COLON"
            | "CORNEA"
            | "CSPINE"
            | "ELBOW"
            | "EXTREMITY"
            | "EYE"
            | "FACE"
            | "FEMUR"
            | "FINGER"
            | "FOOT"
            | "FOREARM"
            | "GALLBLADDER"
            | "HAND"
            | "HEAD"
            | "HEADNECK"
            | "HEART"
            | "HIP"
            | "ILIAC"
            | "JAW"
            | "KNEE"
            | "KIDNEY"
            | "LARYNX"
            | "LEG"
            | "LIVER"
            | "LSPINE"
            | "LUNG"
            | "MANDIBLE"
            | "MASTOID"
            | "MAXILLA"
            | "NECK"
            | "NOSE"
            | "ORBIT"
            | "OVARY"
            | "PANCREAS"
            | "PAROTID"
            | "PELVIS"
            | "PENIS"
            | "PITUITARY"
            | "PROSTATE"
            | "RADIUS"
            | "RECTUM"
            | "RIB"
            | "SACRUM"
            | "SCAPULA"
            | "SHOULDER"
            | "SKULL"
            | "SPINE"
            | "SPINE LUMBAR"
            | "SPINE THORACIC"
            | "SPLEEN"
            | "STERNUM"
            | "THIGH"
            | "THORAX"
            | "THYROID"
            | "TIBIA"
            | "TOE"
            | "TSPINE"
            | "ULNA"
            | "URETER"
            | "URETHRA"
            | "UTERUS"
            | "VAGINA"
            | "WHOLEBODY"
            | "WRIST"
    )
}

const DICOM_MODALITIES: &[&str] = &[
    "AR", "AS", "AU", "BDUS", "BI", "BMD", "CR", "CT", "DG", "DOC", "DX", "ECG", "EPS", "ES",
    "FID", "FL", "FS", "GM", "HC", "HD", "IO", "IVOCT", "IVUS", "KO", "KOS", "LEN", "LS", "MG",
    "MR", "NM", "OAM", "OCT", "OP", "OPR", "OPT", "OPTBSV", "OPTENF", "OPV", "OT", "OTS", "PA",
    "PR", "PT", "PX", "REG", "RESP", "RF", "RG", "RTDOSE", "RTIMAGE", "RTPLAN", "RTRECORD",
    "RTSTRUCT", "SC", "SEG", "SM", "SMR", "SR", "SRF", "US", "VA", "XA", "XC",
];

const MODALITY_TOKEN_POOL: &[&str] = &[
    "AR", "AS", "AU", "BDUS", "BI", "BMD", "CR", "DG", "DOC", "DX", "ECG", "EPS", "ES", "FID",
    "FL", "FS", "GM", "HC", "HD", "IO", "IVOCT", "IVUS", "KO", "KOS", "LEN", "LS", "MG", "NM",
    "OAM", "OCT", "OP", "OPR", "OPT", "OPTBSV", "OPTENF", "OPV", "OT", "OTS", "PA", "PR", "PT",
    "PX", "REG", "RESP", "RF", "RG", "RTDOSE", "RTIMAGE", "RTPLAN", "RTRECORD", "RTSTRUCT", "SC",
    "SEG", "SM", "SMR", "SR", "SRF", "US", "VA", "XA", "XC",
];

fn is_valid_dicom_uid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && !value.starts_with('.')
        && !value.ends_with('.')
        && value
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
}

fn is_valid_modality_code(value: &str) -> bool {
    DICOM_MODALITIES.contains(&value)
}

fn safe_warning(warning: &str) -> String {
    if warning.starts_with("ignoring malformed optional ") {
        warning
            .split_once(": ")
            .map(|(head, _)| head.to_string())
            .unwrap_or_else(|| "ignoring malformed optional metadata".to_string())
    } else {
        warning.to_string()
    }
}

fn output_warnings(warnings: &[String], show_free_text: bool) -> Vec<String> {
    if show_free_text {
        warnings.to_vec()
    } else {
        warnings.iter().map(|w| safe_warning(w)).collect()
    }
}

fn volume_series_json(
    volume: &Volume,
    _detail: bool,
    show_free_text: bool,
    directory: Option<&str>,
    uid: &str,
    modality: &str,
    study_uid: Option<&str>,
) -> Value {
    let mut map = Map::new();
    map.insert("uid".to_string(), json!(uid));
    if let Some(directory) = directory {
        map.insert("directory".to_string(), json!(directory));
    }
    map.insert("modality".to_string(), json!(modality));
    map.insert("rows".to_string(), json!(volume.rows));
    map.insert("cols".to_string(), json!(volume.cols));
    map.insert("slices".to_string(), json!(volume.slices));
    map.insert("spacing_mm".to_string(), json!(volume.spacing_mm));
    let warnings: Vec<String> = if show_free_text {
        volume.warnings.clone()
    } else {
        volume.warnings.iter().map(|w| safe_warning(w)).collect()
    };
    map.insert("warnings".to_string(), json!(warnings));
    if show_free_text {
        if let Some(description) = &volume.description {
            map.insert("description".to_string(), json!(description));
        }
        if let Some(description) = &volume.series_description {
            map.insert("series_description".to_string(), json!(description));
        }
        if let Some(description) = &volume.study_description {
            map.insert("study_description".to_string(), json!(description));
        }
    }
    if let Some(body_part) = &volume.body_part
        && (show_free_text || is_allow_listed_body_part(body_part))
    {
        let value = if show_free_text {
            body_part.clone()
        } else {
            body_part.trim().to_ascii_uppercase()
        };
        map.insert("body_part".to_string(), json!(value));
    }
    if let Some(study_uid) = study_uid {
        map.insert("study_uid".to_string(), json!(study_uid));
    }
    insert_diffusion_json(&mut map, volume);
    Value::Object(map)
}

fn study_series_json(
    volume: &Volume,
    detail: bool,
    show_free_text: bool,
    directory: Option<&str>,
    uid: &str,
    modality: &str,
) -> Value {
    let mut map = Map::new();
    map.insert("uid".to_string(), json!(uid));
    if let Some(directory) = directory {
        map.insert("directory".to_string(), json!(directory));
    }
    map.insert("modality".to_string(), json!(modality));
    if show_free_text {
        if let Some(description) = &volume.series_description {
            map.insert("description".to_string(), json!(description));
            map.insert("series_description".to_string(), json!(description));
        } else if let Some(description) = &volume.description {
            map.insert("description".to_string(), json!(description));
        }
        if let Some(split_description) = &volume.description {
            map.insert("split_description".to_string(), json!(split_description));
        }
    }
    if let Some(body_part) = &volume.body_part
        && (show_free_text || is_allow_listed_body_part(body_part))
    {
        let value = if show_free_text {
            body_part.clone()
        } else {
            body_part.trim().to_ascii_uppercase()
        };
        map.insert("body_part".to_string(), json!(value));
    }
    map.insert("rows".to_string(), json!(volume.rows));
    map.insert("cols".to_string(), json!(volume.cols));
    map.insert("slices".to_string(), json!(volume.slices));
    map.insert("spacing_mm".to_string(), json!(volume.spacing_mm));
    if detail {
        let warnings: Vec<String> = if show_free_text {
            volume.warnings.clone()
        } else {
            volume.warnings.iter().map(|w| safe_warning(w)).collect()
        };
        map.insert("warnings".to_string(), json!(warnings));
    }
    insert_diffusion_json(&mut map, volume);
    Value::Object(map)
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn patient_to_voxel_continuous(volume: &Volume, point: [f64; 3]) -> [f64; 3] {
    let delta = [
        point[0] - volume.image_position[0],
        point[1] - volume.image_position[1],
        point[2] - volume.image_position[2],
    ];
    let dx = volume.spacing_mm[2];
    let dy = volume.spacing_mm[1];
    let z_mm = dot3(delta, volume.normal);
    let z_continuous = if volume.slices <= 1 || z_mm <= volume.z_positions_mm[0] {
        0.0
    } else if z_mm >= volume.z_positions_mm[volume.slices - 1] {
        (volume.slices - 1) as f64
    } else {
        let upper = volume.z_positions_mm.partition_point(|&z| z <= z_mm);
        let index0 = upper.saturating_sub(1).min(volume.slices - 1);
        let index1 = upper.min(volume.slices - 1);
        let span = volume.z_positions_mm[index1] - volume.z_positions_mm[index0];
        if span > 0.0 {
            index0 as f64 + ((z_mm - volume.z_positions_mm[index0]) / span).clamp(0.0, 1.0)
        } else {
            index0 as f64
        }
    };
    if let Some(tilt) = &volume.gantry_tilt {
        let nearest = z_continuous.round().clamp(0.0, (volume.slices - 1) as f64) as usize;
        if let Some(origin) = tilt.slice_origins_mm.get(nearest) {
            let delta_slice = [
                point[0] - origin[0],
                point[1] - origin[1],
                point[2] - origin[2],
            ];
            return [
                dot3(delta_slice, volume.row_dir) / dx,
                dot3(delta_slice, volume.col_dir) / dy,
                nearest as f64,
            ];
        }
    }
    [
        dot3(delta, volume.row_dir) / dx,
        dot3(delta, volume.col_dir) / dy,
        z_continuous,
    ]
}

fn voxel_continuous_to_patient_mm(volume: &Volume, voxel: [f64; 3]) -> [f64; 3] {
    let z = voxel[2].clamp(0.0, volume.slices.saturating_sub(1) as f64);
    let lower = z.floor() as usize;
    let upper = (lower + 1).min(volume.slices.saturating_sub(1));
    let fraction = if lower == upper {
        0.0
    } else {
        z - lower as f64
    };
    let z0 = volume.z_positions_mm[lower];
    let z1 = volume.z_positions_mm[upper];
    let z_mm = z0 + (z1 - z0) * fraction;
    let mut point = volume.image_position;
    point = [
        point[0]
            + volume.row_dir[0] * voxel[0] * volume.spacing_mm[2]
            + volume.col_dir[0] * voxel[1] * volume.spacing_mm[1]
            + volume.normal[0] * z_mm,
        point[1]
            + volume.row_dir[1] * voxel[0] * volume.spacing_mm[2]
            + volume.col_dir[1] * voxel[1] * volume.spacing_mm[1]
            + volume.normal[1] * z_mm,
        point[2]
            + volume.row_dir[2] * voxel[0] * volume.spacing_mm[2]
            + volume.col_dir[2] * voxel[1] * volume.spacing_mm[1]
            + volume.normal[2] * z_mm,
    ];
    if let Some(tilt) = &volume.gantry_tilt {
        let drift0 = tilt
            .slice_drift_mm
            .get(lower)
            .copied()
            .unwrap_or([0.0, 0.0]);
        let drift1 = tilt.slice_drift_mm.get(upper).copied().unwrap_or(drift0);
        let drift_x = drift0[0] + (drift1[0] - drift0[0]) * fraction;
        let drift_y = drift0[1] + (drift1[1] - drift0[1]) * fraction;
        point = [
            point[0] + volume.row_dir[0] * drift_x + volume.col_dir[0] * drift_y,
            point[1] + volume.row_dir[1] * drift_x + volume.col_dir[1] * drift_y,
            point[2] + volume.row_dir[2] * drift_x + volume.col_dir[2] * drift_y,
        ];
    }
    point
}

fn validate_voxel_continuous_point(
    volume: &Volume,
    voxel: [f64; 3],
    label: &str,
) -> Result<(), String> {
    let bounds = [
        (voxel[0], volume.cols, "x"),
        (voxel[1], volume.rows, "y"),
        (voxel[2], volume.slices, "z"),
    ];
    for (value, count, name) in bounds {
        if !value.is_finite() || value < -1e-6 || value > count.saturating_sub(1) as f64 + 1e-6 {
            return Err(format!(
                "line profile {label} {name}={value:.3} is outside the volume range 0..{}",
                count.saturating_sub(1)
            ));
        }
    }
    Ok(())
}

fn validate_patient_slice_extent(volume: &Volume, patient: [f64; 3]) -> Result<(), String> {
    let delta = [
        patient[0] - volume.image_position[0],
        patient[1] - volume.image_position[1],
        patient[2] - volume.image_position[2],
    ];
    let z_mm = dot3(delta, volume.normal);
    let first = volume.z_positions_mm[0];
    let last = volume.z_positions_mm[volume.slices - 1];
    if !z_mm.is_finite() || z_mm < first - 1e-6 || z_mm > last + 1e-6 {
        return Err(format!(
            "line profile point patient_mm {patient:?} is outside the volume along the slice axis (slice centers span {first:.3}..{last:.3} mm)"
        ));
    }
    Ok(())
}

fn sample_rescaled_continuous(volume: &Volume, voxel: [f64; 3]) -> Result<f64, String> {
    let x = voxel[0];
    let y = voxel[1];
    let z = voxel[2];
    if !x.is_finite()
        || !y.is_finite()
        || !z.is_finite()
        || x < -1e-6
        || y < -1e-6
        || z < -1e-6
        || x > volume.cols.saturating_sub(1) as f64 + 1e-6
        || y > volume.rows.saturating_sub(1) as f64 + 1e-6
        || z > volume.slices.saturating_sub(1) as f64 + 1e-6
    {
        return Err(format!(
            "line sample voxel ({x:.3},{y:.3},{z:.3}) is outside the volume"
        ));
    }
    let x = x.clamp(0.0, volume.cols.saturating_sub(1) as f64);
    let y = y.clamp(0.0, volume.rows.saturating_sub(1) as f64);
    let z = z.clamp(0.0, volume.slices.saturating_sub(1) as f64);
    let slice_value = |slice_index: usize| -> Result<f64, String> {
        let slice = volume
            .data
            .get(slice_index)
            .ok_or_else(|| "selected slice data is not loaded".to_string())?;
        let sample_at = |xi: usize, yi: usize| -> Result<f64, String> {
            let raw = slice.raw_value(yi * volume.cols + xi).ok_or_else(|| {
                "slice pixel data is shorter than declared dimensions".to_string()
            })?;
            let value = f64::from(raw) * slice.slope + slice.intercept;
            value
                .is_finite()
                .then_some(if value == 0.0 { 0.0 } else { value })
                .ok_or_else(|| "rescaled voxel value is not finite".to_string())
        };
        let x0 = x.floor() as usize;
        let x1 = (x0 + 1).min(volume.cols - 1);
        let y0 = y.floor() as usize;
        let y1 = (y0 + 1).min(volume.rows - 1);
        let fx = x - x0 as f64;
        let fy = y - y0 as f64;
        let v00 = sample_at(x0, y0)?;
        let v10 = sample_at(x1, y0)?;
        let v01 = sample_at(x0, y1)?;
        let v11 = sample_at(x1, y1)?;
        let near = v00 + (v10 - v00) * fx;
        let far = v01 + (v11 - v01) * fx;
        let value = near + (far - near) * fy;
        Ok(if value == 0.0 { 0.0 } else { value })
    };
    let z0 = z.floor() as usize;
    let z1 = (z0 + 1).min(volume.slices - 1);
    let fz = if z0 == z1 { 0.0 } else { z - z0 as f64 };
    let a = slice_value(z0)?;
    if z0 == z1 || fz == 0.0 {
        return Ok(a);
    }
    let b = slice_value(z1)?;
    let value = a + (b - a) * fz;
    Ok(if value == 0.0 { 0.0 } else { value })
}

fn image_pixel_to_voxel_continuous(
    volume: &Volume,
    metadata: &RenderMetadata,
    column: f64,
    row: f64,
) -> [f64; 3] {
    let mapping = &metadata.image_mapping;
    if mapping.voxel_affine_exact {
        let mut voxel = [0.0; 3];
        for (axis, coordinate) in voxel.iter_mut().enumerate() {
            *coordinate = mapping.origin_voxel[axis]
                + column * mapping.column_step_voxel[axis]
                + row * mapping.row_step_voxel[axis];
        }
        return voxel;
    }
    let mut patient = [0.0; 3];
    for (axis, coordinate) in patient.iter_mut().enumerate() {
        *coordinate = mapping.origin_patient_mm[axis]
            + column * mapping.column_step_patient_mm[axis]
            + row * mapping.row_step_patient_mm[axis];
    }
    patient_to_voxel_continuous(volume, patient)
}

fn resolve_render_metadata(
    volume: &Volume,
    render: &RenderRefArgs,
    default_max_size: usize,
) -> Result<RenderMetadata, String> {
    let mut candidates = Vec::new();
    if let Some(max_size) = render.max_size {
        candidates.push(max_size);
    }
    candidates.push(default_max_size);
    candidates.push(render.width.max(render.height));
    candidates.push(MAX_IMAGE_SIZE);
    let mut last_error: Option<String> = None;
    for max_size in candidates {
        match view_metadata(
            volume,
            render.plane,
            Some(render.index),
            false,
            max_size,
            render.crop,
            render.zoom,
        ) {
            Ok(metadata) => {
                if metadata.image_mapping.width == render.width
                    && metadata.image_mapping.height == render.height
                {
                    return Ok(metadata);
                }
            }
            Err(err) => last_error = Some(err.to_string()),
        }
    }
    if let Some(error) = last_error {
        return Err(error);
    }
    Err(format!(
        "render reference {}x{} for {} slice {} does not match any rendered view at the requested max_size",
        render.width,
        render.height,
        render.plane.as_str(),
        render.index
    ))
}

fn nearest_voxel_index(value: f64, count: usize, name: &str) -> Result<usize, String> {
    if !value.is_finite() {
        return Err(format!("image coordinate maps to a non-finite {name}"));
    }
    let rounded = value.round();
    if rounded < 0.0 || rounded >= count as f64 {
        return Err(format!(
            "image coordinate maps outside the volume on axis {name} ({value:.3} outside 0..{})",
            count.saturating_sub(1)
        ));
    }
    Ok(rounded as usize)
}

fn map_region_from_image(
    volume: &Volume,
    render: &RenderRefArgs,
    metadata: &RenderMetadata,
    shape: &RegionShape,
) -> Result<(usize, RegionShape, Value), String> {
    let mapping = &metadata.image_mapping;
    let width = mapping.width;
    let height = mapping.height;
    if mapping.normal_axis != 2 || mapping.shear_corrected {
        return Err(
            "image-coordinate region_statistics requires a render whose plane normal is the native slice axis (for example an axial render of an axial stack)"
                .to_string(),
        );
    }
    let slice = mapping.fixed_normal_voxel_index.ok_or_else(|| {
        "image-coordinate region_statistics requires a render slice (not a MIP)".to_string()
    })?;
    if slice >= volume.slices {
        return Err(format!(
            "render slice {slice} is outside the volume slice range 0..{}",
            volume.slices.saturating_sub(1)
        ));
    }
    match shape {
        RegionShape::Rectangle {
            x,
            y,
            width: rect_width,
            height: rect_height,
        } => {
            let x_end = x
                .checked_add(*rect_width)
                .ok_or_else(|| "rectangle x extent overflow".to_string())?;
            let y_end = y
                .checked_add(*rect_height)
                .ok_or_else(|| "rectangle y extent overflow".to_string())?;
            if x_end > width || y_end > height {
                return Err(format!(
                    "region rectangle ({x},{y}) {rect_width}x{rect_height} exceeds rendered image bounds {width}x{height}"
                ));
            }
            let image_x0 = *x as f64 - 0.5;
            let image_x1 = x_end as f64 - 0.5;
            let image_y0 = *y as f64 - 0.5;
            let image_y1 = y_end as f64 - 0.5;
            let mut min_x = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for (column, row) in [
                (image_x0, image_y0),
                (image_x1, image_y0),
                (image_x0, image_y1),
                (image_x1, image_y1),
            ] {
                let voxel = image_pixel_to_voxel_continuous(volume, metadata, column, row);
                min_x = min_x.min(voxel[0]);
                max_x = max_x.max(voxel[0]);
                min_y = min_y.min(voxel[1]);
                max_y = max_y.max(voxel[1]);
            }
            let x0 = (min_x - 1e-9).ceil();
            let x1 = (max_x + 1e-9).floor() + 1.0;
            let y0 = (min_y - 1e-9).ceil();
            let y1 = (max_y + 1e-9).floor() + 1.0;
            if x1 <= 0.0 || y1 <= 0.0 || x0 >= volume.cols as f64 || y0 >= volume.rows as f64 {
                return Err("region rectangle maps outside the native slice bounds".to_string());
            }
            let nx0 = x0.clamp(0.0, volume.cols as f64) as usize;
            let nx1 = x1.clamp(0.0, volume.cols as f64) as usize;
            let ny0 = y0.clamp(0.0, volume.rows as f64) as usize;
            let ny1 = y1.clamp(0.0, volume.rows as f64) as usize;
            if nx1 <= nx0 || ny1 <= ny0 {
                return Err("region rectangle selects no native pixels".to_string());
            }
            let native = RegionShape::Rectangle {
                x: nx0,
                y: ny0,
                width: nx1 - nx0,
                height: ny1 - ny0,
            };
            let voxel = json!({
                "shape": "rectangle",
                "slice": slice,
                "z": slice,
                "x": nx0,
                "y": ny0,
                "width": nx1 - nx0,
                "height": ny1 - ny0
            });
            Ok((slice, native, voxel))
        }
        RegionShape::CirclePixels {
            center_x,
            center_y,
            radius,
        } => {
            let (native, voxel) = map_image_circle(
                volume,
                metadata,
                render,
                *center_x,
                *center_y,
                *radius * metadata.mm_per_pixel,
                *radius,
                width,
                height,
                slice,
            )?;
            Ok((slice, native, voxel))
        }
        RegionShape::CircleMm {
            center_x,
            center_y,
            radius_mm,
        } => {
            let radius_px = radius_mm / metadata.mm_per_pixel;
            let (native, voxel) = map_image_circle(
                volume, metadata, render, *center_x, *center_y, *radius_mm, radius_px, width,
                height, slice,
            )?;
            Ok((slice, native, voxel))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn map_image_circle(
    volume: &Volume,
    metadata: &RenderMetadata,
    _render: &RenderRefArgs,
    center_x: f64,
    center_y: f64,
    radius_mm: f64,
    radius_px: f64,
    width: usize,
    height: usize,
    slice: usize,
) -> Result<(RegionShape, Value), String> {
    let min_x = center_x - radius_px;
    let max_x = center_x + radius_px;
    let min_y = center_y - radius_px;
    let max_y = center_y + radius_px;
    if min_x < -0.5 - 1e-9
        || max_x > width as f64 - 0.5 + 1e-9
        || min_y < -0.5 - 1e-9
        || max_y > height as f64 - 0.5 + 1e-9
    {
        return Err(format!(
            "region circle on rendered image extends outside image bounds {width}x{height}; refusing to clip silently"
        ));
    }
    let center = image_pixel_to_voxel_continuous(volume, metadata, center_x, center_y);
    let native = RegionShape::CircleMm {
        center_x: center[0],
        center_y: center[1],
        radius_mm,
    };
    let voxel = json!({
        "shape": "circle",
        "slice": slice,
        "z": slice,
        "center_x": center[0],
        "center_y": center[1],
        "radius_mm": radius_mm
    });
    Ok((native, voxel))
}

enum ToolCallError {
    InvalidParams(String),
    Operational(String),
}

fn mix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn salted_hash(salt: u64, domain: &[u8], text: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in salt
        .to_le_bytes()
        .iter()
        .chain(domain.iter())
        .chain(text.iter())
    {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    mix64(hash)
}

fn generate_salt() -> u64 {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let pid = u64::from(std::process::id());
    let counter = SERVER_SALT_COUNTER.fetch_add(1, Ordering::Relaxed);
    let local = 0u8;
    let address = (&local as *const u8) as usize as u64;
    mix64(time ^ pid.rotate_left(17) ^ counter.rotate_left(33) ^ address)
}

fn directory_id_from_relative(salt: u64, relative: &str) -> String {
    let key = if relative == "." { "" } else { relative };
    format!(
        "dir-{:016x}",
        salted_hash(salt, b"directory:", key.as_bytes())
    )
}

fn is_directory_id(text: &str) -> bool {
    text.strip_prefix("dir-").is_some_and(|rest| {
        rest.len() == 16 && rest.chars().all(|character| character.is_ascii_hexdigit())
    })
}

const PARTIAL_FOLDER_WARNING: &str = "series is split across multiple folders: this volume contains only the files in one folder and may be partial";

impl McpServer {
    fn relative_to_root(&self, path: &Path) -> Option<String> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let relative = canonical.strip_prefix(&self.root).ok()?;
        let parts: Vec<String> = relative
            .components()
            .filter_map(|component| match component {
                Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        if parts.is_empty() {
            Some(".".to_string())
        } else {
            Some(parts.join("/"))
        }
    }

    fn register_directory_path(&mut self, path: &Path) -> Option<String> {
        let relative = self.relative_to_root(path)?;
        let id = directory_id_from_relative(self.salt, &relative);
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.directory_ids.insert(id.clone(), canonical.clone());
        Some(id)
    }

    fn directory_display_for_path(&mut self, path: &Path) -> Option<String> {
        if self.show_free_text {
            self.relative_to_root(path)
        } else {
            self.register_directory_path(path)
        }
    }

    fn find_directory_by_id(&mut self, id: &str) -> Option<PathBuf> {
        let mut stack = vec![self.root.clone()];
        let mut found = None;
        while let Some(current) = stack.pop() {
            if self
                .relative_to_root(&current)
                .is_some_and(|relative| directory_id_from_relative(self.salt, &relative) == id)
            {
                let canonical = fs::canonicalize(&current).unwrap_or(current);
                found = Some(canonical);
                break;
            }
            let Ok(entries) = fs::read_dir(&current) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(metadata) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if !is_link_like(&metadata) && metadata.is_dir() {
                    stack.push(path);
                }
            }
        }
        if let Some(path) = &found {
            self.directory_ids.insert(id.to_string(), path.clone());
        }
        found
    }

    fn verify_directory_path(&mut self, path: &Path) -> Result<PathBuf, String> {
        let root_metadata = fs::symlink_metadata(&self.root)
            .map_err(|_| "directory does not exist or is not accessible".to_string())?;
        if is_link_like(&root_metadata) || !root_metadata.is_dir() {
            return Err("server root is not an accessible directory".to_string());
        }
        let relative = path
            .strip_prefix(&self.root)
            .map_err(|_| "resolved directory is outside the server root".to_string())?;
        let mut current = self.root.clone();
        for component in relative.components() {
            match component {
                Component::CurDir => {}
                Component::Normal(part) => {
                    current.push(part);
                    let metadata = fs::symlink_metadata(&current)
                        .map_err(|_| "directory does not exist or is not accessible".to_string())?;
                    if is_link_like(&metadata) {
                        return Err(
                            "directory traverses a symbolic link or reparse point; links are not allowed"
                                .to_string(),
                        );
                    }
                    if !metadata.is_dir() {
                        return Err("path is not a directory or does not exist".to_string());
                    }
                }
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err("resolved directory is outside the server root".to_string());
                }
            }
        }
        let canonical =
            fs::canonicalize(&current).map_err(|_| "directory is not accessible".to_string())?;
        if !canonical.starts_with(&self.root) {
            return Err("resolved directory is outside the server root".to_string());
        }
        self.register_directory_path(&canonical);
        Ok(canonical)
    }

    fn resolve_directory(&mut self, requested: &str) -> Result<PathBuf, String> {
        if requested.contains('\0') {
            return Err("directory path contains a NUL byte".to_string());
        }
        if let Some(path) = self.directory_ids.get(requested).cloned() {
            return match self.verify_directory_path(&path) {
                Ok(path) => Ok(path),
                Err(err) => {
                    self.directory_ids.remove(requested);
                    Err(err)
                }
            };
        }
        if is_directory_id(requested) {
            return self
                .find_directory_by_id(requested)
                .ok_or_else(|| "directory id was not found or is not accessible".to_string());
        }
        let mut parts = Vec::new();
        for component in Path::new(requested).components() {
            match component {
                Component::CurDir => {}
                Component::Normal(part) => parts.push(part.to_os_string()),
                Component::ParentDir => {
                    return Err(
                        "directory must stay under the server root: '..' traversal is not allowed"
                            .to_string(),
                    );
                }
                Component::RootDir | Component::Prefix(_) => {
                    return Err(
                        "absolute paths are not allowed; use an opaque directory id or a path relative to the server root"
                            .to_string(),
                    );
                }
            }
        }
        let mut current = self.root.clone();
        for part in parts {
            current.push(part);
            let metadata = fs::symlink_metadata(&current)
                .map_err(|_| "directory does not exist or is not accessible".to_string())?;
            if is_link_like(&metadata) {
                return Err(
                    "directory traverses a symbolic link or reparse point; links are not allowed"
                        .to_string(),
                );
            }
            if !metadata.is_dir() {
                return Err("path is not a directory or does not exist".to_string());
            }
        }
        let metadata = fs::symlink_metadata(&current)
            .map_err(|_| "directory does not exist or is not accessible".to_string())?;
        if is_link_like(&metadata) {
            return Err(
                "directory is a symbolic link or reparse point; links are not allowed".to_string(),
            );
        }
        if !metadata.is_dir() {
            return Err("path is not a directory".to_string());
        }
        let canonical =
            fs::canonicalize(&current).map_err(|_| "directory is not accessible".to_string())?;
        if !canonical.starts_with(&self.root) {
            return Err("resolved directory is outside the server root".to_string());
        }
        self.register_directory_path(&canonical);
        Ok(canonical)
    }

    fn resolve_series_uid(&self, requested: &str) -> String {
        self.token_to_uid
            .get(requested)
            .cloned()
            .unwrap_or_else(|| requested.to_string())
    }

    fn emit_uid(&mut self, raw: &str) -> String {
        if self.show_free_text || is_valid_dicom_uid(raw) {
            return raw.to_string();
        }
        if let Some(token) = self.uid_to_token.get(raw) {
            return token.clone();
        }
        let mut hash = salted_hash(self.salt, b"uid:", raw.as_bytes());
        let mut token = format!("2.25.{hash}");
        while self.token_to_uid.contains_key(&token) {
            hash = hash.wrapping_add(1);
            token = format!("2.25.{hash}");
        }
        self.uid_to_token.insert(raw.to_string(), token.clone());
        self.token_to_uid.insert(token.clone(), raw.to_string());
        token
    }

    fn emit_modality(&mut self, raw: &str) -> String {
        if self.show_free_text || is_valid_modality_code(raw) {
            return raw.to_string();
        }
        if let Some(token) = self.modality_to_token.get(raw) {
            return token.clone();
        }
        let start = (salted_hash(self.salt, b"modality:", raw.as_bytes()) as usize)
            % MODALITY_TOKEN_POOL.len();
        let mut token = MODALITY_TOKEN_POOL[start];
        for offset in 0..MODALITY_TOKEN_POOL.len() {
            let candidate = MODALITY_TOKEN_POOL[(start + offset) % MODALITY_TOKEN_POOL.len()];
            if self.modality_token_owner.contains_key(candidate) {
                continue;
            }
            token = candidate;
            break;
        }
        self.modality_token_owner
            .entry(token.to_string())
            .or_insert_with(|| raw.to_string());
        self.modality_to_token
            .insert(raw.to_string(), token.to_string());
        token.to_string()
    }

    fn ensure_split_folder_warning(&self, volume: &mut Volume) {
        let Some(source_directory) = volume.source_directory.as_deref() else {
            return;
        };
        if series_uid_appears_in_other_directory(&self.root, source_directory, &volume.series_uid)
            && !volume
                .warnings
                .iter()
                .any(|warning| warning == PARTIAL_FOLDER_WARNING)
        {
            volume.warnings.push(PARTIAL_FOLDER_WARNING.to_string());
        }
    }

    fn skipped_entry_json(&mut self, entry: &crate::volume::SkippedEntry) -> Value {
        let mut map = Map::new();
        let show_free_text = self.show_free_text;
        if show_free_text {
            if let Some(file) = &entry.file {
                map.insert("file".to_string(), json!(file));
            }
            if let Some(uid) = &entry.uid {
                map.insert("uid".to_string(), json!(uid));
            }
            map.insert("reason".to_string(), json!(entry.reason));
        } else {
            if let Some(uid) = entry.uid.clone() {
                let emitted = self.emit_uid(&uid);
                map.insert("uid".to_string(), json!(emitted));
            }
            map.insert("reason".to_string(), json!(safe_skip_reason(&entry.reason)));
        }
        Value::Object(map)
    }

    fn cached_volume(
        &mut self,
        directory: &str,
        series_uid: &str,
    ) -> Result<&mut CachedVolume, String> {
        let dir = self.resolve_directory(directory)?;
        let fingerprint = directory_fingerprint(&dir).map_err(|err| {
            if self.show_free_text {
                err
            } else {
                "failed to revalidate directory".to_string()
            }
        })?;
        let raw_series_uid = self.resolve_series_uid(series_uid);
        let key = (dir.clone(), raw_series_uid.clone());
        let hit = self
            .cache
            .get(&key)
            .is_some_and(|existing| existing.fingerprint == fingerprint);
        if hit {
            self.use_counter = self.use_counter.wrapping_add(1);
            let counter = self.use_counter;
            let existing = self
                .cache
                .get_mut(&key)
                .ok_or_else(|| "internal cache error".to_string())?;
            existing.last_used = counter;
            return Ok(existing);
        }
        if let Some(removed) = self.cache.remove(&key) {
            self.cache_bytes = self.cache_bytes.saturating_sub(removed.bytes);
        }
        {
            let show_free_text = self.show_free_text;
            let reported_uid = if show_free_text {
                series_uid.to_string()
            } else {
                self.emit_uid(&raw_series_uid)
            };
            let loaded = if self.show_free_text {
                load_selected_series_metadata(&dir, &raw_series_uid).map_err(|err| err.to_string())
            } else {
                load_selected_series_metadata_private(&dir, &raw_series_uid, &reported_uid)
                    .map_err(|err| err.to_string())
            };
            let mut selected = loaded?;
            self.ensure_split_folder_warning(&mut selected.volume);
            let display_modality = if show_free_text {
                selected.volume.modality.clone()
            } else {
                self.emit_modality(&selected.volume.modality)
            };
            let estimated_bytes = volume_memory_bytes(&selected.volume)?;
            if estimated_bytes > self.max_volume_bytes {
                return Err(format!(
                    "volume memory budget exceeded: {:.2} MiB ({estimated_bytes} bytes) for {}x{}x{} exceeds per-volume limit {:.2} MiB",
                    bytes_to_mib(estimated_bytes),
                    selected.volume.cols,
                    selected.volume.rows,
                    selected.volume.slices,
                    bytes_to_mib(self.max_volume_bytes)
                ));
            }
            if estimated_bytes > self.max_cache_bytes {
                return Err(format!(
                    "volume cache memory budget exceeded: requested {:.2} MiB exceeds total cache limit {:.2} MiB",
                    bytes_to_mib(estimated_bytes),
                    bytes_to_mib(self.max_cache_bytes)
                ));
            }
            while self.cache_bytes.saturating_add(estimated_bytes) > self.max_cache_bytes {
                let Some(victim_key) = self
                    .cache
                    .iter()
                    .min_by_key(|(_, cached)| cached.last_used)
                    .map(|(key, _)| key.clone())
                else {
                    break;
                };
                if let Some(victim) = self.cache.remove(&victim_key) {
                    self.cache_bytes = self.cache_bytes.saturating_sub(victim.bytes);
                }
            }
            let projected = self.cache_bytes.saturating_add(estimated_bytes);
            if projected > self.max_cache_bytes {
                return Err(format!(
                    "volume cache memory budget exceeded: cached {:.2} MiB + requested {:.2} MiB exceeds total cache limit {:.2} MiB",
                    bytes_to_mib(self.cache_bytes),
                    bytes_to_mib(estimated_bytes),
                    bytes_to_mib(self.max_cache_bytes)
                ));
            }
            let all_slices: Vec<usize> = (0..selected.volume.slices).collect();
            if let Err(err) = selected.load_native_slices(&all_slices) {
                return Err(if self.show_free_text {
                    err.to_string()
                } else {
                    format!(
                        "failed to load selected series: {}",
                        safe_skip_reason(&err.to_string())
                    )
                });
            }
            self.use_counter = self.use_counter.wrapping_add(1);
            let last_used = self.use_counter;
            self.cache.insert(
                key.clone(),
                CachedVolume {
                    volume: selected.volume,
                    display_modality,
                    auto_windows: HashMap::new(),
                    fingerprint,
                    bytes: estimated_bytes,
                    last_used,
                },
            );
            self.cache_bytes = projected;
        }
        self.cache
            .get_mut(&key)
            .ok_or_else(|| "internal cache error".to_string())
    }

    fn tool_list_series(&mut self, args: ListArgs) -> Result<String, String> {
        let dir = self.resolve_directory(&args.directory)?;
        let scan_result = if args.recursive {
            scan_series_metadata_recursive(&dir)
        } else {
            scan_series_metadata(&dir)
        };
        let mut scan = scan_result.map_err(|err| {
            if self.show_free_text {
                err.to_string()
            } else {
                "failed to scan directory".to_string()
            }
        })?;
        for volume in &mut scan.volumes {
            self.ensure_split_folder_warning(volume);
        }
        let show_free_text = self.show_free_text;
        let total = scan.volumes.len();
        let start = args.offset.min(total);
        let end = start.saturating_add(args.limit).min(total);
        let page_volumes = &scan.volumes[start..end];
        let mut series_entries = Vec::with_capacity(page_volumes.len());
        for volume in page_volumes {
            let directory = volume
                .source_directory
                .as_deref()
                .and_then(|path| self.directory_display_for_path(path));
            let emitted_uid = self.emit_uid(&volume.series_uid);
            let emitted_modality = self.emit_modality(&volume.modality);
            let emitted_study_uid = volume.study_uid.as_deref().map(|uid| self.emit_uid(uid));
            series_entries.push(volume_series_json(
                volume,
                args.detail,
                show_free_text,
                directory.as_deref(),
                &emitted_uid,
                &emitted_modality,
                emitted_study_uid.as_deref(),
            ));
        }
        let skipped_values: Option<Vec<Value>> = if args.detail {
            let mut values = Vec::with_capacity(scan.skipped.len());
            for entry in &scan.skipped {
                values.push(self.skipped_entry_json(entry));
            }
            Some(values)
        } else {
            None
        };
        let has_more = end < total;
        let display_directory = self
            .directory_display_for_path(&dir)
            .unwrap_or_else(|| ".".to_string());
        let mut payload = json!({
            "directory": display_directory,
            "series": series_entries,
            "total": total,
            "offset": start,
            "limit": args.limit,
            "has_more": has_more,
            "next_offset": if has_more { Some(end) } else { None },
            "skipped_count": scan.skipped.len()
        });
        if args.recursive {
            payload["recursive"] = json!(true);
        }
        if args.detail {
            payload["skipped"] = Value::Array(skipped_values.unwrap_or_default());
        }
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }

    fn tool_list_studies(&mut self, args: ListArgs) -> Result<String, String> {
        let dir = self.resolve_directory(&args.directory)?;
        let scan_result = if args.recursive {
            scan_series_metadata_recursive(&dir)
        } else {
            scan_series_metadata(&dir)
        };
        let mut scan = scan_result.map_err(|err| {
            if self.show_free_text {
                err.to_string()
            } else {
                "failed to scan directory".to_string()
            }
        })?;
        for volume in &mut scan.volumes {
            self.ensure_split_folder_warning(volume);
        }
        let show_free_text = self.show_free_text;
        struct StudyBucket {
            raw_study_uid: Option<String>,
            description: Option<String>,
            body_part: Option<String>,
            series: Vec<Value>,
        }
        let mut studies: BTreeMap<String, StudyBucket> = BTreeMap::new();
        for volume in &scan.volumes {
            let study_uid = volume
                .study_uid
                .clone()
                .unwrap_or_else(|| "unknown".to_string());
            let bucket = studies.entry(study_uid).or_insert_with(|| StudyBucket {
                raw_study_uid: None,
                description: None,
                body_part: None,
                series: Vec::new(),
            });
            if bucket.raw_study_uid.is_none() {
                bucket.raw_study_uid = volume.study_uid.clone();
            }
            if bucket.description.is_none() {
                bucket.description = volume.study_description.clone();
            }
            if bucket.body_part.is_none() {
                bucket.body_part = volume.body_part.clone();
            }
            let directory = volume
                .source_directory
                .as_deref()
                .and_then(|path| self.directory_display_for_path(path));
            let emitted_uid = self.emit_uid(&volume.series_uid);
            let emitted_modality = self.emit_modality(&volume.modality);
            bucket.series.push(study_series_json(
                volume,
                args.detail,
                show_free_text,
                directory.as_deref(),
                &emitted_uid,
                &emitted_modality,
            ));
        }
        let total = studies.len();
        let start = args.offset.min(total);
        let end = start.saturating_add(args.limit).min(total);
        let mut study_entries = Vec::with_capacity(end.saturating_sub(start));
        for (study_uid, bucket) in studies.into_iter().skip(start).take(end - start) {
            let mut entry = Map::new();
            let emitted_study_uid = if let Some(raw) = &bucket.raw_study_uid {
                self.emit_uid(raw)
            } else {
                "unknown".to_string()
            };
            entry.insert("study_uid".to_string(), json!(emitted_study_uid));
            let _ = study_uid;
            if self.show_free_text
                && let Some(description) = &bucket.description
            {
                entry.insert("description".to_string(), json!(description));
                entry.insert("study_description".to_string(), json!(description));
            }
            if let Some(body_part) = &bucket.body_part
                && (self.show_free_text || is_allow_listed_body_part(body_part))
            {
                let value = if self.show_free_text {
                    body_part.clone()
                } else {
                    body_part.trim().to_ascii_uppercase()
                };
                entry.insert("body_part".to_string(), json!(value));
            }
            entry.insert("series".to_string(), Value::Array(bucket.series));
            study_entries.push(Value::Object(entry));
        }
        let has_more = end < total;
        let display_directory = self
            .directory_display_for_path(&dir)
            .unwrap_or_else(|| ".".to_string());
        let mut payload = json!({
            "directory": display_directory,
            "recursive": args.recursive,
            "studies": study_entries,
            "total": total,
            "offset": start,
            "limit": args.limit,
            "has_more": has_more,
            "next_offset": if has_more { Some(end) } else { None },
            "skipped_count": scan.skipped.len()
        });
        if args.detail {
            let mut values = Vec::with_capacity(scan.skipped.len());
            for entry in &scan.skipped {
                values.push(self.skipped_entry_json(entry));
            }
            payload["skipped"] = Value::Array(values);
        }
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }

    fn tool_render_slice(&mut self, args: RenderArgs) -> Result<Value, ToolCallError> {
        let index = args.index.expect("slice parser requires index");
        let show_free_text = self.show_free_text;
        let cached = self
            .cached_volume(&args.directory, &args.series_uid)
            .map_err(ToolCallError::Operational)?;
        let (window, window_info) = resolve_view_window(
            cached,
            args.window,
            args.plane,
            Some(index),
            false,
            args.max_size,
            args.crop,
            args.zoom,
        )?;
        let (image, metadata) = render_slice_capped_view(
            &cached.volume,
            args.plane,
            index,
            window,
            args.max_size,
            args.crop,
            args.zoom,
        )
        .map_err(|err| ToolCallError::Operational(err.to_string()))?;
        let warnings: Vec<String> = if show_free_text {
            cached.volume.warnings.clone()
        } else {
            cached
                .volume
                .warnings
                .iter()
                .map(|warning| safe_warning(warning))
                .collect()
        };
        let metadata = render_metadata_json(
            args.plane,
            Some(index),
            &image,
            &metadata,
            &window_info,
            &warnings,
            args.detail,
            args.crop,
            Some(args.zoom),
        );
        tool_image_and_text(&image, &metadata).map_err(ToolCallError::Operational)
    }

    fn tool_render_mip(&mut self, args: RenderArgs) -> Result<Value, ToolCallError> {
        let show_free_text = self.show_free_text;
        let cached = self
            .cached_volume(&args.directory, &args.series_uid)
            .map_err(ToolCallError::Operational)?;
        let (window, window_info) = resolve_view_window(
            cached,
            args.window,
            args.plane,
            None,
            true,
            args.max_size,
            args.crop,
            args.zoom,
        )?;
        let (image, metadata) = render_mip_capped_view(
            &cached.volume,
            args.plane,
            window,
            args.max_size,
            args.crop,
            args.zoom,
        )
        .map_err(|err| ToolCallError::Operational(err.to_string()))?;
        let warnings: Vec<String> = if show_free_text {
            cached.volume.warnings.clone()
        } else {
            cached
                .volume
                .warnings
                .iter()
                .map(|warning| safe_warning(warning))
                .collect()
        };
        let metadata = render_metadata_json(
            args.plane,
            None,
            &image,
            &metadata,
            &window_info,
            &warnings,
            args.detail,
            args.crop,
            Some(args.zoom),
        );
        tool_image_and_text(&image, &metadata).map_err(ToolCallError::Operational)
    }

    fn tool_probe(&mut self, args: ProbeArgs) -> Result<String, String> {
        let default_max_size = self.default_max_size;
        let show_free_text = self.show_free_text;
        let _ = args.detail;
        let cached = self.cached_volume(&args.directory, &args.series_uid)?;
        let (x, y, z) = match args.target {
            ProbeTarget::Voxel { x, y, z } => (x, y, z),
            ProbeTarget::Image {
                render,
                column,
                row,
            } => {
                let metadata = resolve_render_metadata(&cached.volume, &render, default_max_size)?;
                if column >= render.width || row >= render.height {
                    return Err(format!(
                        "image coordinate ({column},{row}) is out of range for rendered image {}x{}",
                        render.width, render.height
                    ));
                }
                let voxel = image_pixel_to_voxel_continuous(
                    &cached.volume,
                    &metadata,
                    column as f64,
                    row as f64,
                );
                (
                    nearest_voxel_index(voxel[0], cached.volume.cols, "x")?,
                    nearest_voxel_index(voxel[1], cached.volume.rows, "y")?,
                    nearest_voxel_index(voxel[2], cached.volume.slices, "z")?,
                )
            }
        };
        let result = cached
            .volume
            .probe(x, y, z)
            .map_err(|err| err.to_string())?;
        let mut payload =
            serde_json::to_value(result).map_err(|err| format!("serialization failed: {err}"))?;
        payload["voxel"] = json!({"x": x, "y": y, "z": z});
        payload["voxel_xyz"] = json!([x, y, z]);
        let warnings = output_warnings(&cached.volume.warnings, show_free_text);
        if !warnings.is_empty() {
            payload["warnings"] = json!(warnings);
        }
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }

    fn tool_region_statistics(&mut self, args: RegionArgs) -> Result<String, String> {
        let default_max_size = self.default_max_size;
        let show_free_text = self.show_free_text;
        let cached = self.cached_volume(&args.directory, &args.series_uid)?;
        let (slice, shape, mapped_voxel) = if let Some(render) = &args.image {
            let metadata = resolve_render_metadata(&cached.volume, render, default_max_size)?;
            let (slice, shape, voxel) =
                map_region_from_image(&cached.volume, render, &metadata, &args.shape)?;
            (slice, shape, Some(voxel))
        } else {
            (
                args.slice,
                args.shape.clone(),
                Some(region_shape_voxel_json(args.slice, &args.shape)),
            )
        };
        let mut payload = region_statistics_value(&cached.volume, slice, &shape)?;
        if let Some(voxel) = mapped_voxel {
            payload["voxel"] = voxel;
        }
        let warnings = output_warnings(&cached.volume.warnings, show_free_text);
        if !warnings.is_empty() {
            payload["warnings"] = json!(warnings);
        }
        let _ = args.detail;
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }

    fn tool_volume_extrema(&mut self, args: ExtremaArgs) -> Result<String, String> {
        let show_free_text = self.show_free_text;
        let cached = self.cached_volume(&args.directory, &args.series_uid)?;
        let volume = &cached.volume;
        let (x0, y0, z0, x1, y1, z1) =
            args.bounds
                .unwrap_or((0, 0, 0, volume.cols, volume.rows, volume.slices));
        if x0 >= x1
            || y0 >= y1
            || z0 >= z1
            || x1 > volume.cols
            || y1 > volume.rows
            || z1 > volume.slices
        {
            return Err(format!(
                "box ({x0},{y0},{z0})..({x1},{y1},{z1}) is outside the volume or empty for cols={}, rows={}, slices={}",
                volume.cols, volume.rows, volume.slices
            ));
        }
        let mut min: Option<(f64, usize, usize, usize)> = None;
        let mut max: Option<(f64, usize, usize, usize)> = None;
        let mut count = 0usize;
        for z in z0..z1 {
            let slice = volume
                .data
                .get(z)
                .ok_or_else(|| "selected slice data is not loaded".to_string())?;
            for y in y0..y1 {
                for x in x0..x1 {
                    let raw = slice.raw_value(y * volume.cols + x).ok_or_else(|| {
                        "slice pixel data is shorter than declared dimensions".to_string()
                    })?;
                    let value = f64::from(raw) * slice.slope + slice.intercept;
                    if !value.is_finite() {
                        return Err(
                            "rescaled voxel value is not finite; check RescaleSlope/RescaleIntercept"
                                .to_string(),
                        );
                    }
                    let value = if value == 0.0 { 0.0 } else { value };
                    count += 1;
                    if min.is_none_or(|(current, _, _, _)| value < current) {
                        min = Some((value, x, y, z));
                    }
                    if max.is_none_or(|(current, _, _, _)| value > current) {
                        max = Some((value, x, y, z));
                    }
                }
            }
        }
        let (min_value, min_x, min_y, min_z) =
            min.ok_or_else(|| "box contains no voxels".to_string())?;
        let (max_value, max_x, max_y, max_z) =
            max.ok_or_else(|| "box contains no voxels".to_string())?;
        let mut payload = json!({
            "min": {
                "value": min_value,
                "voxel": {"x": min_x, "y": min_y, "z": min_z},
                "patient_mm": volume.patient_mm(min_x, min_y, min_z).map_err(|err| err.to_string())?
            },
            "max": {
                "value": max_value,
                "voxel": {"x": max_x, "y": max_y, "z": max_z},
                "patient_mm": volume.patient_mm(max_x, max_y, max_z).map_err(|err| err.to_string())?
            },
            "count": count,
            "box": {"x0": x0, "y0": y0, "z0": z0, "x1": x1, "y1": y1, "z1": z1}
        });
        let warnings = output_warnings(&cached.volume.warnings, show_free_text);
        if !warnings.is_empty() {
            payload["warnings"] = json!(warnings);
        }
        let _ = args.detail;
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }

    fn tool_line_profile(&mut self, args: LineProfileArgs) -> Result<String, String> {
        let show_free_text = self.show_free_text;
        let cached = self.cached_volume(&args.directory, &args.series_uid)?;
        let volume = &cached.volume;
        let resolve_point = |spec: PointSpec| -> Result<([f64; 3], [f64; 3]), String> {
            match spec {
                PointSpec::Voxel(voxel) => {
                    validate_voxel_continuous_point(volume, voxel, "point")?;
                    let patient = voxel_continuous_to_patient_mm(volume, voxel);
                    validate_patient_slice_extent(volume, patient)?;
                    Ok((voxel, patient))
                }
                PointSpec::PatientMm(patient) => {
                    validate_patient_slice_extent(volume, patient)?;
                    let voxel = patient_to_voxel_continuous(volume, patient);
                    validate_voxel_continuous_point(volume, voxel, "point")?;
                    Ok((voxel, patient))
                }
            }
        };
        let (start_voxel, start_patient) = resolve_point(args.start)?;
        let (end_voxel, end_patient) = resolve_point(args.end)?;
        let delta = [
            end_patient[0] - start_patient[0],
            end_patient[1] - start_patient[1],
            end_patient[2] - start_patient[2],
        ];
        let length_mm = dot3(delta, delta).sqrt();
        if !length_mm.is_finite() {
            return Err("line profile length is not finite".to_string());
        }
        let min_spacing = volume
            .spacing_mm
            .iter()
            .copied()
            .filter(|value| value.is_finite() && *value > 0.0)
            .fold(f64::INFINITY, f64::min);
        let step = args.step_mm.unwrap_or(min_spacing);
        if !step.is_finite() || step <= 0.0 {
            return Err("line profile step must be positive and finite".to_string());
        }
        let intervals = match args.samples {
            Some(samples) => samples - 1,
            None if length_mm == 0.0 => 0,
            None => (length_mm / step).ceil().max(1.0) as usize,
        };
        if intervals > 100_000 {
            return Err(
                "line profile would need more than 100000 samples; increase step_mm or use samples"
                    .to_string(),
            );
        }
        let mut samples = Vec::with_capacity(intervals + 1);
        for index in 0..=intervals {
            let t = if intervals == 0 {
                0.0
            } else {
                index as f64 / intervals as f64
            };
            let patient = [
                start_patient[0] + delta[0] * t,
                start_patient[1] + delta[1] * t,
                start_patient[2] + delta[2] * t,
            ];
            validate_patient_slice_extent(volume, patient)?;
            let voxel_continuous = patient_to_voxel_continuous(volume, patient);
            validate_voxel_continuous_point(volume, voxel_continuous, "sample")?;
            let value = sample_rescaled_continuous(volume, voxel_continuous)?;
            samples.push(json!({
                "distance_mm": length_mm * t,
                "patient_mm": patient,
                "voxel": {
                    "x": voxel_continuous[0].round() as i64,
                    "y": voxel_continuous[1].round() as i64,
                    "z": voxel_continuous[2].round() as i64
                },
                "value": value
            }));
        }
        let rounded = |point: [f64; 3]| -> Value {
            json!({
                "x": point[0].round() as i64,
                "y": point[1].round() as i64,
                "z": point[2].round() as i64
            })
        };
        let mut payload = json!({
            "start": {
                "voxel": rounded(start_voxel),
                "patient_mm": start_patient
            },
            "end": {
                "voxel": rounded(end_voxel),
                "patient_mm": end_patient
            },
            "length_mm": length_mm,
            "step_mm": if intervals > 0 { length_mm / intervals as f64 } else { 0.0 },
            "samples": samples
        });
        let warnings = output_warnings(&cached.volume.warnings, show_free_text);
        if !warnings.is_empty() {
            payload["warnings"] = json!(warnings);
        }
        let _ = args.detail;
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }

    fn call_tool(&mut self, name: &str, arguments: &Map<String, Value>) -> Result<Value, McpError> {
        match name {
            LIST_SERIES_TOOL | "list-series" | "listSeries" => {
                let args = parse_list_args(arguments, 200)?;
                Ok(match self.tool_list_series(args) {
                    Ok(text) => tool_text(text),
                    Err(message) => tool_error(message),
                })
            }
            LIST_STUDIES_TOOL | "list-studies" | "listStudies" | "discover" => {
                let mut args = parse_list_args(arguments, 50)?;
                if !arguments
                    .get("recursive")
                    .is_some_and(|value| !value.is_null())
                {
                    args.recursive = true;
                }
                Ok(match self.tool_list_studies(args) {
                    Ok(text) => tool_text(text),
                    Err(message) => tool_error(message),
                })
            }
            RENDER_SLICE_TOOL | "render-slice" | "renderSlice" => {
                let args = parse_render_args(arguments, true, self.default_max_size)?;
                match self.tool_render_slice(args) {
                    Ok(value) => Ok(value),
                    Err(ToolCallError::InvalidParams(message)) => {
                        Err(McpError::invalid_params(message))
                    }
                    Err(ToolCallError::Operational(message)) => Ok(tool_error(message)),
                }
            }
            RENDER_MIP_TOOL | "render-mip" | "renderMip" => {
                let args = parse_render_args(arguments, false, self.default_max_size)?;
                match self.tool_render_mip(args) {
                    Ok(value) => Ok(value),
                    Err(ToolCallError::InvalidParams(message)) => {
                        Err(McpError::invalid_params(message))
                    }
                    Err(ToolCallError::Operational(message)) => Ok(tool_error(message)),
                }
            }
            PROBE_VOXEL_TOOL | "probe" | "probe-voxel" | "probeVoxel" => {
                let args = parse_probe_args(arguments)?;
                Ok(match self.tool_probe(args) {
                    Ok(text) => tool_text(text),
                    Err(message) => tool_error(message),
                })
            }
            REGION_STATISTICS_TOOL | "region-stats" | "region_stats" | "regionStatistics" => {
                let args = parse_region_args(arguments)?;
                Ok(match self.tool_region_statistics(args) {
                    Ok(text) => tool_text(text),
                    Err(message) => tool_error(message),
                })
            }
            VOLUME_EXTREMA_TOOL | "volume-extrema" | "volumeExtrema" | "extrema"
            | "find_extrema" | "find-extrema" | "min_max" | "min-max" => {
                let args = parse_extrema_args(arguments)?;
                Ok(match self.tool_volume_extrema(args) {
                    Ok(text) => tool_text(text),
                    Err(message) => tool_error(message),
                })
            }
            LINE_PROFILE_TOOL | "line-profile" | "lineProfile" | "line" | "profile" => {
                let args = parse_line_profile_args(arguments)?;
                Ok(match self.tool_line_profile(args) {
                    Ok(text) => tool_text(text),
                    Err(message) => tool_error(message),
                })
            }
            other => Err(McpError::invalid_params(format!("unknown tool '{other}'"))),
        }
    }

    fn handle_request(&mut self, method: &str, params: Option<&Value>) -> Result<Value, McpError> {
        match method {
            "initialize" => {
                let object = params.and_then(Value::as_object).ok_or_else(|| {
                    McpError::invalid_params("initialize requires an object params payload")
                })?;
                let requested = object
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        McpError::invalid_params("initialize requires a string protocolVersion")
                    })?;
                Ok(json!({
                    "protocolVersion": negotiate_protocol_version(requested),
                    "capabilities": {"tools": {}},
                    "serverInfo": {
                        "name": "voxel",
                        "title": "voxel",
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "instructions": "Read-only DICOM volume server. Images and metadata may contain burned-in patient text; use only public or properly de-identified studies unless the model provider runs locally."
                }))
            }
            "notifications/initialized" => Ok(json!({})),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tools_list()})),
            "tools/call" => {
                let object = params.and_then(Value::as_object).ok_or_else(|| {
                    McpError::invalid_params("tools/call requires an object params payload")
                })?;
                let name = object.get("name").and_then(Value::as_str).ok_or_else(|| {
                    McpError::invalid_params("tools/call requires a string tool name")
                })?;
                let empty = Map::new();
                let arguments = match object.get("arguments") {
                    None | Some(Value::Null) => &empty,
                    Some(Value::Object(map)) => map,
                    Some(_) => {
                        return Err(McpError::invalid_params(
                            "tools/call arguments must be an object",
                        ));
                    }
                };
                self.call_tool(name, arguments)
            }
            other => Err(McpError::method_not_found(other)),
        }
    }

    fn handle_line(&mut self, line: &[u8]) -> Option<Value> {
        let text = match std::str::from_utf8(line) {
            Ok(text) => text.trim_end_matches(['\r', '\n']),
            Err(_) => {
                return Some(error_response(
                    Value::Null,
                    -32700,
                    "Parse error: invalid UTF-8",
                ));
            }
        };
        let value: Value = match serde_json::from_str(text) {
            Ok(value) => value,
            Err(_) => return Some(error_response(Value::Null, -32700, "Parse error")),
        };
        let Value::Object(object) = value else {
            return Some(error_response(Value::Null, -32600, "Invalid Request"));
        };
        let id_present = object.contains_key("id");
        let id_value = object.get("id").cloned();
        if let Some(id) = &id_value
            && !(id.is_null() || id.is_string() || id.is_number())
        {
            return Some(error_response(
                Value::Null,
                -32600,
                "Invalid Request: id must be string, number, or null",
            ));
        }
        let valid_envelope = object.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
            && object.get("method").and_then(Value::as_str).is_some();
        if !valid_envelope {
            let id = if id_present {
                id_value.unwrap_or(Value::Null)
            } else {
                Value::Null
            };
            return Some(error_response(id, -32600, "Invalid Request"));
        }
        if !id_present {
            // JSON-RPC notifications never receive a response.
            return None;
        }
        let id = id_value.unwrap_or(Value::Null);
        let method = object
            .get("method")
            .and_then(Value::as_str)
            .expect("validated method string");
        let params = object.get("params");
        match self.handle_request(method, params) {
            Ok(result) => Some(success_response(id, result)),
            Err(err) => Some(error_response(id, err.code, &err.message)),
        }
    }
}

/// Run the MCP stdio server against `root` until stdin reaches EOF.
pub fn serve_stdio(root: &Path, default_max_size: usize) -> Result<(), Error> {
    serve_stdio_with_limits(
        root,
        default_max_size,
        DEFAULT_MAX_VOLUME_MB,
        DEFAULT_MAX_CACHE_MB,
    )
}

/// Run the MCP stdio server with explicit per-volume and total cache budgets
/// (in MiB).
pub fn serve_stdio_with_limits(
    root: &Path,
    default_max_size: usize,
    max_volume_mb: usize,
    max_cache_mb: usize,
) -> Result<(), Error> {
    serve_stdio_with_limits_and_privacy(root, default_max_size, max_volume_mb, max_cache_mb, false)
}

/// Run the MCP stdio server with explicit memory budgets and free-text policy.
pub fn serve_stdio_with_limits_and_privacy(
    root: &Path,
    default_max_size: usize,
    max_volume_mb: usize,
    max_cache_mb: usize,
    show_free_text: bool,
) -> Result<(), Error> {
    if default_max_size == 0 || default_max_size > MAX_IMAGE_SIZE {
        return Err(Error::Usage(format!(
            "maximum MCP image size must be in 1..={MAX_IMAGE_SIZE}, found {default_max_size}"
        )));
    }
    if max_volume_mb == 0 || max_cache_mb == 0 {
        return Err(Error::Usage(
            "MCP memory budgets must be positive MiB values".to_string(),
        ));
    }
    let max_volume_bytes = max_volume_mb
        .checked_mul(1024 * 1024)
        .ok_or_else(|| Error::Usage("MCP max-volume budget overflow".to_string()))?;
    let max_cache_bytes = max_cache_mb
        .checked_mul(1024 * 1024)
        .ok_or_else(|| Error::Usage("MCP max-cache budget overflow".to_string()))?;
    let canonical_root = fs::canonicalize(root).map_err(|err| Error::Io(err).with_path(root))?;
    let metadata = fs::metadata(&canonical_root).map_err(|err| Error::Io(err).with_path(root))?;
    if !metadata.is_dir() {
        return Err(Error::Usage(format!(
            "MCP root '{}' is not a directory",
            root.display()
        )));
    }
    let mut server = McpServer {
        root: canonical_root,
        default_max_size,
        show_free_text,
        salt: generate_salt(),
        directory_ids: HashMap::new(),
        uid_to_token: HashMap::new(),
        token_to_uid: HashMap::new(),
        modality_to_token: HashMap::new(),
        modality_token_owner: HashMap::new(),
        cache: HashMap::new(),
        max_volume_bytes,
        max_cache_bytes,
        cache_bytes: 0,
        use_counter: 0,
    };
    let root_path = server.root.clone();
    server.register_directory_path(&root_path);
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    loop {
        match read_message_line(&mut reader, MAX_MESSAGE_BYTES)? {
            LineRead::Eof => break,
            LineRead::TooLong => {
                write_json_line(
                    &mut writer,
                    &error_response(Value::Null, -32700, "Parse error: message too large"),
                )?;
            }
            LineRead::Line(line) => {
                if line.iter().all(|byte| byte.is_ascii_whitespace()) {
                    continue;
                }
                if let Some(response) = server.handle_line(&line) {
                    write_json_line(&mut writer, &response)?;
                }
            }
        }
    }
    writer.flush()?;
    Ok(())
}

fn find_arg<'a>(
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

fn string_arg(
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

fn integer_arg(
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

fn number_arg(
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

fn has_non_null(args: &Map<String, Value>, keys: &[&str]) -> bool {
    keys.iter()
        .any(|key| args.get(*key).is_some_and(|value| !value.is_null()))
}

fn check_allowed_keys(args: &Map<String, Value>, allowed: &[&str]) -> Result<(), McpError> {
    for key in args.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(McpError::invalid_params(format!(
                "unknown argument '{key}'"
            )));
        }
    }
    Ok(())
}

fn parse_common_directory(args: &Map<String, Value>) -> Result<String, McpError> {
    Ok(string_arg(args, &["directory", "dir", "path"], false)?
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| ".".to_string()))
}

fn parse_series_uid(args: &Map<String, Value>) -> Result<String, McpError> {
    let uid = string_arg(args, &["series_uid", "series"], true)?.expect("required string present");
    if uid.is_empty() {
        return Err(McpError::invalid_params(
            "argument 'series_uid' must not be empty",
        ));
    }
    Ok(uid)
}

struct ListArgs {
    directory: String,
    detail: bool,
    recursive: bool,
    limit: usize,
    offset: usize,
}

fn parse_list_args(args: &Map<String, Value>, default_limit: usize) -> Result<ListArgs, McpError> {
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

fn parse_plane(args: &Map<String, Value>) -> Result<Plane, McpError> {
    let text = string_arg(args, &["plane"], true)?.expect("required string present");
    Plane::parse(&text).map_err(|err| McpError::invalid_params(err.to_string()))
}

fn parse_max_size(args: &Map<String, Value>, default_max_size: usize) -> Result<usize, McpError> {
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

fn parse_window_args(args: &Map<String, Value>) -> Result<WindowChoice, McpError> {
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

fn parse_explicit_window(text: &str) -> Result<Window, McpError> {
    Window::parse(text).map_err(|err| {
        McpError::invalid_params(format!(
            "{err}; expected 'C,W' or preset lung, soft-tissue, bone, brain"
        ))
    })
}

fn parse_boolish(value: &Value, name: &str) -> Result<bool, McpError> {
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

fn parse_detail_arg(args: &Map<String, Value>) -> Result<bool, McpError> {
    let mut detail = false;
    if let Some(value) = args.get("detail").filter(|value| !value.is_null()) {
        detail = parse_boolish(value, "detail")?;
    }
    if let Some(value) = args.get("compact").filter(|value| !value.is_null()) {
        detail = !parse_boolish(value, "compact")?;
    }
    Ok(detail)
}

fn finite_crop_number(value: &Value, name: &str) -> Result<f64, McpError> {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or_else(|| McpError::invalid_params(format!("crop field '{name}' must be finite")))
}

fn parse_crop_value(value: &Value) -> Result<CropRect, McpError> {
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

fn parse_crop_arg(args: &Map<String, Value>) -> Result<Option<CropRect>, McpError> {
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

fn parse_zoom_arg(args: &Map<String, Value>) -> Result<f64, McpError> {
    match number_arg(args, &["zoom"], false)? {
        Some(zoom) if zoom > 0.0 => Ok(zoom),
        Some(_) => Err(McpError::invalid_params("argument 'zoom' must be > 0")),
        None => Ok(1.0),
    }
}

struct RenderArgs {
    directory: String,
    series_uid: String,
    plane: Plane,
    index: Option<usize>,
    window: WindowChoice,
    max_size: usize,
    detail: bool,
    crop: Option<CropRect>,
    zoom: f64,
}

fn parse_render_args(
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

struct RenderRefArgs {
    plane: Plane,
    index: usize,
    width: usize,
    height: usize,
    max_size: Option<usize>,
    crop: Option<CropRect>,
    zoom: f64,
}

fn nested_render_ref_map(args: &Map<String, Value>) -> Option<&Map<String, Value>> {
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

fn lookup_value<'a>(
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

fn parse_size_value(value: &Value) -> Result<(usize, usize), McpError> {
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

fn parse_image_ref(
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

enum ProbeTarget {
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

struct ProbeArgs {
    directory: String,
    series_uid: String,
    detail: bool,
    target: ProbeTarget,
}

fn parse_voxel_text(text: &str) -> Result<(usize, usize, usize), McpError> {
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

fn parse_probe_args(args: &Map<String, Value>) -> Result<ProbeArgs, McpError> {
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
    let detail = parse_detail_arg(args)?;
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
            detail,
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
        detail,
        target: ProbeTarget::Voxel { x, y, z },
    })
}

#[derive(Clone)]
enum RegionShape {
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

struct RegionArgs {
    directory: String,
    series_uid: String,
    slice: usize,
    shape: RegionShape,
    detail: bool,
    image: Option<RenderRefArgs>,
}

fn parse_region_args(args: &Map<String, Value>) -> Result<RegionArgs, McpError> {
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
    let detail = parse_detail_arg(args)?;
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
        detail,
        image,
    })
}

type BoxBounds = (usize, usize, usize, usize, usize, usize);

struct ExtremaArgs {
    directory: String,
    series_uid: String,
    detail: bool,
    bounds: Option<BoxBounds>,
}

fn parse_usize_value(value: &Value, name: &str) -> Result<usize, McpError> {
    let raw = value.as_u64().ok_or_else(|| {
        McpError::invalid_params(format!("'{name}' must be a non-negative integer"))
    })?;
    usize::try_from(raw).map_err(|_| McpError::invalid_params(format!("'{name}' is too large")))
}

fn parse_bounds_from_map(map: &Map<String, Value>) -> Result<Option<BoxBounds>, McpError> {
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

fn parse_extrema_args(args: &Map<String, Value>) -> Result<ExtremaArgs, McpError> {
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
    let detail = parse_detail_arg(args)?;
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
        detail,
        bounds,
    })
}

#[derive(Clone, Copy)]
enum PointSpec {
    Voxel([f64; 3]),
    PatientMm([f64; 3]),
}

struct LineProfileArgs {
    directory: String,
    series_uid: String,
    detail: bool,
    start: PointSpec,
    end: PointSpec,
    step_mm: Option<f64>,
    samples: Option<usize>,
}

fn parse_triple(value: &Value, what: &str) -> Result<[f64; 3], McpError> {
    let parse_number = |value: &Value| -> Result<f64, McpError> {
        value
            .as_f64()
            .filter(|number| number.is_finite())
            .ok_or_else(|| {
                McpError::invalid_params(format!("{what} components must be finite numbers"))
            })
    };
    match value {
        Value::Array(items) if items.len() == 3 => Ok([
            parse_number(&items[0])?,
            parse_number(&items[1])?,
            parse_number(&items[2])?,
        ]),
        Value::Object(object) => {
            let x = object
                .get("x")
                .ok_or_else(|| McpError::invalid_params(format!("{what} requires x, y, z")))?;
            let y = object
                .get("y")
                .ok_or_else(|| McpError::invalid_params(format!("{what} requires x, y, z")))?;
            let z = object
                .get("z")
                .ok_or_else(|| McpError::invalid_params(format!("{what} requires x, y, z")))?;
            Ok([parse_number(x)?, parse_number(y)?, parse_number(z)?])
        }
        Value::String(text) => {
            let parts: Vec<&str> = text.split(',').map(str::trim).collect();
            if parts.len() != 3 {
                return Err(McpError::invalid_params(format!(
                    "{what} string must be 'x,y,z'"
                )));
            }
            let parse = |part: &str| -> Result<f64, McpError> {
                part.parse::<f64>()
                    .ok()
                    .filter(|number| number.is_finite())
                    .ok_or_else(|| {
                        McpError::invalid_params(format!("invalid {what} value '{part}'"))
                    })
            };
            Ok([parse(parts[0])?, parse(parts[1])?, parse(parts[2])?])
        }
        _ => Err(McpError::invalid_params(format!(
            "{what} must be [x,y,z], an {{x,y,z}} object, or 'x,y,z'"
        ))),
    }
}

fn parse_point_spec(value: &Value, name: &str) -> Result<PointSpec, McpError> {
    if let Value::Object(object) = value {
        if let Some(mm) = object
            .get("patient_mm")
            .or_else(|| object.get("mm"))
            .filter(|value| !value.is_null())
        {
            return Ok(PointSpec::PatientMm(parse_triple(mm, name)?));
        }
        if let Some(voxel) = object.get("voxel") {
            return match voxel {
                Value::Object(inner) => Ok(PointSpec::Voxel(parse_triple(
                    &Value::Object(inner.clone()),
                    name,
                )?)),
                _ => Ok(PointSpec::Voxel(parse_triple(voxel, name)?)),
            };
        }
    }
    Ok(PointSpec::Voxel(parse_triple(value, name)?))
}

fn parse_line_point(
    args: &Map<String, Value>,
    primary_keys: &[&str],
    voxel_keys: &[&str],
    mm_keys: &[&str],
) -> Result<Option<PointSpec>, McpError> {
    for key in primary_keys {
        if let Some(value) = args.get(*key).filter(|value| !value.is_null()) {
            return Ok(Some(parse_point_spec(value, key)?));
        }
    }
    for key in mm_keys {
        if let Some(value) = args.get(*key).filter(|value| !value.is_null()) {
            return Ok(Some(PointSpec::PatientMm(parse_triple(value, key)?)));
        }
    }
    for key in voxel_keys {
        if let Some(value) = args.get(*key).filter(|value| !value.is_null()) {
            return Ok(Some(PointSpec::Voxel(parse_triple(value, key)?)));
        }
    }
    Ok(None)
}

fn parse_line_profile_args(args: &Map<String, Value>) -> Result<LineProfileArgs, McpError> {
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
            "start",
            "end",
            "from",
            "to",
            "start_voxel",
            "end_voxel",
            "start_mm",
            "end_mm",
            "start_patient_mm",
            "end_patient_mm",
            "x0",
            "y0",
            "z0",
            "x1",
            "y1",
            "z1",
            "step_mm",
            "step",
            "samples",
        ],
    )?;
    let directory = parse_common_directory(args)?;
    let series_uid = parse_series_uid(args)?;
    let detail = parse_detail_arg(args)?;
    let has_flat = ["x0", "y0", "z0", "x1", "y1", "z1"]
        .iter()
        .any(|key| args.get(*key).is_some_and(|value| !value.is_null()));
    let (start, end) = if has_flat {
        let get = |key: &str| -> Result<f64, McpError> {
            number_arg(args, &[key], true)?.ok_or_else(|| {
                McpError::invalid_params(format!("missing required argument '{key}'"))
            })
        };
        (
            PointSpec::Voxel([get("x0")?, get("y0")?, get("z0")?]),
            PointSpec::Voxel([get("x1")?, get("y1")?, get("z1")?]),
        )
    } else {
        let start = parse_line_point(
            args,
            &["start", "from"],
            &["start_voxel"],
            &["start_mm", "start_patient_mm"],
        )?
        .ok_or_else(|| {
            McpError::invalid_params(
                "missing line profile point 'start' (voxel x,y,z or patient_mm)",
            )
        })?;
        let end = parse_line_point(
            args,
            &["end", "to"],
            &["end_voxel"],
            &["end_mm", "end_patient_mm"],
        )?
        .ok_or_else(|| {
            McpError::invalid_params("missing line profile point 'end' (voxel x,y,z or patient_mm)")
        })?;
        (start, end)
    };
    let step_mm = match number_arg(args, &["step_mm", "step"], false)? {
        Some(value) if value > 0.0 => Some(value),
        Some(_) => {
            return Err(McpError::invalid_params("argument 'step_mm' must be > 0"));
        }
        None => None,
    };
    let samples = match integer_arg(args, &["samples"], false)? {
        Some(value) if (2..=100_000).contains(&value) => Some(value),
        Some(_) => {
            return Err(McpError::invalid_params(
                "argument 'samples' must be between 2 and 100000",
            ));
        }
        None => None,
    };
    if step_mm.is_some() && samples.is_some() {
        return Err(McpError::invalid_params(
            "specify either step_mm or samples, not both",
        ));
    }
    Ok(LineProfileArgs {
        directory,
        series_uid,
        detail,
        start,
        end,
        step_mm,
        samples,
    })
}

fn region_shape_voxel_json(slice: usize, shape: &RegionShape) -> Value {
    match shape {
        RegionShape::Rectangle {
            x,
            y,
            width,
            height,
        } => json!({
            "shape": "rectangle",
            "slice": slice,
            "z": slice,
            "x": x,
            "y": y,
            "width": width,
            "height": height
        }),
        RegionShape::CirclePixels {
            center_x,
            center_y,
            radius,
        } => json!({
            "shape": "circle",
            "slice": slice,
            "z": slice,
            "center_x": center_x,
            "center_y": center_y,
            "radius": radius
        }),
        RegionShape::CircleMm {
            center_x,
            center_y,
            radius_mm,
        } => json!({
            "shape": "circle",
            "slice": slice,
            "z": slice,
            "center_x": center_x,
            "center_y": center_y,
            "radius_mm": radius_mm
        }),
    }
}

fn region_statistics_value(
    volume: &Volume,
    slice: usize,
    shape: &RegionShape,
) -> Result<Value, String> {
    let slice_data = volume.data.get(slice).ok_or_else(|| {
        format!(
            "slice {slice} is out of range 0..{} (native slice order)",
            volume.slices.saturating_sub(1)
        )
    })?;
    let expected_samples = volume
        .rows
        .checked_mul(volume.cols)
        .ok_or_else(|| "volume dimensions overflow".to_string())?;
    if slice_data.raw.len() != expected_samples {
        return Err("selected slice pixel data is not loaded".to_string());
    }
    let dx = volume.spacing_mm[2];
    let dy = volume.spacing_mm[1];
    match shape {
        RegionShape::CirclePixels {
            center_x,
            center_y,
            radius,
        } => {
            let min_x = center_x - radius;
            let max_x = center_x + radius;
            let min_y = center_y - radius;
            let max_y = center_y + radius;
            if min_x < -0.5 - 1e-9
                || max_x > volume.cols as f64 - 0.5 + 1e-9
                || min_y < -0.5 - 1e-9
                || max_y > volume.rows as f64 - 0.5 + 1e-9
            {
                return Err(format!(
                    "region circle at ({center_x},{center_y}) radius {radius} extends outside native slice bounds {}x{}; refusing to clip silently",
                    volume.cols, volume.rows
                ));
            }
        }
        RegionShape::CircleMm {
            center_x,
            center_y,
            radius_mm,
        } => {
            let rx = radius_mm / dx;
            let ry = radius_mm / dy;
            let min_x = center_x - rx;
            let max_x = center_x + rx;
            let min_y = center_y - ry;
            let max_y = center_y + ry;
            if min_x < -0.5 - 1e-9
                || max_x > volume.cols as f64 - 0.5 + 1e-9
                || min_y < -0.5 - 1e-9
                || max_y > volume.rows as f64 - 0.5 + 1e-9
            {
                return Err(format!(
                    "region circle at ({center_x},{center_y}) radius {radius_mm} mm extends outside native slice bounds {}x{}; refusing to clip silently",
                    volume.cols, volume.rows
                ));
            }
        }
        RegionShape::Rectangle { .. } => {}
    }
    if let RegionShape::Rectangle {
        x,
        y,
        width,
        height,
    } = shape
    {
        let x_end = x
            .checked_add(*width)
            .ok_or_else(|| "rectangle x extent overflow".to_string())?;
        let y_end = y
            .checked_add(*height)
            .ok_or_else(|| "rectangle y extent overflow".to_string())?;
        if x_end > volume.cols || y_end > volume.rows {
            return Err(format!(
                "region rectangle ({x},{y}) {width}x{height} exceeds native slice bounds {}x{} (cols x rows)",
                volume.cols, volume.rows
            ));
        }
    }
    let mut count = 0usize;
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut mean = 0.0_f64;
    let mut m2 = 0.0_f64;
    for y in 0..volume.rows {
        for x in 0..volume.cols {
            let inside = match shape {
                RegionShape::Rectangle {
                    x: rx,
                    y: ry,
                    width,
                    height,
                } => x >= *rx && x < *rx + *width && y >= *ry && y < *ry + *height,
                RegionShape::CirclePixels {
                    center_x,
                    center_y,
                    radius,
                } => {
                    let px = x as f64 - *center_x;
                    let py = y as f64 - *center_y;
                    px * px + py * py <= radius * radius
                }
                RegionShape::CircleMm {
                    center_x,
                    center_y,
                    radius_mm,
                } => {
                    let px = (x as f64 - *center_x) * dx;
                    let py = (y as f64 - *center_y) * dy;
                    px * px + py * py <= radius_mm * radius_mm
                }
            };
            if !inside {
                continue;
            }
            let raw = f64::from(slice_data.raw_value_at(y * volume.cols + x));
            let value = raw * slice_data.slope + slice_data.intercept;
            if !value.is_finite() {
                return Err(
                    "rescaled voxel value is not finite; check RescaleSlope/RescaleIntercept"
                        .to_string(),
                );
            }
            let value = if value == 0.0 { 0.0 } else { value };
            count += 1;
            if value < min {
                min = value;
            }
            if value > max {
                max = value;
            }
            let delta = value - mean;
            mean += delta / count as f64;
            let delta2 = value - mean;
            m2 += delta * delta2;
        }
    }
    if count == 0 {
        return Err("region contains no pixels on the native slice".to_string());
    }
    let variance = (m2 / count as f64).max(0.0);
    let standard_deviation = variance.sqrt();
    // Area is the physical area of the pixels actually measured, so a circle
    // clipped by the slice edge (or sampled on a discrete grid) reports the
    // area of its sampled pixels rather than the unclipped analytic circle.
    let area_mm2 = count as f64 * dx * dy;
    let shape_name = match shape {
        RegionShape::Rectangle { .. } => "rectangle",
        RegionShape::CirclePixels { .. } | RegionShape::CircleMm { .. } => "circle",
    };
    let payload = json!({
        "slice": slice,
        "shape": shape_name,
        "count": count,
        "min": min,
        "max": max,
        "mean": mean,
        "standard_deviation": standard_deviation,
        "std_dev": standard_deviation,
        "area_mm2": area_mm2,
        "pixel_spacing_mm": {"x": dx, "y": dy}
    });
    Ok(payload)
}
