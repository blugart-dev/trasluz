//! Directory loading, series grouping, geometry validation, volume assembly,
//! and voxel probing.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Serialize;
use serde_json::{Value, json};

use crate::dicom::FrameMetadata;
use crate::error::{CHANGED, Error};

use self::geometry::{add_scaled, clean_zero, geometry_error};

mod assemble;
mod candidates;
mod color;
mod copies;
mod directory;
mod folders;
mod geometry;
mod grouping;
mod mixed;
pub(crate) mod philips;
mod selected;
mod source;

pub use assemble::assemble_series;
pub(crate) use assemble::{assemble_volumes_from_images, on_another_scale};
pub(crate) use copies::possible_copies;
pub use directory::{
    group_by_series, load_images_from_dir, load_volume, load_volumes, scan_directory,
};
pub(crate) use directory::{
    scan_selected_everywhere, scan_series_everywhere, scan_series_metadata,
    scan_series_metadata_recursive,
};
pub(crate) use folders::{is_link, is_system_folder};
pub(crate) use geometry::{assign_axes, unit_patient_axis};
pub(crate) use mixed::{is_of_several_people, references_of, tells_of_a_mixture};
pub(crate) use selected::{
    SelectedSeries, load_selected_series_everywhere, load_selected_series_metadata,
    load_selected_series_metadata_private, series_uid_appears_in_other_directory,
};

const ORIENTATION_EPS: f64 = 1e-4;
const DUPLICATE_EPS: f64 = 0.01;
const TILT_EPS: f64 = 1e-3;
const SPACING_REL_TOL: f64 = 1e-3;
const SPACING_ABS_TOL: f64 = 1e-4;
/// Positions are written with few decimals and some scanners jitter by a few
/// hundredths of a millimetre. Gaps this close to a whole number of times the
/// nominal one, as a part of it, are even for any practical use.
pub(crate) const EVEN_SPACING_TOLERANCE: f64 = 0.05;
const TILT_WARNING_DEGREES: f64 = 0.5;
const TILT_WARNING_EPS: f64 = 1e-6;
const TILT_ROUNDING_EPS: f64 = 0.01;
const MAX_DICOM_FILE_BYTES: u64 = 512 * 1024 * 1024;

/// One-to-one assignment of native volume axes (I=columns, J=rows,
/// K=slices) to patient axes (X, Y, Z), plus the maximum axis misalignment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AxisAssignment {
    /// For each volume axis [I, J, K], the assigned patient axis [X=0,Y=1,Z=2].
    pub patient_of_axis: [usize; 3],
    /// For each patient axis [X,Y,Z], the assigned volume axis [I=0,J=1,K=2].
    pub axis_of_patient: [usize; 3],
    /// Maximum angle in degrees between any volume axis and its assigned
    /// patient axis.
    pub max_tilt_deg: f64,
}

/// Summary emitted by `trasluz series`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SeriesSummary {
    pub uid: String,
    pub modality: String,
    pub rows: usize,
    pub cols: usize,
    pub slices: usize,
    pub spacing_mm: [f64; 3],
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub color: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photometric_interpretation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measurable: Option<bool>,
}

/// An unusable file or series skipped while scanning a directory.
///
/// File-level failures carry `file` (the file name inside the scanned
/// directory); series-level failures carry `uid`. `reason` is always present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkippedEntry {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    pub reason: String,
}

impl SkippedEntry {
    pub fn file(file: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            file: Some(file.into()),
            uid: None,
            reason: reason.into(),
        }
    }

    pub fn series(uid: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            file: None,
            uid: Some(uid.into()),
            reason: reason.into(),
        }
    }
}

