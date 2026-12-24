//! Read-only Model Context Protocol (MCP) server over newline-delimited
//! JSON-RPC 2.0 on stdio, implemented with `serde_json` only.

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::error::Error;
use crate::render::{
    Plane, RenderMetadata, RenderedImage, Window, encode_png, render_mip_capped,
    render_slice_capped,
};
use crate::volume::{Volume, load_selected_series_metadata, scan_series_metadata};

const LATEST_PROTOCOL_VERSION: &str = "2025-11-25";
const SUPPORTED_PROTOCOL_VERSIONS: [&str; 4] =
    ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
pub(crate) const DEFAULT_MAX_IMAGE_SIZE: usize = 768;
const MAX_IMAGE_SIZE: usize = 16_384;
pub(crate) const DEFAULT_MAX_VOLUME_MB: usize = 512;
pub(crate) const DEFAULT_MAX_CACHE_MB: usize = 1024;
const MAX_MESSAGE_BYTES: usize = 8 * 1024 * 1024;

const LIST_SERIES_TOOL: &str = "list_series";
const RENDER_SLICE_TOOL: &str = "render_slice";
const RENDER_MIP_TOOL: &str = "render_mip";
const PROBE_VOXEL_TOOL: &str = "probe_voxel";
const REGION_STATISTICS_TOOL: &str = "region_statistics";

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

