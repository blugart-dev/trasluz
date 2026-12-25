//! CPU reslicing, MIP, window/level, and deterministic 8-bit grayscale PNG
//! encoding.
//!
//! Reslicing works along the volume's own orthogonal axes rather than rotating
//! the volume into patient space. Each volume axis is assigned one-to-one to
//! the closest patient axis; `axial`, `coronal`, and `sagittal` select the
//! volume plane closest to that patient plane. Output grids therefore align
//! with native volume axes (possibly flipped/transposed to satisfy the
//! radiological screen convention), so a tilted acquisition does not receive
//! an extra rotation interpolation.

use std::fmt;

use crate::error::Error;
use crate::volume::AxisAssignment;

mod color;
mod geometry;
mod mapping;
mod pipeline;
mod png;
mod sampling;

pub(crate) use geometry::slice_required_native_slices;
pub(crate) use mapping::view_metadata;
pub use pipeline::{render_mip, render_slice};
pub(crate) use pipeline::{render_mip_capped_view, render_slice_capped_view, view_display_values};
pub use png::{encode_png, write_png};

const BASIS_EPS: f64 = 1e-4;
const MAX_IMAGE_DIM: usize = 16_384;
const MAX_IMAGE_PIXELS: usize = 33_554_432;
const PARALLEL_WORK_THRESHOLD: usize = 10_000;

const AXIS_I: usize = 0; // native columns, row_dir
const AXIS_J: usize = 1; // native rows, col_dir
const AXIS_K: usize = 2; // native slices, normal

/// Canonical orthogonal planes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plane {
    Axial,
    Coronal,
    Sagittal,
}

impl Plane {
    pub fn parse(text: &str) -> Result<Self, Error> {
        match text {
            "axial" => Ok(Plane::Axial),
            "coronal" => Ok(Plane::Coronal),
            "sagittal" => Ok(Plane::Sagittal),
            other => Err(Error::Usage(format!(
                "invalid plane '{other}'; expected axial, coronal, or sagittal"
            ))),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Plane::Axial => "axial",
            Plane::Coronal => "coronal",
            Plane::Sagittal => "sagittal",
        }
    }
}

impl fmt::Display for Plane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Window center/width (`C,W`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Window {
    pub center: f64,
    pub width: f64,
}

impl Window {
    pub fn parse(text: &str) -> Result<Self, Error> {
        let mut parts = text.split(',');
        let center_text = parts.next().unwrap_or("");
        let width_text = parts.next().unwrap_or("");
        if parts.next().is_some() || center_text.trim().is_empty() || width_text.trim().is_empty() {
            return Err(Error::Usage(format!(
                "invalid window '{text}'; expected C,W with finite C and W > 0"
            )));
        }
        let center = center_text.trim().parse::<f64>().map_err(|_| {
            Error::Usage(format!(
                "invalid window center '{}'; expected a finite number",
                center_text.trim()
            ))
        })?;
        let width = width_text.trim().parse::<f64>().map_err(|_| {
            Error::Usage(format!(
                "invalid window width '{}'; expected a finite number",
                width_text.trim()
            ))
        })?;
        if !center.is_finite() || !width.is_finite() || width <= 0.0 {
            return Err(Error::Usage(format!(
                "invalid window '{text}'; center must be finite and width must be finite and > 0"
            )));
        }
        Ok(Self { center, width })
    }

    /// Map a rescaled value to an 8-bit display value. Values at or below
    /// `C-W/2` map to 0, values at or above `C+W/2` map to 255; interior values
    /// are linearly scaled and rounded half away from zero.
    pub fn level(&self, value: f64) -> u8 {
        if !self.center.is_finite()
            || !self.width.is_finite()
            || self.width <= 0.0
            || !value.is_finite()
        {
            return 0;
        }
        let low = self.center - self.width * 0.5;
        let high = self.center + self.width * 0.5;
        if value <= low {
            0
        } else if value >= high {
            255
        } else {
            (((value - low) / self.width) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8
        }
    }
}

/// 8-bit grayscale image in row-major order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl RenderedImage {
    pub fn is_color(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.pixels.len() == self.width.saturating_mul(self.height).saturating_mul(3)
    }
}

struct Geometry {
    axes: [[f64; 3]; 3],
    counts: [usize; 3],
    spacing: [f64; 3],
    /// Footprint bounds in millimetres along each native volume axis,
    /// relative to the first voxel center.
    lower: [f64; 3],
    upper: [f64; 3],
    /// Union footprint bounds after accounting for in-plane shear drift.
    virtual_lower: [f64; 3],
    virtual_upper: [f64; 3],
    /// True when bounds and rendering use the shear-corrected virtual grid.
    shear_corrected: bool,
    s: f64,
    assignment: AxisAssignment,
}

#[derive(Debug, Clone, Copy)]
struct PlaneConfig {
    normal_axis: usize,
    h_axis: usize,
    v_axis: usize,
    h_sign: f64,
    v_sign: f64,
    width: usize,
    height: usize,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct EdgeDirection {
    pub direction: &'static str,
    pub code: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ScreenEdges {
    pub left: EdgeDirection,
    pub right: EdgeDirection,
    pub top: EdgeDirection,
    pub bottom: EdgeDirection,
}

#[derive(Debug, Clone)]
pub(crate) struct ImageMapping {
    pub width: usize,
    pub height: usize,
    pub column_axis: usize,
    pub row_axis: usize,
    pub normal_axis: usize,
    pub column_direction: i32,
    pub row_direction: i32,
    pub normal_projection: &'static str,
    pub fixed_normal_voxel_index: Option<usize>,
    pub voxel_affine_exact: bool,
    pub origin_voxel: [f64; 3],
    pub column_step_voxel: [f64; 3],
    pub row_step_voxel: [f64; 3],
    pub origin_axis_mm: [f64; 3],
    pub column_step_mm: [f64; 3],
    pub row_step_mm: [f64; 3],
    pub origin_patient_mm: [f64; 3],
    pub column_step_patient_mm: [f64; 3],
    pub row_step_patient_mm: [f64; 3],
    pub pixel_axis_spacing_mm: [f64; 2],
    pub slice_positions_mm: Vec<f64>,
    pub gantry_tilt_deg: Option<f64>,
    pub shear_slope_mm_per_mm: Option<[f64; 2]>,
    pub shear_corrected: bool,
    pub slice_drift_mm: Option<Vec<[f64; 2]>>,
    pub slice_origins_mm: Option<Vec<[f64; 3]>>,
}

#[derive(Debug, Clone)]
pub(crate) struct RenderMetadata {
    pub mm_per_pixel: f64,
    pub screen_edges: ScreenEdges,
    pub image_mapping: ImageMapping,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct CropRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy)]
struct AxisSample {
    index0: usize,
    index1: usize,
    fraction: f64,
}

fn render_error(message: impl Into<String>) -> Error {
    Error::Render(message.into())
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn direction_sign(value: f64) -> f64 {
    if value >= 0.0 { 1.0 } else { -1.0 }
}

fn validate_window(window: Window) -> Result<(), Error> {
    if !window.center.is_finite() || !window.width.is_finite() || window.width <= 0.0 {
        return Err(render_error(format!(
            "window center must be finite and width must be finite and > 0 (center={}, width={})",
            window.center, window.width
        )));
    }
    Ok(())
}