/// Collapse an internal skip/error message to a fixed, allow-listed category
/// containing no file names, folder names, or file-derived text.
pub(crate) fn safe_skip_reason(reason: &str) -> String {
    let lower = reason.to_ascii_lowercase();
    let fixed = if is_of_several_people(&lower) {
        "the images are of more than one person; not put together as a volume"
    } else if lower.contains(CHANGED) {
        "a file is not the one that was read before: the folder or the disc has changed"
    } else if lower.contains("missing dicm") || lower.contains("not a dicom") {
        "not a DICOM Part 10 file (missing DICM magic at offset 128)"
    } else if lower.contains("too large") || lower.contains("maximum supported file size") {
        "file exceeds the maximum supported size"
    } else if lower.contains("unreadable file") || lower.contains("unusable files") {
        "series contains one or more unusable files; refusing to assemble a possibly partial series"
    } else if lower.contains("could not be read") || lower.contains("i/o error") {
        "file could not be read"
    } else if lower.contains("directory entry was not scanned") {
        "subdirectory was not scanned (flat scan only)"
    } else if lower.contains("symbolic link") || lower.contains("reparse") {
        "symbolic link or reparse point was not traversed"
    } else if lower.contains("not a regular file") {
        "not a regular file"
    } else if lower.contains("samplesperpixel")
        || lower.contains("color")
        || lower.contains("multi-sample")
    {
        "unsupported SamplesPerPixel: color/multi-sample pixel data is not supported"
    } else if lower.contains("photometric")
        || lower.contains("palette")
        || lower.contains("rgb")
        || lower.contains("ybr")
    {
        "unsupported PhotometricInterpretation (only monochrome grayscale is supported)"
    } else if lower.contains("modality lut") {
        "unsupported Modality LUT Sequence"
    } else if lower.contains("memory budget")
        || lower.contains("memory requirement")
        || lower.contains("safety limit")
        || lower.contains("limit of trasluz")
    {
        "image exceeds the configured decode memory or safety limit"
    } else if lower.contains("transfer syntax") {
        "unsupported transfer syntax"
    } else if lower.contains("multi-frame") {
        "unsupported multi-frame object"
    } else if lower.contains("mosaic") {
        "unsupported Siemens mosaic image"
    } else if lower.contains("jpeg-ls") {
        "invalid or unsupported JPEG-LS image data"
    } else if lower.contains("jpeg") {
        "invalid or unsupported JPEG image data"
    } else if lower.contains("rle") {
        "invalid or unsupported RLE image data"
    } else if lower.contains("duplicate") {
        "duplicate slice position; refusing to assemble"
    } else if lower.contains("orientation") {
        "mixed or invalid slice orientation"
    } else if lower.contains("gantry tilt") || lower.contains("shear") || lower.contains("in-plane")
    {
        "irregular in-plane slice offsets do not fit a single gantry tilt shear"
    } else if lower.contains("modality") {
        "inconsistent modality across slices"
    } else if lower.contains("pixelspacing")
        || lower.contains("spacing")
        || lower.contains("positions are degenerate")
    {
        "inconsistent or invalid slice spacing"
    } else if lower.contains("dimensions") || lower.contains("rows") || lower.contains("columns") {
        "inconsistent image dimensions across slices"
    } else if lower.contains("missing pixeldata")
        || lower.contains("not an image")
        || lower.contains("non-image")
    {
        "not a supported grayscale image object"
    } else if lower.contains("unsupported") {
        "unsupported DICOM object or encoding"
    } else {
        "unusable DICOM file or series"
    };
    fixed.to_string()
}

/// Result of scanning a directory for usable series and skipped entries.
#[derive(Debug, Clone)]
pub struct DirectoryScan {
    pub volumes: Vec<Volume>,
    pub skipped: Vec<SkippedEntry>,
    skipped_reasons: BTreeMap<String, Vec<String>>,
}

impl DirectoryScan {
    /// Reason(s) a series UID cannot be selected, if it was skipped at either
    /// file or series level.
    pub fn skipped_reason(&self, uid: &str) -> Option<String> {
        self.skipped_reasons
            .get(uid)
            .map(|reasons| reasons.join("; "))
    }
}

/// Raw samples and rescale parameters for one sorted slice.
#[derive(Debug, Clone)]
pub struct SliceData {
    /// Compact 16-bit raw samples: signed values are stored as two's-complement
    /// `i16` bit patterns and unsigned values as `u16` bit patterns.
    pub raw: Vec<u16>,
    pub signed: bool,
    pub slope: f64,
    pub intercept: f64,
}

impl SliceData {
    #[inline]
    pub(crate) fn raw_value_at(&self, index: usize) -> i32 {
        let bits = self.raw[index];
        if self.signed {
            i32::from(bits as i16)
        } else {
            i32::from(bits)
        }
    }

    /// Decoded raw sample value at a native index, if present.
    pub fn raw_value(&self, index: usize) -> Option<i32> {
        (index < self.raw.len()).then(|| self.raw_value_at(index))
    }
}

/// Linear in-plane drift of slice origins (gantry tilt) that can be corrected
/// by resampling in-plane for non-native planes and MIPs.
#[derive(Debug, Clone)]
pub struct GantryTilt {
    /// Signed tilt angle in degrees (sign follows the dominant in-plane drift
    /// component along row_dir/col_dir; magnitude is `angle_deg`).
    pub signed_angle_deg: f64,
    /// Magnitude of the tilt angle in degrees, `atan(|slope|)`.
    pub angle_deg: f64,
    /// In-plane displacement per millimetre along the slice normal, in
    /// `[row_dir, col_dir]` (native I/J) coordinates.
    pub slope_mm_per_mm: [f64; 2],
    /// Actual per-sorted-slice in-plane drift relative to the first slice,
    /// in `[row_dir, col_dir]` mm.
    pub slice_drift_mm: Vec<[f64; 2]>,
    /// Actual sorted ImagePositionPatient for each slice.
    pub slice_origins_mm: Vec<[f64; 3]>,
}

