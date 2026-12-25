//! Read-only Model Context Protocol (MCP) server over newline-delimited
//! JSON-RPC 2.0 on stdio, implemented with `serde_json` only.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;

use crate::render::Window;
use crate::volume::Volume;

mod args;
mod args_line;
mod args_probe;
mod args_render;
mod doctor;
mod geometry;
mod presentation;
mod protocol;
mod server;
mod session;
mod tools;
mod windows;

pub use server::{serve_stdio, serve_stdio_with_limits, serve_stdio_with_limits_and_privacy};

pub(crate) fn privacy_body_part_allowed(value: &str) -> bool {
    presentation::is_allow_listed_body_part(value)
}

pub(crate) fn privacy_valid_uid(value: &str) -> bool {
    presentation::is_valid_dicom_uid(value)
}

pub(crate) fn privacy_valid_modality(value: &str) -> bool {
    presentation::is_valid_modality_code(value)
}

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
const DOCTOR_TOOL: &str = "doctor";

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

enum ToolCallError {
    InvalidParams(String),
    Operational(String),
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

const PARTIAL_FOLDER_WARNING: &str = "series is split across multiple folders: this volume contains only the files in one folder and may be partial";