fn compute_auto_window(volume: &Volume) -> Result<(Window, WindowInfo), String> {
    const MAX_AUTO_SAMPLES: usize = 1_000_000;
    if volume.data.len() != volume.slices {
        return Err(
            "cannot compute automatic window: volume slice table is inconsistent".to_string(),
        );
    }
    let slice_samples = volume
        .rows
        .checked_mul(volume.cols)
        .ok_or_else(|| "cannot compute automatic window: dimensions overflow".to_string())?;
    let total_samples = slice_samples
        .checked_mul(volume.slices)
        .ok_or_else(|| "cannot compute automatic window: sample count overflow".to_string())?;
    if total_samples == 0 {
        return Err("cannot compute automatic window: volume has no samples".to_string());
    }
    let stride = total_samples.div_ceil(MAX_AUTO_SAMPLES).max(1);
    let capacity = total_samples.div_ceil(stride).max(1);
    let mut values = Vec::with_capacity(capacity);
    let mut global_index = 0usize;
    let mut next_sample = 0usize;
    for slice in &volume.data {
        if slice.raw.len() != slice_samples {
            return Err(
                "cannot compute automatic window: slice pixel data is not loaded".to_string(),
            );
        }
        for &bits in &slice.raw {
            if global_index == next_sample {
                let raw = if slice.signed {
                    i32::from(bits as i16)
                } else {
                    i32::from(bits)
                };
                let value = f64::from(raw) * slice.slope + slice.intercept;
                if value.is_finite() {
                    values.push(value);
                }
                next_sample = next_sample.saturating_add(stride);
            }
            global_index += 1;
        }
    }
    if values.is_empty() {
        return Err("cannot compute automatic window: no finite rescaled voxel values".to_string());
    }
    values.sort_by(f64::total_cmp);
    let low = quantile(&values, 0.02);
    let high = quantile(&values, 0.98);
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
            modality: Some(volume.modality.clone()),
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

fn render_metadata_json(
    plane: Plane,
    index: Option<usize>,
    image: &RenderedImage,
    metadata: &RenderMetadata,
    window_info: &WindowInfo,
    warnings: &[String],
) -> Value {
    let edge_json = |edge: crate::render::EdgeDirection| json!({"direction": edge.direction, "code": edge.code});
    let edges = metadata.screen_edges;
    let mapping = &metadata.image_mapping;
    let size = json!({"width": image.width, "height": image.height});
    let mut mapping_json = json!({
        "pixel_center_convention": "integer (col,row) coordinates are pixel centers; col increases left-to-right, row increases top-to-bottom",
        "width": image.width,
        "height": image.height,
        "mm_per_pixel": metadata.mm_per_pixel,
        "column_axis": voxel_axis_name(mapping.column_axis),
        "row_axis": voxel_axis_name(mapping.row_axis),
        "normal_axis": voxel_axis_name(mapping.normal_axis),
        "column_direction": mapping.column_direction,
        "row_direction": mapping.row_direction,
        "normal_projection": mapping.normal_projection,
        "fixed_normal_voxel_index": mapping.fixed_normal_voxel_index,
        "voxel_affine_exact": mapping.voxel_affine_exact,
        "origin_voxel": mapping.origin_voxel,
        "column_step_voxel": mapping.column_step_voxel,
        "row_step_voxel": mapping.row_step_voxel,
        "origin_axis_mm": mapping.origin_axis_mm,
        "column_step_mm": mapping.column_step_mm,
        "row_step_mm": mapping.row_step_mm,
        "origin_patient_mm": mapping.origin_patient_mm,
        "column_step_patient_mm": mapping.column_step_patient_mm,
        "row_step_patient_mm": mapping.row_step_patient_mm,
        "pixel_axis_spacing_mm": {
            "x": mapping.pixel_axis_spacing_mm[0],
            "y": mapping.pixel_axis_spacing_mm[1]
        },
        "slice_positions_mm": mapping.slice_positions_mm,
        "voxel_formula": "voxel = origin_voxel + col * column_step_voxel + row * row_step_voxel (when voxel_affine_exact is true; for non-uniform slice positions use origin_axis_mm + col*column_step_mm + row*row_step_mm and slice_positions_mm)",
        "patient_formula": "patient_mm = origin_patient_mm + col * column_step_patient_mm + row * row_step_patient_mm"
    });
    if let Some(tilt) = mapping.gantry_tilt_deg {
        mapping_json["gantry_tilt_deg"] = json!(tilt);
        mapping_json["shear_slope_mm_per_mm"] =
            json!(mapping.shear_slope_mm_per_mm.unwrap_or([0.0, 0.0]));
        mapping_json["shear_corrected"] = json!(mapping.shear_corrected);
        mapping_json["slice_drift_mm"] = json!(mapping.slice_drift_mm.as_deref().unwrap_or(&[]));
        mapping_json["slice_origins_mm"] =
            json!(mapping.slice_origins_mm.as_deref().unwrap_or(&[]));
        mapping_json["background_outside_data"] = json!(true);
        if mapping.shear_corrected {
            let formula = "virtual_mm = origin_axis_mm + col * column_step_mm + row * row_step_mm; locate the native slice index k (and interpolation weight) from virtual_mm along the slice axis (volume K) using slice_positions_mm; for each bracketing slice k, acquired_i = (virtual_mm[I] - slice_drift_mm[k][0]) / pixel_axis_spacing_mm.x and acquired_j = (virtual_mm[J] - slice_drift_mm[k][1]) / pixel_axis_spacing_mm.y, then blend acquired samples by the slice weight";
            mapping_json["voxel_formula"] = json!(formula);
            mapping_json["shear_fallback_formula"] = json!(formula);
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
        "screen_edge_codes": {
            "left": edges.left.code,
            "right": edges.right.code,
            "top": edges.top.code,
            "bottom": edges.bottom.code
        },
        "patient_directions": {
            "left": edges.left.direction,
            "right": edges.right.direction,
            "top": edges.top.direction,
            "bottom": edges.bottom.direction
        },
        "warnings": warnings,
        "image_mapping": mapping_json
    });
    if let Some(tilt) = mapping.gantry_tilt_deg {
        metadata_json["gantry_tilt_deg"] = json!(tilt);
        metadata_json["shear_corrected"] = json!(mapping.shear_corrected);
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
    let mut render_mip_props = render_slice_props.clone();
    render_mip_props.remove("index");
    json!([
        {
            "name": LIST_SERIES_TOOL,
            "title": "List DICOM series",
            "description": "List usable series in a directory relative to the server root, including skipped files/series and why they were skipped. Metadata only; never decodes pixel data.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": directory_schema
                }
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
            "description": "Return the rescaled value and patient-space millimetre position of a native voxel (x=column, y=row, z=sorted slice event).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": directory_schema,
                    "series_uid": {"type": "string"},
                    "x": {"type": "integer", "minimum": 0},
                    "y": {"type": "integer", "minimum": 0},
                    "z": {"type": "integer", "minimum": 0}
                },
                "required": ["series_uid", "x", "y", "z"]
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
            "description": "Compute min, max, mean, population standard deviation, count and area in mm2 of a rectangle or circle on a native slice in rescaled units. Rectangle coordinates x,y,width,height are 0-based native pixel indices; circle center_x,center_y are pixel coordinates and radius is in pixels (or use radius_mm for a physical circle while center remains in pixel coordinates).",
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
                    "radius_mm": {"type": "number", "exclusiveMinimum": 0}
                },
                "required": ["series_uid", "slice", "shape"]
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
    cache: HashMap<(PathBuf, String), CachedVolume>,
    max_volume_bytes: usize,
    max_cache_bytes: usize,
    cache_bytes: usize,
    use_counter: u64,
}

struct CachedVolume {
    volume: Volume,
    auto_window: Option<AutoWindow>,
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
        self.volume.modality.trim().eq_ignore_ascii_case("CT")
    }

    fn resolve_window(&mut self, choice: WindowChoice) -> Result<(Window, WindowInfo), String> {
        match choice {
            WindowChoice::Explicit(window) => Ok((
                window,
                WindowInfo {
                    center: window.center,
                    width: window.width,
                    source: "explicit",
                    name: None,
                    modality: None,
                },
            )),
            WindowChoice::Preset(preset) => {
                if !self.is_ct() {
                    return Err(format!(
                        "window preset '{}' is a CT Hounsfield preset and cannot be used for non-CT modality '{}'; omit 'window' for an automatic window or supply an explicit 'C,W' window",
                        preset.name, self.volume.modality
                    ));
                }
                Ok((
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
                    },
                ))
            }
            WindowChoice::ModalityDefault => {
                if self.is_ct() {
                    let preset = find_preset("soft-tissue").expect("soft-tissue preset exists");
                    Ok((
                        Window {
                            center: preset.center,
                            width: preset.width,
                        },
                        WindowInfo {
                            center: preset.center,
                            width: preset.width,
                            source: "modality_default",
                            name: Some(preset.name),
                            modality: Some(self.volume.modality.clone()),
                        },
                    ))
                } else {
                    if self.auto_window.is_none() {
                        let (window, info) = compute_auto_window(&self.volume)?;
                        self.auto_window = Some(AutoWindow { window, info });
                    }
                    let auto = self
                        .auto_window
                        .as_ref()
                        .expect("auto window was just populated");
                    Ok((auto.window, auto.info.clone()))
                }
            }
        }
    }
}