/// Assembled volume in sorted slice order.
#[derive(Debug, Clone)]
pub struct Volume {
    pub series_uid: String,
    pub modality: String,
    pub monochrome1: bool,
    pub rows: usize,
    pub cols: usize,
    pub slices: usize,
    /// True for color (RGB/YBR/PALETTE COLOR) series.
    pub color: bool,
    /// True when DICOM patient geometry was present for this series.
    pub has_geometry: bool,
    pub photometric_interpretation: Option<String>,
    /// Nominal spacing `[z, y, x]` in millimetres.
    pub spacing_mm: [f64; 3],
    pub warnings: Vec<String>,
    /// Description of what distinguishes this volume when a source series was
    /// split into several selectable volumes.
    pub description: Option<String>,
    pub study_uid: Option<String>,
    pub study_description: Option<String>,
    pub series_description: Option<String>,
    pub body_part: Option<String>,
    pub diffusion_b_value: Option<f64>,
    pub diffusion_gradient_orientation: Option<[f64; 3]>,
    pub source_directory: Option<PathBuf>,
    /// ImagePositionPatient of the first sorted slice.
    pub image_position: [f64; 3],
    pub row_dir: [f64; 3],
    pub col_dir: [f64; 3],
    /// Ordering slice normal (oriented superiorly for axial stacks).
    pub normal: [f64; 3],
    /// Actual slice positions along `normal`, relative to the first slice.
    pub z_positions_mm: Vec<f64>,
    /// Present when the stack has a linear in-plane shear (gantry tilt).
    pub gantry_tilt: Option<GantryTilt>,
    /// Of an MR of Philips with its private scale: for each slice, what a stored
    /// value is multiplied by and what is added then to get the value of the
    /// maker. `None` in a slice that does not say it without a doubt.
    pub(crate) philips: Vec<Option<[f64; 2]>>,
    pub data: Vec<SliceData>,
}

/// Rescaled voxel value and its patient coordinate (LPS, millimetres).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ProbeResult {
    pub value: f64,
    pub patient_mm: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<[u8; 3]>,
}

impl ProbeResult {
    /// What the command and the MCP server say of a pixel in colour. Of one of
    /// greys, nothing: each one says it in its own way.
    pub(crate) fn colour_json(&self, volume: &Volume, [x, y, z]: [usize; 3]) -> Option<Value> {
        let channels = self.channels?;
        let mut payload = json!({
            "value": channels,
            "channels": channels,
            "channel_values": channels,
            "rgb": channels,
            "values": channels,
            "color": true,
            "geometry_available": volume.has_geometry,
            "voxel": {"x": x, "y": y, "z": z},
            "voxel_xyz": [x, y, z],
        });
        if let Some(photometric) = &volume.photometric_interpretation {
            payload["photometric_interpretation"] = json!(photometric);
        }
        if volume.has_geometry {
            payload["patient_mm"] = json!(self.patient_mm);
        }
        Some(payload)
    }
}

#[derive(Debug, Clone)]
struct SliceCandidate {
    image_index: usize,
    frame_index: usize,
    metadata: FrameMetadata,
    rows: usize,
    cols: usize,
    pixel_digest: Option<u128>,
    monochrome1: bool,
    enhanced: bool,
    instance_number: Option<i32>,
}

struct AssembledSeries {
    volume: Volume,
    /// `(image_index, frame_index)` for each ordered native slice.
    slice_sources: Vec<(usize, usize)>,
}

impl Volume {
    pub fn summary(&self) -> SeriesSummary {
        let spacing_mm = if self.color && !self.has_geometry {
            [0.0, 0.0, 0.0]
        } else {
            self.spacing_mm
        };
        SeriesSummary {
            uid: self.series_uid.clone(),
            modality: self.modality.clone(),
            rows: self.rows,
            cols: self.cols,
            slices: self.slices,
            spacing_mm,
            warnings: self.warnings.clone(),
            description: self.description.clone(),
            color: self.color,
            photometric_interpretation: self.photometric_interpretation.clone(),
            measurable: self.color.then_some(false),
        }
    }

    fn validate_voxel(&self, x: usize, y: usize, z: usize) -> Result<(usize, usize), Error> {
        if x >= self.cols || y >= self.rows || z >= self.slices {
            return Err(geometry_error(format!(
                "voxel ({x},{y},{z}) is out of bounds for volume cols={}, rows={}, slices={}",
                self.cols, self.rows, self.slices
            )));
        }
        let index = y
            .checked_mul(self.cols)
            .and_then(|base| base.checked_add(x))
            .ok_or_else(|| geometry_error("voxel index overflow"))?;
        Ok((z, index))
    }

