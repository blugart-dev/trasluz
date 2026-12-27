use std::collections::HashMap;
use std::fs;
use std::io::{self, BufReader, BufWriter, Write};
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::error::Error;
use crate::privacy::fresh_salt;

use super::args::parse_list_args;
use super::args_line::parse_line_profile_args;
use super::args_probe::{parse_extrema_args, parse_probe_args, parse_region_args};
use super::args_render::parse_render_args;
use super::doctor::parse_doctor_args;
use super::pet::parse_pet_args;
use super::presentation::tools_list;
use super::protocol::{
    LineRead, error_response, negotiate_protocol_version, read_message_line, success_response,
    tool_error, tool_text, write_json_line,
};
use super::{
    DEFAULT_MAX_CACHE_MB, DEFAULT_MAX_VOLUME_MB, DOCTOR_TOOL, LINE_PROFILE_TOOL, LIST_SERIES_TOOL,
    LIST_STUDIES_TOOL, MAX_IMAGE_SIZE, MAX_MESSAGE_BYTES, McpError, McpServer, PET_VOLUME_TOOL,
    PROBE_VOXEL_TOOL, REGION_STATISTICS_TOOL, RENDER_MIP_TOOL, RENDER_SLICE_TOOL, ToolCallError,
    VOLUME_EXTREMA_TOOL,
};

impl McpServer {
    pub(super) fn call_tool(
        &mut self,
        name: &str,
        arguments: &Map<String, Value>,
    ) -> Result<Value, McpError> {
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
            DOCTOR_TOOL | "study-health-check" | "study_health_check" | "check-study"
            | "check_study" | "health-check" | "health_check" => {
                let args = parse_doctor_args(arguments)?;
                Ok(match self.tool_doctor(&args) {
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
            PET_VOLUME_TOOL | "pet-volume" | "petVolume" => {
                let args = parse_pet_args(arguments)?;
                Ok(match self.tool_pet_volume(&args) {
                    Ok(text) => tool_text(text),
                    Err(message) => tool_error(message),
                })
            }
            other => Err(McpError::invalid_params(format!("unknown tool '{other}'"))),
        }
    }

    pub(super) fn handle_request(
        &mut self,
        method: &str,
        params: Option<&Value>,
    ) -> Result<Value, McpError> {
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
                        "name": "trasluz",
                        "title": "Trasluz",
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

    pub(super) fn handle_line(&mut self, line: &[u8]) -> Option<Value> {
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
        salt: fresh_salt(),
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
        meter: None,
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