enum ToolCallError {
    InvalidParams(String),
    Operational(String),
}

impl McpServer {
    fn resolve_directory(&self, requested: &str) -> Result<PathBuf, String> {
        if requested.contains('\0') {
            return Err("directory path contains a NUL byte".to_string());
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
                        "absolute paths are not allowed; use a path relative to the server root"
                            .to_string(),
                    );
                }
            }
        }
        let mut current = self.root.clone();
        for part in parts {
            current.push(part);
            let metadata = fs::symlink_metadata(&current).map_err(|_| {
                format!("directory '{requested}' does not exist or is not accessible")
            })?;
            if is_link_like(&metadata) {
                return Err(format!(
                    "directory '{requested}' traverses a symbolic link or reparse point; links are not allowed"
                ));
            }
            if !metadata.is_dir() {
                return Err(format!(
                    "directory '{requested}' is not a directory or does not exist"
                ));
            }
        }
        let metadata = fs::symlink_metadata(&current)
            .map_err(|_| format!("directory '{requested}' does not exist or is not accessible"))?;
        if is_link_like(&metadata) {
            return Err(format!(
                "directory '{requested}' is a symbolic link or reparse point; links are not allowed"
            ));
        }
        if !metadata.is_dir() {
            return Err(format!("directory '{requested}' is not a directory"));
        }
        let canonical = fs::canonicalize(&current)
            .map_err(|_| format!("directory '{requested}' is not accessible"))?;
        if !canonical.starts_with(&self.root) {
            return Err("resolved directory is outside the server root".to_string());
        }
        Ok(canonical)
    }

    fn sanitize_text(&self, text: &str) -> String {
        let root = self.root.to_string_lossy();
        let mut sanitized = text.to_string();
        if !root.is_empty() {
            sanitized = sanitized.replace(root.as_ref(), ".");
            let plain = root.strip_prefix(r"\\?\").unwrap_or(root.as_ref());
            if plain != root.as_ref() {
                sanitized = sanitized.replace(plain, ".");
            }
        }
        sanitized
    }

    fn sanitize_value(&self, value: &mut Value) {
        match value {
            Value::String(text) => {
                let cleaned = self.sanitize_text(text);
                if cleaned != *text {
                    *text = cleaned;
                }
            }
            Value::Array(items) => {
                for item in items {
                    self.sanitize_value(item);
                }
            }
            Value::Object(map) => {
                let is_image_content = map.get("type").and_then(Value::as_str) == Some("image");
                for (key, item) in map.iter_mut() {
                    if is_image_content && key == "data" {
                        continue;
                    }
                    self.sanitize_value(item);
                }
            }
            _ => {}
        }
    }

    fn cached_volume(
        &mut self,
        directory: &str,
        series_uid: &str,
    ) -> Result<&mut CachedVolume, String> {
        let dir = self.resolve_directory(directory)?;
        let fingerprint = directory_fingerprint(&dir)?;
        let key = (dir.clone(), series_uid.to_string());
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
            let mut selected =
                load_selected_series_metadata(&dir, series_uid).map_err(|err| err.to_string())?;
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
            selected
                .load_native_slices(&all_slices)
                .map_err(|err| err.to_string())?;
            self.use_counter = self.use_counter.wrapping_add(1);
            let last_used = self.use_counter;
            self.cache.insert(
                key.clone(),
                CachedVolume {
                    volume: selected.volume,
                    auto_window: None,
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

    fn tool_list_series(&mut self, directory: &str) -> Result<String, String> {
        let dir = self.resolve_directory(directory)?;
        let scan = scan_series_metadata(&dir).map_err(|err| err.to_string())?;
        let series: Vec<_> = scan.volumes.iter().map(Volume::summary).collect();
        let series_value =
            serde_json::to_value(&series).map_err(|err| format!("serialization failed: {err}"))?;
        let skipped_value = serde_json::to_value(&scan.skipped)
            .map_err(|err| format!("serialization failed: {err}"))?;
        let display_directory = if directory.is_empty() { "." } else { directory };
        let mut payload = json!({
            "directory": display_directory,
            "series": series_value,
            "skipped": skipped_value
        });
        self.sanitize_value(&mut payload);
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }

    fn tool_render_slice(&mut self, args: RenderArgs) -> Result<Value, ToolCallError> {
        let cached = self
            .cached_volume(&args.directory, &args.series_uid)
            .map_err(ToolCallError::Operational)?;
        let (window, window_info) = cached
            .resolve_window(args.window)
            .map_err(ToolCallError::InvalidParams)?;
        let index = args.index.expect("slice parser requires index");
        let (image, metadata) =
            render_slice_capped(&cached.volume, args.plane, index, window, args.max_size)
                .map_err(|err| ToolCallError::Operational(err.to_string()))?;
        let metadata = render_metadata_json(
            args.plane,
            Some(index),
            &image,
            &metadata,
            &window_info,
            &cached.volume.warnings,
        );
        tool_image_and_text(&image, &metadata).map_err(ToolCallError::Operational)
    }

    fn tool_render_mip(&mut self, args: RenderArgs) -> Result<Value, ToolCallError> {
        let cached = self
            .cached_volume(&args.directory, &args.series_uid)
            .map_err(ToolCallError::Operational)?;
        let (window, window_info) = cached
            .resolve_window(args.window)
            .map_err(ToolCallError::InvalidParams)?;
        let (image, metadata) =
            render_mip_capped(&cached.volume, args.plane, window, args.max_size)
                .map_err(|err| ToolCallError::Operational(err.to_string()))?;
        let metadata = render_metadata_json(
            args.plane,
            None,
            &image,
            &metadata,
            &window_info,
            &cached.volume.warnings,
        );
        tool_image_and_text(&image, &metadata).map_err(ToolCallError::Operational)
    }

    fn tool_probe(&mut self, args: ProbeArgs) -> Result<String, String> {
        let cached = self.cached_volume(&args.directory, &args.series_uid)?;
        let result = cached
            .volume
            .probe(args.x, args.y, args.z)
            .map_err(|err| err.to_string())?;
        serde_json::to_string(&result).map_err(|err| format!("serialization failed: {err}"))
    }

    fn tool_region_statistics(&mut self, args: RegionArgs) -> Result<String, String> {
        let cached = self.cached_volume(&args.directory, &args.series_uid)?;
        region_statistics_json(&cached.volume, args.slice, &args.shape)
    }

    fn call_tool(&mut self, name: &str, arguments: &Map<String, Value>) -> Result<Value, McpError> {
        match name {
            LIST_SERIES_TOOL | "list-series" | "listSeries" => {
                let directory = parse_list_series_args(arguments)?;
                Ok(match self.tool_list_series(&directory) {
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
            Ok(mut result) => {
                self.sanitize_value(&mut result);
                Some(success_response(id, result))
            }
            Err(err) => Some(error_response(
                id,
                err.code,
                &self.sanitize_text(&err.message),
            )),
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
        cache: HashMap::new(),
        max_volume_bytes,
        max_cache_bytes,
        cache_bytes: 0,
        use_counter: 0,
    };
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

fn parse_list_series_args(args: &Map<String, Value>) -> Result<String, McpError> {
    check_allowed_keys(args, &["directory", "dir", "path"])?;
    parse_common_directory(args)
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

struct RenderArgs {
    directory: String,
    series_uid: String,
    plane: Plane,
    index: Option<usize>,
    window: WindowChoice,
    max_size: usize,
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
    Ok(RenderArgs {
        directory,
        series_uid,
        plane,
        index,
        window,
        max_size,
    })
}

struct ProbeArgs {
    directory: String,
    series_uid: String,
    x: usize,
    y: usize,
    z: usize,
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
        ],
    )?;
    let directory = parse_common_directory(args)?;
    let series_uid = parse_series_uid(args)?;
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
        x,
        y,
        z,
    })
}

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
        ],
    )?;
    let directory = parse_common_directory(args)?;
    let series_uid = parse_series_uid(args)?;
    let slice = integer_arg(args, &["slice", "index", "z"], true)?.expect("slice required");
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
    })
}

fn region_statistics_json(
    volume: &Volume,
    slice: usize,
    shape: &RegionShape,
) -> Result<String, String> {
    let slice_data = volume.data.get(slice).ok_or_else(|| {
        format!(
            "slice {slice} is out of range 0..{} (native slice order)",
            volume.slices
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
    serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
}