    /// Rescaled value at integer voxel indices (x=column, y=row, z=slice).
    pub fn value_at(&self, x: usize, y: usize, z: usize) -> Result<f64, Error> {
        if self.color {
            return Err(geometry_error(
                "color/colour images do not have a single rescaled scalar value; use channel values",
            ));
        }
        let (z, index) = self.validate_voxel(x, y, z)?;
        let slice = self
            .data
            .get(z)
            .ok_or_else(|| geometry_error("slice index is out of bounds"))?;
        let raw = slice
            .raw_value(index)
            .ok_or_else(|| geometry_error("voxel data is shorter than declared dimensions"))?;
        let value = f64::from(raw) * slice.slope + slice.intercept;
        if !value.is_finite() {
            return Err(geometry_error(
                "rescaled voxel value is not finite; check RescaleSlope/RescaleIntercept",
            ));
        }
        Ok(clean_zero(value))
    }

    /// Patient-space position (LPS, millimetres) of integer voxel indices.
    pub fn patient_mm(&self, x: usize, y: usize, z: usize) -> Result<[f64; 3], Error> {
        if self.color && !self.has_geometry {
            return Err(geometry_error(
                "color/colour series has no DICOM geometry; patient-space coordinates are unavailable and it is not a measurable volume",
            ));
        }
        self.validate_voxel(x, y, z)?;
        if let Some(tilt) = &self.gantry_tilt {
            let dx = self.spacing_mm[2];
            let dy = self.spacing_mm[1];
            let mut point = *tilt
                .slice_origins_mm
                .get(z)
                .ok_or_else(|| geometry_error("slice origin is missing"))?;
            point = add_scaled(point, self.row_dir, x as f64 * dx);
            point = add_scaled(point, self.col_dir, y as f64 * dy);
            return Ok([
                clean_zero(point[0]),
                clean_zero(point[1]),
                clean_zero(point[2]),
            ]);
        }
        let z_position = self
            .z_positions_mm
            .get(z)
            .copied()
            .ok_or_else(|| geometry_error("slice position is missing"))?;
        let dx = self.spacing_mm[2];
        let dy = self.spacing_mm[1];
        let mut point = self.image_position;
        point = add_scaled(point, self.row_dir, x as f64 * dx);
        point = add_scaled(point, self.col_dir, y as f64 * dy);
        point = add_scaled(point, self.normal, z_position);
        Ok([
            clean_zero(point[0]),
            clean_zero(point[1]),
            clean_zero(point[2]),
        ])
    }

    pub fn probe(&self, x: usize, y: usize, z: usize) -> Result<ProbeResult, Error> {
        if self.color {
            let (z_index, index) = self.validate_voxel(x, y, z)?;
            let slice = self
                .data
                .get(z_index)
                .ok_or_else(|| geometry_error("slice index is out of bounds"))?;
            let base = index
                .checked_mul(3)
                .ok_or_else(|| geometry_error("color voxel index overflow"))?;
            let r = slice.raw.get(base).copied().ok_or_else(|| {
                geometry_error("color voxel data is shorter than declared dimensions")
            })?;
            let g = slice.raw.get(base + 1).copied().ok_or_else(|| {
                geometry_error("color voxel data is shorter than declared dimensions")
            })?;
            let b = slice.raw.get(base + 2).copied().ok_or_else(|| {
                geometry_error("color voxel data is shorter than declared dimensions")
            })?;
            let channels = [r.min(255) as u8, g.min(255) as u8, b.min(255) as u8];
            let patient_mm = if self.has_geometry {
                self.patient_mm(x, y, z)?
            } else {
                [0.0, 0.0, 0.0]
            };
            return Ok(ProbeResult {
                value: 0.0,
                patient_mm,
                channels: Some(channels),
            });
        }
        Ok(ProbeResult {
            value: self.value_at(x, y, z)?,
            patient_mm: self.patient_mm(x, y, z)?,
            channels: None,
        })
    }

    /// Rescaled sample at a valid native index; render clamps indices first.
    pub(crate) fn rescaled_at(&self, x: usize, y: usize, z: usize) -> f64 {
        let Some(slice) = self.data.get(z) else {
            return 0.0;
        };
        let Some(index) = y
            .checked_mul(self.cols)
            .and_then(|base| base.checked_add(x))
        else {
            return 0.0;
        };
        let Some(raw) = slice.raw_value(index) else {
            return 0.0;
        };
        clean_zero(f64::from(raw) * slice.slope + slice.intercept)
    }
}
