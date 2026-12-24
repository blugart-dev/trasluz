//! Directory loading, series grouping, geometry validation, volume assembly,
//! and voxel probing.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use serde::Serialize;

use crate::dicom::{
    DicomImage, DimensionIndexDefinition, FrameMetadata, configured_decode_memory_budget,
    extract_series_uid, pack_raw_sample, parse_dicom, parse_dicom_metadata,
    parse_dicom_selected_frames,
};
use crate::error::Error;

const ORIENTATION_EPS: f64 = 1e-4;
const DUPLICATE_EPS: f64 = 0.01;
const TILT_EPS: f64 = 1e-3;
const SPACING_REL_TOL: f64 = 1e-3;
const SPACING_ABS_TOL: f64 = 1e-4;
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

pub(crate) fn unit_patient_axis(patient_axis: usize) -> [f64; 3] {
    match patient_axis {
        0 => [1.0, 0.0, 0.0],
        1 => [0.0, 1.0, 0.0],
        _ => [0.0, 0.0, 1.0],
    }
}

/// Assign native volume axes to patient axes by maximum total absolute dot
/// product over all six one-to-one permutations. Exact/near ties use the
/// lexicographically first permutation (I->X, J->Y, K->Z before swapped
/// alternatives), which makes the 45-degree boundary deterministic.
pub(crate) fn assign_axes(axes: [[f64; 3]; 3]) -> AxisAssignment {
    const PERMUTATIONS: [[usize; 3]; 6] = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let mut best = PERMUTATIONS[0];
    let mut best_score = f64::NEG_INFINITY;
    for permutation in PERMUTATIONS {
        let score = (0..3)
            .map(|axis| dot(axes[axis], unit_patient_axis(permutation[axis])).abs())
            .sum::<f64>();
        if score > best_score + 1e-12 {
            best_score = score;
            best = permutation;
        }
    }
    let patient_of_axis = best;
    let mut axis_of_patient = [0usize; 3];
    for (axis, &patient) in patient_of_axis.iter().enumerate() {
        axis_of_patient[patient] = axis;
    }
    let max_tilt_deg = (0..3)
        .map(|axis| {
            dot(axes[axis], unit_patient_axis(patient_of_axis[axis]))
                .abs()
                .clamp(0.0, 1.0)
                .acos()
                .to_degrees()
        })
        .fold(0.0_f64, f64::max);
    AxisAssignment {
        patient_of_axis,
        axis_of_patient,
        max_tilt_deg,
    }
}

/// Summary emitted by `voxel series`.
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
    let fixed = if lower.contains("missing dicm") || lower.contains("not a dicom") {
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
        self.raw.get(index).map(|&bits| {
            if self.signed {
                i32::from(bits as i16)
            } else {
                i32::from(bits)
            }
        })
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
    pub data: Vec<SliceData>,
}

/// Rescaled voxel value and its patient coordinate (LPS, millimetres).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ProbeResult {
    pub value: f64,
    pub patient_mm: [f64; 3],
}

fn geometry_error(message: impl Into<String>) -> Error {
    Error::Geometry(message.into())
}

fn clean_zero(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}

fn push_warning_unique(warnings: &mut Vec<String>, warning: String) {
    if !warnings.contains(&warning) {
        warnings.push(warning);
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn scale(a: [f64; 3], factor: f64) -> [f64; 3] {
    [
        clean_zero(a[0] * factor),
        clean_zero(a[1] * factor),
        clean_zero(a[2] * factor),
    ]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add_scaled(origin: [f64; 3], direction: [f64; 3], amount: f64) -> [f64; 3] {
    [
        origin[0] + direction[0] * amount,
        origin[1] + direction[1] * amount,
        origin[2] + direction[2] * amount,
    ]
}

struct Orientation {
    row: [f64; 3],
    col: [f64; 3],
    normal: [f64; 3],
}

fn validated_orientation(iop: &[f64; 6]) -> Result<Orientation, Error> {
    if !iop.iter().all(|v| v.is_finite()) {
        return Err(geometry_error(
            "ImageOrientationPatient contains non-finite values",
        ));
    }
    let row = [iop[0], iop[1], iop[2]];
    let col = [iop[3], iop[4], iop[5]];
    let row_norm = norm(row);
    let col_norm = norm(col);
    if (row_norm - 1.0).abs() > ORIENTATION_EPS || (col_norm - 1.0).abs() > ORIENTATION_EPS {
        return Err(geometry_error(
            "ImageOrientationPatient row and column directions must be unit length",
        ));
    }
    if dot(row, col).abs() > ORIENTATION_EPS {
        return Err(geometry_error(
            "ImageOrientationPatient row and column directions must be orthogonal",
        ));
    }
    let row = scale(row, 1.0 / row_norm);
    let col = scale(col, 1.0 / col_norm);
    let raw_normal = cross(row, col);
    let normal_norm = norm(raw_normal);
    if !normal_norm.is_finite() || normal_norm < 0.5 {
        return Err(geometry_error(
            "ImageOrientationPatient does not define a valid slice normal",
        ));
    }
    let normal = scale(raw_normal, 1.0 / normal_norm);
    Ok(Orientation { row, col, normal })
}

fn spacing_close(a: f64, b: f64) -> bool {
    (a - b).abs() <= SPACING_ABS_TOL + SPACING_REL_TOL * a.abs().max(b.abs())
}

fn is_integer_multiple(gap: f64, nominal: f64) -> bool {
    if !nominal.is_finite() || nominal <= 0.0 || !gap.is_finite() || gap <= 0.0 {
        return false;
    }
    let ratio = gap / nominal;
    let nearest = ratio.round();
    if nearest < 1.0 {
        return false;
    }
    let tolerance = (SPACING_REL_TOL * (nearest * nominal)).max(SPACING_ABS_TOL);
    (gap - nearest * nominal).abs() <= tolerance
}

fn consistent_optional_hint(
    name: &str,
    values: impl IntoIterator<Item = Option<f64>>,
    warnings: &mut Vec<String>,
) -> Result<Option<f64>, Error> {
    let mut value: Option<f64> = None;
    let mut ignored_invalid = false;
    let mut conflict: Option<(f64, f64)> = None;
    for current in values {
        let Some(current) = current else {
            continue;
        };
        if !current.is_finite() || current <= 0.0 {
            ignored_invalid = true;
            continue;
        }
        match value {
            None => value = Some(current),
            Some(previous) if !spacing_close(previous, current) => {
                if conflict.is_none() {
                    conflict = Some((previous, current));
                }
            }
            Some(_) => {}
        }
    }
    if ignored_invalid {
        warnings.push(format!(
            "ignoring non-positive or non-finite {name} hint in one or more slices; using slice positions instead"
        ));
    }
    if let Some((previous, current)) = conflict {
        warnings.push(format!(
            "inconsistent {name} across slices ({previous} vs {current}); ignoring the hint and assembling at true slice positions"
        ));
        return Ok(None);
    }
    Ok(value)
}

fn typical_gap(gaps: &[f64]) -> f64 {
    let mut sorted = gaps.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        (sorted[middle - 1] + sorted[middle]) * 0.5
    } else {
        sorted[middle]
    }
}

impl Volume {
    pub fn summary(&self) -> SeriesSummary {
        SeriesSummary {
            uid: self.series_uid.clone(),
            modality: self.modality.clone(),
            rows: self.rows,
            cols: self.cols,
            slices: self.slices,
            spacing_mm: self.spacing_mm,
            warnings: self.warnings.clone(),
            description: self.description.clone(),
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
        Ok(ProbeResult {
            value: self.value_at(x, y, z)?,
            patient_mm: self.patient_mm(x, y, z)?,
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

/// Assemble one volume from parsed single-frame DICOM images with one shared
/// geometry (classic series or one already-split volume).
fn assemble_series_single(images: &[DicomImage]) -> Result<Volume, Error> {
    let first = images
        .first()
        .ok_or_else(|| geometry_error("cannot assemble an empty series"))?;
    if first.series_uid.is_empty() {
        return Err(geometry_error("SeriesInstanceUID is empty"));
    }
    if first.modality.is_empty() {
        return Err(geometry_error("Modality is empty"));
    }
    let rows = first.rows;
    let cols = first.cols;
    if rows == 0 || cols == 0 {
        return Err(geometry_error("Rows and Columns must be positive"));
    }
    let series_uid = first.series_uid.clone();
    let modality = first.modality.clone();

    let orientation0 = validated_orientation(&first.image_orientation)?;
    let row0 = orientation0.row;
    let col0 = orientation0.col;
    let raw_normal0 = orientation0.normal;
    let initial_assignment = assign_axes([row0, col0, raw_normal0]);
    let slice_patient_axis = initial_assignment.patient_of_axis[2];
    let oriented_normal = if dot(raw_normal0, unit_patient_axis(slice_patient_axis)) < 0.0 {
        scale(raw_normal0, -1.0)
    } else {
        raw_normal0
    };

    let dy = first.pixel_spacing_mm[0];
    let dx = first.pixel_spacing_mm[1];
    if !dy.is_finite() || !dx.is_finite() || dy <= 0.0 || dx <= 0.0 {
        return Err(geometry_error(
            "PixelSpacing must contain two positive finite values",
        ));
    }

    let mut warnings = Vec::new();
    for image in images {
        for warning in &image.warnings {
            push_warning_unique(&mut warnings, warning.clone());
        }
    }
    let monochrome1 = first.monochrome1;
    let lossy_uids: BTreeSet<&'static str> = images
        .iter()
        .filter(|image| image.transfer_syntax.is_lossy())
        .map(|image| image.transfer_syntax.uid())
        .collect();
    let lossy_tagged = images.iter().any(|image| image.lossy_image_compression);
    if !lossy_uids.is_empty() || lossy_tagged {
        let mut reasons = Vec::new();
        for uid in &lossy_uids {
            let description = match *uid {
                "1.2.840.10008.1.2.4.50" => "JPEG Baseline",
                "1.2.840.10008.1.2.4.51" => "JPEG Extended Sequential",
                "1.2.840.10008.1.2.4.81" => "JPEG-LS Near-Lossless",
                _ => "lossy transfer syntax",
            };
            reasons.push(format!("{description} transfer syntax {uid}"));
        }
        if lossy_tagged {
            reasons.push("LossyImageCompression (0028,2110)=01".to_string());
        }
        warnings.push(format!(
            "image data was lossy compressed ({}); reconstructed pixel values are approximate",
            reasons.join(", ")
        ));
    }

    for image in images {
        if image.series_uid != series_uid {
            return Err(geometry_error(format!(
                "SeriesInstanceUID mismatch inside assembly: '{}' vs '{series_uid}'",
                image.series_uid
            )));
        }
        if image.modality != modality {
            return Err(geometry_error(format!(
                "inconsistent Modality across slices in series: '{}' vs '{modality}'",
                image.modality
            )));
        }
        if image.rows != rows || image.cols != cols {
            return Err(geometry_error(format!(
                "inconsistent dimensions in series: {}x{} vs {rows}x{cols} (rows x cols)",
                image.rows, image.cols
            )));
        }
        if image.number_of_frames != 1 || image.frames.len() > 1 {
            return Err(geometry_error(format!(
                "multi-frame DICOM files are not supported for volume assembly (NumberOfFrames={}, decoded frames={})",
                image.number_of_frames,
                image.frames.len()
            )));
        }
        if let Some(frame) = image.frames.first()
            && frame.samples.len() != rows * cols
        {
            return Err(geometry_error(format!(
                "decoded pixel count {} does not match declared dimensions {rows}x{cols}",
                frame.samples.len()
            )));
        }
        if !image.image_position.iter().all(|v| v.is_finite()) {
            return Err(geometry_error(
                "ImagePositionPatient contains non-finite values",
            ));
        }
        let image_dy = image.pixel_spacing_mm[0];
        let image_dx = image.pixel_spacing_mm[1];
        if !spacing_close(image_dy, dy) || !spacing_close(image_dx, dx) {
            return Err(geometry_error(format!(
                "inconsistent PixelSpacing across slices: [{image_dy}, {image_dx}] vs [{dy}, {dx}]"
            )));
        }
        if !image.rescale_slope.is_finite() || !image.rescale_intercept.is_finite() {
            return Err(geometry_error(
                "RescaleSlope and RescaleIntercept must be finite",
            ));
        }
        let orientation = validated_orientation(&image.image_orientation)?;
        let row_matches = (0..3).all(|i| (orientation.row[i] - row0[i]).abs() <= ORIENTATION_EPS);
        let col_matches = (0..3).all(|i| (orientation.col[i] - col0[i]).abs() <= ORIENTATION_EPS);
        if !row_matches || !col_matches {
            return Err(geometry_error(
                "mixed orientations across slices in series (inconsistent ImageOrientationPatient)",
            ));
        }
        if image.monochrome1 != monochrome1 {
            return Err(geometry_error(
                "inconsistent PhotometricInterpretation across slices in series (mixed MONOCHROME1/MONOCHROME2)",
            ));
        }
    }

    let spacing_hint = consistent_optional_hint(
        "SpacingBetweenSlices",
        images.iter().map(|image| image.spacing_between_slices_mm),
        &mut warnings,
    )?;
    let thickness_hint = consistent_optional_hint(
        "SliceThickness",
        images.iter().map(|image| image.slice_thickness_mm),
        &mut warnings,
    )?;

    let projections: Vec<f64> = images
        .iter()
        .map(|image| dot(image.image_position, oriented_normal))
        .collect();
    if projections.iter().any(|v| !v.is_finite()) {
        return Err(geometry_error("slice projections are not finite"));
    }
    let mut order: Vec<usize> = (0..images.len()).collect();
    order.sort_by(|&a, &b| projections[a].total_cmp(&projections[b]));

    for pair in order.windows(2) {
        let delta = projections[pair[1]] - projections[pair[0]];
        if delta < DUPLICATE_EPS {
            return Err(geometry_error(format!(
                "duplicate slice at position {:.4} mm along the slice normal (separation {:.6} mm); refusing to assemble",
                projections[pair[1]], delta
            )));
        }
    }

    let first_index = order[0];
    let origin = images[first_index].image_position;
    let first_projection = projections[first_index];
    let mut z_positions_mm = Vec::with_capacity(order.len());
    let mut slice_drift_mm = Vec::with_capacity(order.len());
    let mut slice_origins_mm = Vec::with_capacity(order.len());
    let tilt_tolerance = TILT_EPS.max(0.03 * dx.min(dy)).max(TILT_ROUNDING_EPS);
    let mut max_drift = 0.0_f64;
    for &index in &order {
        let difference = sub(images[index].image_position, origin);
        let drift_row = dot(difference, row0);
        let drift_col = dot(difference, col0);
        max_drift = max_drift.max(drift_row.hypot(drift_col));
        let z = projections[index] - first_projection;
        z_positions_mm.push(if z == 0.0 { 0.0 } else { z });
        slice_drift_mm.push([drift_row, drift_col]);
        slice_origins_mm.push(images[index].image_position);
    }

    let gantry_tilt = if max_drift > tilt_tolerance {
        let denominator: f64 = z_positions_mm.iter().map(|z| z * z).sum();
        if !denominator.is_finite() || denominator <= 0.0 {
            return Err(geometry_error(
                "gantry tilt shear cannot be fitted because slice positions are degenerate",
            ));
        }
        let slope_row: f64 = z_positions_mm
            .iter()
            .zip(&slice_drift_mm)
            .map(|(z, drift)| z * drift[0])
            .sum::<f64>()
            / denominator;
        let slope_col: f64 = z_positions_mm
            .iter()
            .zip(&slice_drift_mm)
            .map(|(z, drift)| z * drift[1])
            .sum::<f64>()
            / denominator;
        if !slope_row.is_finite() || !slope_col.is_finite() {
            return Err(geometry_error(
                "gantry tilt shear fit produced non-finite slope; refusing to assemble",
            ));
        }
        let mut max_residual = 0.0_f64;
        let mut worst_z = 0.0_f64;
        for (z, drift) in z_positions_mm.iter().zip(&slice_drift_mm) {
            let residual = (drift[0] - slope_row * z).hypot(drift[1] - slope_col * z);
            if residual > max_residual {
                max_residual = residual;
                worst_z = *z;
            }
        }
        if max_residual > tilt_tolerance {
            return Err(geometry_error(format!(
                "irregular in-plane slice offsets do not fit a single gantry tilt shear: slice at {:.3} mm along normal has {:.4} mm residual in-plane offset; refusing to assemble",
                worst_z, max_residual
            )));
        }
        let angle_deg = slope_row.hypot(slope_col).atan().to_degrees();
        let signed_angle_deg = if slope_row.abs() >= slope_col.abs() {
            if slope_row >= 0.0 {
                angle_deg
            } else {
                -angle_deg
            }
        } else if slope_col >= 0.0 {
            angle_deg
        } else {
            -angle_deg
        };
        Some(GantryTilt {
            signed_angle_deg,
            angle_deg,
            slope_mm_per_mm: [slope_row, slope_col],
            slice_drift_mm,
            slice_origins_mm,
        })
    } else {
        None
    };

    let gaps: Vec<f64> = z_positions_mm
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .collect();
    let nominal_z = match spacing_hint {
        Some(hint) if gaps.is_empty() || gaps.iter().all(|&gap| is_integer_multiple(gap, hint)) => {
            hint
        }
        _ if !gaps.is_empty() => typical_gap(&gaps),
        _ => thickness_hint.unwrap_or(1.0),
    };

    let mut missing_gaps: Vec<(u64, f64, f64, f64)> = Vec::new();
    let mut nonuniform_gaps: Vec<(f64, f64, f64)> = Vec::new();
    for (i, &gap) in gaps.iter().enumerate() {
        let ratio = gap / nominal_z;
        let nearest = ratio.round();
        let residual = (gap - nearest * nominal_z).abs();
        let tolerance = (SPACING_REL_TOL * (nearest * nominal_z).abs()).max(SPACING_ABS_TOL);
        if nearest >= 1.0 && residual <= tolerance {
            if nearest >= 2.0 {
                let missing = (nearest - 1.0).round() as u64;
                missing_gaps.push((missing, z_positions_mm[i], z_positions_mm[i + 1], gap));
            }
        } else {
            nonuniform_gaps.push((z_positions_mm[i], z_positions_mm[i + 1], gap));
        }
    }
    if missing_gaps.len() == 1 {
        let (missing, z0, z1, gap) = missing_gaps[0];
        warnings.push(format!(
            "missing {missing} slice{} between z={z0:.3} mm and z={z1:.3} mm (gap {gap:.3} mm, expected {nominal_z:.3} mm)",
            if missing == 1 { "" } else { "s" }
        ));
    } else if !missing_gaps.is_empty() {
        let total_missing: u64 = missing_gaps.iter().map(|entry| entry.0).sum();
        let z_start = missing_gaps
            .iter()
            .map(|entry| entry.1)
            .fold(f64::INFINITY, f64::min);
        let z_end = missing_gaps
            .iter()
            .map(|entry| entry.2)
            .fold(f64::NEG_INFINITY, f64::max);
        warnings.push(format!(
            "missing {total_missing} slice{} across {} gap(s) between z={z_start:.3} mm and z={z_end:.3} mm (expected nominal {nominal_z:.3} mm)",
            if total_missing == 1 { "" } else { "s" },
            missing_gaps.len()
        ));
    }
    if nonuniform_gaps.len() == 1 {
        let (z0, z1, gap) = nonuniform_gaps[0];
        warnings.push(format!(
            "non-uniform slice spacing between z={z0:.3} mm and z={z1:.3} mm (gap {gap:.3} mm, expected {nominal_z:.3} mm)"
        ));
    } else if !nonuniform_gaps.is_empty() {
        let min_gap = nonuniform_gaps
            .iter()
            .map(|entry| entry.2)
            .fold(f64::INFINITY, f64::min);
        let max_gap = nonuniform_gaps
            .iter()
            .map(|entry| entry.2)
            .fold(f64::NEG_INFINITY, f64::max);
        warnings.push(format!(
            "non-uniform slice spacing in {} of {} gap(s) (gaps {min_gap:.3} to {max_gap:.3} mm, expected nominal {nominal_z:.3} mm)",
            nonuniform_gaps.len(),
            gaps.len()
        ));
    }

    let final_assignment = assign_axes([row0, col0, oriented_normal]);
    if final_assignment.max_tilt_deg > TILT_WARNING_DEGREES + TILT_WARNING_EPS {
        warnings.push(format!(
            "volume is tilted {:.3} degrees from the patient axes (maximum axis deviation exceeds the 0.5 degree threshold)",
            final_assignment.max_tilt_deg
        ));
    }
    if let Some(tilt) = &gantry_tilt {
        warnings.push(format!(
            "gantry tilt {:.3} degrees (magnitude {:.3} degrees): slice origins drift in-plane at {:.3} mm per mm along the slice normal; axial slices remain acquired pixels, coronal/sagittal/MIP views are shear-corrected by in-plane interpolation",
            tilt.signed_angle_deg,
            tilt.angle_deg,
            tilt.slope_mm_per_mm[0].hypot(tilt.slope_mm_per_mm[1])
        ));
    }

    let data: Vec<SliceData> = order
        .iter()
        .map(|&index| {
            let image = &images[index];
            let signed = image.pixel_representation == 1;
            SliceData {
                raw: image
                    .frames
                    .first()
                    .map(|frame| {
                        frame
                            .samples
                            .iter()
                            .map(|&value| pack_raw_sample(value, signed))
                            .collect()
                    })
                    .unwrap_or_default(),
                signed,
                slope: image.rescale_slope,
                intercept: image.rescale_intercept,
            }
        })
        .collect();

    Ok(Volume {
        series_uid,
        modality,
        monochrome1,
        rows,
        cols,
        slices: order.len(),
        spacing_mm: [nominal_z, dy, dx],
        warnings,
        description: None,
        study_uid: first.study_uid.clone(),
        study_description: first.study_description.clone(),
        series_description: first.series_description.clone(),
        body_part: first.body_part.clone(),
        diffusion_b_value: first
            .frame_metadata
            .first()
            .and_then(|metadata| metadata.diffusion_b_value),
        diffusion_gradient_orientation: first
            .frame_metadata
            .first()
            .and_then(|metadata| metadata.diffusion_gradient_orientation),
        source_directory: None,
        image_position: origin,
        row_dir: row0,
        col_dir: col0,
        normal: oriented_normal,
        z_positions_mm,
        gantry_tilt,
        data,
    })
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

fn fallback_metadata(image: &DicomImage) -> FrameMetadata {
    FrameMetadata {
        image_position: image.image_position,
        image_orientation: image.image_orientation,
        pixel_spacing_mm: image.pixel_spacing_mm,
        slice_thickness_mm: image.slice_thickness_mm,
        spacing_between_slices_mm: image.spacing_between_slices_mm,
        rescale_slope: image.rescale_slope,
        rescale_intercept: image.rescale_intercept,
        window_center: image.window_center,
        window_width: image.window_width,
        dimension_index_values: Vec::new(),
        stack_id: None,
        in_stack_position: None,
        temporal_position_index: None,
        temporal_position_identifier: None,
        acquisition_number: None,
        acquisition_time: None,
        content_time: None,
        effective_echo_time: None,
        echo_time: None,
        echo_numbers: None,
        inversion_time: None,
        diffusion_b_value: None,
        diffusion_gradient_orientation: None,
        frame_reference_time: None,
        trigger_time: None,
        cardiac_cycle_position: None,
        frame_type: Arc::from(Vec::<String>::new()),
        image_type: Arc::from(Vec::<String>::new()),
    }
}

fn expand_candidates(images: &[DicomImage]) -> Result<Vec<SliceCandidate>, Error> {
    let mut candidates = Vec::new();
    for (image_index, image) in images.iter().enumerate() {
        let monochrome1 = image.monochrome1;
        if image.enhanced_multiframe {
            if image.frame_metadata.len() != image.number_of_frames {
                return Err(geometry_error(format!(
                    "enhanced multi-frame image frame metadata count {} does not match NumberOfFrames={}",
                    image.frame_metadata.len(),
                    image.number_of_frames
                )));
            }
            if !image.frames.is_empty() && image.frames.len() != image.number_of_frames {
                return Err(geometry_error(format!(
                    "decoded frame count {} does not match NumberOfFrames={}",
                    image.frames.len(),
                    image.number_of_frames
                )));
            }
            for (frame_index, metadata) in image.frame_metadata.iter().enumerate() {
                candidates.push(SliceCandidate {
                    image_index,
                    frame_index,
                    metadata: metadata.clone(),
                    rows: image.rows,
                    cols: image.cols,
                    pixel_digest: image.pixel_digests.get(frame_index).copied().flatten(),
                    monochrome1,
                    enhanced: true,
                    instance_number: image.instance_number,
                });
            }
        } else {
            if image.number_of_frames != 1 || image.frames.len() > 1 {
                return Err(geometry_error(format!(
                    "multi-frame DICOM files are not supported for volume assembly (NumberOfFrames={}, decoded frames={})",
                    image.number_of_frames,
                    image.frames.len()
                )));
            }
            let metadata = image
                .frame_metadata
                .first()
                .cloned()
                .unwrap_or_else(|| fallback_metadata(image));
            candidates.push(SliceCandidate {
                image_index,
                frame_index: 0,
                metadata,
                rows: image.rows,
                cols: image.cols,
                pixel_digest: image.pixel_digests.first().copied().flatten(),
                monochrome1,
                enhanced: false,
                instance_number: image.instance_number,
            });
        }
    }
    Ok(candidates)
}

fn candidate_image(source: &DicomImage, candidate: &SliceCandidate) -> DicomImage {
    let frames = source
        .frames
        .get(candidate.frame_index)
        .cloned()
        .map(|frame| vec![frame])
        .unwrap_or_default();
    DicomImage {
        transfer_syntax: source.transfer_syntax,
        series_uid: source.series_uid.clone(),
        modality: source.modality.clone(),
        rows: source.rows,
        cols: source.cols,
        samples_per_pixel: source.samples_per_pixel,
        bits_allocated: source.bits_allocated,
        bits_stored: source.bits_stored,
        high_bit: source.high_bit,
        pixel_representation: source.pixel_representation,
        number_of_frames: 1,
        pixel_spacing_mm: candidate.metadata.pixel_spacing_mm,
        image_position: candidate.metadata.image_position,
        image_orientation: candidate.metadata.image_orientation,
        rescale_slope: candidate.metadata.rescale_slope,
        rescale_intercept: candidate.metadata.rescale_intercept,
        spacing_between_slices_mm: candidate.metadata.spacing_between_slices_mm,
        slice_thickness_mm: candidate.metadata.slice_thickness_mm,
        instance_number: source.instance_number,
        monochrome1: candidate.monochrome1,
        lossy_image_compression: source.lossy_image_compression,
        window_center: candidate.metadata.window_center,
        window_width: candidate.metadata.window_width,
        frame_metadata: Vec::new(),
        dimension_indices: Vec::new(),
        enhanced_multiframe: false,
        series_description: source.series_description.clone(),
        study_uid: source.study_uid.clone(),
        study_description: source.study_description.clone(),
        body_part: source.body_part.clone(),
        warnings: source.warnings.clone(),
        pixel_digests: vec![
            source
                .pixel_digests
                .get(candidate.frame_index)
                .copied()
                .flatten(),
        ],
        frames,
    }
}

fn dimension_is_spatial(definition: &DimensionIndexDefinition) -> bool {
    let slice_label = definition
        .label
        .as_deref()
        .is_some_and(|label| label.to_ascii_lowercase().contains("slice"));
    let slice_pointer = matches!(
        definition.dimension_index_pointer,
        Some((0x0020, 0x9057)) | Some((0x0020, 0x0013))
    );
    slice_label || slice_pointer
}

fn format_f64(value: f64) -> String {
    if value == 0.0 {
        "0".to_string()
    } else {
        format!("{value}")
    }
}

fn format_orientation(orientation: [f64; 6]) -> String {
    orientation
        .iter()
        .map(|&value| format_f64(value))
        .collect::<Vec<_>>()
        .join(",")
}

type FeatureMap = BTreeMap<String, Arc<str>>;

fn arc_text(value: impl Into<String>) -> Arc<str> {
    Arc::from(value.into())
}

fn candidate_features(candidate: &SliceCandidate, images: &[DicomImage]) -> FeatureMap {
    let metadata = &candidate.metadata;
    let mut features = BTreeMap::new();
    features.insert(
        "orientation".to_string(),
        arc_text(format_orientation(metadata.image_orientation)),
    );
    features.insert(
        "dimensions".to_string(),
        arc_text(format!("{}x{}", candidate.rows, candidate.cols)),
    );
    if let Some(value) = metadata.effective_echo_time {
        features.insert(
            "effective_echo_time".to_string(),
            arc_text(format_f64(value)),
        );
    }
    if let Some(value) = metadata.echo_time {
        features.insert("echo".to_string(), arc_text(format_f64(value)));
    }
    if let Some(value) = &metadata.echo_numbers {
        features.insert("echo_numbers".to_string(), value.clone());
    }
    if let Some(value) = metadata.inversion_time {
        features.insert("inversion_time".to_string(), arc_text(format_f64(value)));
    }
    if let Some(value) = metadata.diffusion_b_value {
        features.insert("diffusion_b_value".to_string(), arc_text(format_f64(value)));
    }
    if let Some(value) = metadata.diffusion_gradient_orientation {
        features.insert(
            "diffusion_gradient_orientation".to_string(),
            arc_text(
                value
                    .iter()
                    .map(|&component| format_f64(component))
                    .collect::<Vec<_>>()
                    .join(","),
            ),
        );
    }
    if let Some(value) = &metadata.acquisition_number {
        features.insert("acquisition_number".to_string(), value.clone());
    }
    if let Some(value) = &metadata.temporal_position_identifier {
        features.insert("temporal_position_identifier".to_string(), value.clone());
    }
    if let Some(value) = metadata.temporal_position_index {
        features.insert(
            "temporal_position_index".to_string(),
            arc_text(value.to_string()),
        );
    }
    if let Some(value) = metadata.trigger_time {
        features.insert("trigger_time".to_string(), arc_text(format_f64(value)));
    }
    if let Some(value) = &metadata.cardiac_cycle_position {
        features.insert("cardiac_cycle_position".to_string(), value.clone());
    }
    if let Some(value) = metadata.frame_reference_time {
        features.insert(
            "frame_reference_time".to_string(),
            arc_text(format_f64(value)),
        );
    }
    if !metadata.frame_type.is_empty() {
        features.insert(
            "frame_type".to_string(),
            arc_text(metadata.frame_type.join("/")),
        );
    }
    if !metadata.image_type.is_empty() {
        features.insert(
            "image_type".to_string(),
            arc_text(metadata.image_type.join("/")),
        );
    }
    if let Some(value) = &metadata.stack_id {
        features.insert("stack_id".to_string(), value.clone());
    }
    let definitions = &images[candidate.image_index].dimension_indices;
    for (dimension_index, definition) in definitions.iter().enumerate() {
        if dimension_is_spatial(definition) {
            continue;
        }
        let Some(&value) = metadata.dimension_index_values.get(dimension_index) else {
            continue;
        };
        let label = definition.label.clone().unwrap_or_else(|| {
            definition
                .dimension_index_pointer
                .map(|(group, element)| format!("{group:04X}{element:04X}"))
                .unwrap_or_else(|| format!("index_{dimension_index}"))
        });
        features.insert(format!("dimension_{label}"), arc_text(value.to_string()));
    }
    features
}

fn attribute_priority(label: &str) -> u32 {
    const PREFERRED: &[&str] = &[
        "orientation",
        "dimensions",
        "effective_echo_time",
        "echo",
        "diffusion_b_value",
        "diffusion_gradient_orientation",
        "inversion_time",
        "acquisition_number",
        "temporal_position_identifier",
        "temporal_position_index",
        "trigger_time",
        "cardiac_cycle_position",
        "frame_reference_time",
        "frame_type",
        "image_type",
        "echo_numbers",
        "stack_id",
    ];
    if let Some(index) = PREFERRED.iter().position(|&name| name == label) {
        return index as u32;
    }
    if label.starts_with("dimension_") {
        return (PREFERRED.len() as u32) + 1;
    }
    (PREFERRED.len() as u32) + 2
}

fn group_is_valid_volume(candidates: &[SliceCandidate], indices: &[usize]) -> bool {
    let Some(&first_index) = indices.first() else {
        return false;
    };
    let Ok(orientation0) =
        validated_orientation(&candidates[first_index].metadata.image_orientation)
    else {
        return false;
    };
    let first_rows = candidates[first_index].rows;
    let first_cols = candidates[first_index].cols;
    let mut projections = Vec::with_capacity(indices.len());
    for &index in indices {
        if candidates[index].rows != first_rows || candidates[index].cols != first_cols {
            return false;
        }
        let metadata = &candidates[index].metadata;
        let Ok(orientation) = validated_orientation(&metadata.image_orientation) else {
            return false;
        };
        if (0..3).any(|axis| {
            (orientation.row[axis] - orientation0.row[axis]).abs() > ORIENTATION_EPS
                || (orientation.col[axis] - orientation0.col[axis]).abs() > ORIENTATION_EPS
        }) {
            return false;
        }
        if !metadata
            .image_position
            .iter()
            .all(|value| value.is_finite())
        {
            return false;
        }
        projections.push(dot(metadata.image_position, orientation0.normal));
    }
    projections.sort_by(f64::total_cmp);
    projections
        .windows(2)
        .all(|pair| pair[1] - pair[0] >= DUPLICATE_EPS)
}

fn exact_duplicate_equal(
    left: &SliceCandidate,
    right: &SliceCandidate,
    images: &[DicomImage],
) -> bool {
    let Some(left_digest) = left.pixel_digest else {
        return false;
    };
    if right.pixel_digest != Some(left_digest) {
        return false;
    }
    if left.rows != right.rows || left.cols != right.cols || left.monochrome1 != right.monochrome1 {
        return false;
    }
    if left.instance_number != right.instance_number {
        return false;
    }
    if images[left.image_index].modality != images[right.image_index].modality {
        return false;
    }
    let lm = &left.metadata;
    let rm = &right.metadata;
    if !spacing_close(lm.pixel_spacing_mm[0], rm.pixel_spacing_mm[0])
        || !spacing_close(lm.pixel_spacing_mm[1], rm.pixel_spacing_mm[1])
        || lm.rescale_slope != rm.rescale_slope
        || lm.rescale_intercept != rm.rescale_intercept
    {
        return false;
    }
    let (Ok(lo), Ok(ro)) = (
        validated_orientation(&lm.image_orientation),
        validated_orientation(&rm.image_orientation),
    ) else {
        return false;
    };
    if (0..3).any(|axis| {
        (lo.row[axis] - ro.row[axis]).abs() > ORIENTATION_EPS
            || (lo.col[axis] - ro.col[axis]).abs() > ORIENTATION_EPS
    }) {
        return false;
    }
    if (0..3).any(|axis| {
        !lm.image_position[axis].is_finite()
            || !rm.image_position[axis].is_finite()
            || (lm.image_position[axis] - rm.image_position[axis]).abs() > DUPLICATE_EPS
    }) {
        return false;
    }
    if lm.acquisition_time != rm.acquisition_time || lm.content_time != rm.content_time {
        return false;
    }
    let mut left_features = candidate_features(left, images);
    let mut right_features = candidate_features(right, images);
    // The digest already incorporates dimensions; keep identity features out of
    // the comparison so they cannot mask a real difference.
    left_features.remove("dimensions");
    right_features.remove("dimensions");
    left_features == right_features
}

fn prune_exact_duplicates(
    candidates: Vec<SliceCandidate>,
    images: &[DicomImage],
) -> (Vec<SliceCandidate>, Vec<String>) {
    if candidates.len() < 2 {
        return (candidates, Vec::new());
    }
    type BucketKey = (usize, usize, String, [u64; 6], bool);
    let mut buckets: HashMap<BucketKey, Vec<usize>> = HashMap::new();
    for (index, candidate) in candidates.iter().enumerate() {
        let metadata = &candidate.metadata;
        let key = (
            candidate.rows,
            candidate.cols,
            images[candidate.image_index].modality.clone(),
            [
                metadata.image_orientation[0].to_bits(),
                metadata.image_orientation[1].to_bits(),
                metadata.image_orientation[2].to_bits(),
                metadata.image_orientation[3].to_bits(),
                metadata.image_orientation[4].to_bits(),
                metadata.image_orientation[5].to_bits(),
            ],
            candidate.monochrome1,
        );
        buckets.entry(key).or_default().push(index);
    }
    let mut removed = BTreeSet::new();
    let mut warnings = Vec::new();
    for indices in buckets.values() {
        let Some(&first_index) = indices.first() else {
            continue;
        };
        let Ok(orientation) =
            validated_orientation(&candidates[first_index].metadata.image_orientation)
        else {
            continue;
        };
        let mut sorted: Vec<(f64, usize)> = indices
            .iter()
            .map(|&index| {
                (
                    dot(
                        candidates[index].metadata.image_position,
                        orientation.normal,
                    ),
                    index,
                )
            })
            .collect();
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let mut start = 0usize;
        while start < sorted.len() {
            let cluster_start = sorted[start].0;
            let mut end = start + 1;
            while end < sorted.len() && (sorted[end].0 - cluster_start).abs() < DUPLICATE_EPS {
                end += 1;
            }
            if end - start > 1 {
                let mut cluster: Vec<usize> =
                    sorted[start..end].iter().map(|&(_, index)| index).collect();
                cluster.sort_unstable();
                let mut digest_buckets: HashMap<u128, Vec<usize>> = HashMap::new();
                for index in cluster {
                    let Some(digest) = candidates[index].pixel_digest else {
                        continue;
                    };
                    let bucket = digest_buckets.entry(digest).or_default();
                    let duplicate = bucket.iter().copied().any(|other| {
                        exact_duplicate_equal(&candidates[other], &candidates[index], images)
                    });
                    if duplicate {
                        removed.insert(index);
                        let position = dot(
                            candidates[index].metadata.image_position,
                            orientation.normal,
                        );
                        let message = format!(
                            "dropped duplicate slice at position {position:.4} mm (identical pixels and position); kept one copy"
                        );
                        if !warnings.contains(&message) {
                            warnings.push(message);
                        }
                    } else {
                        bucket.push(index);
                    }
                }
            }
            start = end;
        }
    }
    if removed.is_empty() {
        return (candidates, warnings);
    }
    let filtered = candidates
        .into_iter()
        .enumerate()
        .filter_map(|(index, candidate)| (!removed.contains(&index)).then_some(candidate))
        .collect();
    (filtered, warnings)
}

struct SplitPlan {
    partitions: Vec<Vec<usize>>,
    labels: BTreeSet<String>,
    group_features: Vec<FeatureMap>,
}

fn mix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn value_hash(label_index: usize, value_id: u32) -> (u64, u64) {
    let base = ((label_index as u64) << 32) ^ u64::from(value_id);
    (
        mix64(base ^ 0x243f_6a88_85a3_08d3),
        mix64(base ^ 0x1319_8a2e_0370_7344),
    )
}

fn feature_columns(
    features: &[FeatureMap],
    labels: &BTreeSet<String>,
) -> (Vec<String>, Vec<Vec<u32>>) {
    let label_names: Vec<String> = labels.iter().cloned().collect();
    let mut columns = Vec::with_capacity(label_names.len());
    for label in &label_names {
        let mut value_ids: BTreeMap<Option<&str>, u32> = BTreeMap::new();
        let mut column = Vec::with_capacity(features.len());
        for feature in features {
            let value = feature.get(label).map(Arc::as_ref);
            let next_id = value_ids.len() as u32;
            let id = *value_ids.entry(value).or_insert(next_id);
            column.push(id);
        }
        columns.push(column);
    }
    (label_names, columns)
}

fn partition_exact_ids(
    ids: &[Vec<u32>],
    selected: &[usize],
    candidate_count: usize,
) -> Vec<Vec<usize>> {
    let mut group_indices: HashMap<Vec<u32>, usize> = HashMap::with_capacity(candidate_count);
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (candidate, key) in (0..candidate_count).map(|candidate| {
        let key: Vec<u32> = selected
            .iter()
            .map(|&label| ids[label][candidate])
            .collect();
        (candidate, key)
    }) {
        if let Some(&group) = group_indices.get(&key) {
            groups[group].push(candidate);
        } else {
            let group = groups.len();
            group_indices.insert(key, group);
            groups.push(vec![candidate]);
        }
    }
    groups
}

fn ids_equal_excluding(
    ids: &[Vec<u32>],
    selected: &[usize],
    excluded: usize,
    left: usize,
    right: usize,
) -> bool {
    selected
        .iter()
        .filter(|&&label| label != excluded)
        .all(|&label| ids[label][left] == ids[label][right])
}

fn partition_without_label(
    ids: &[Vec<u32>],
    hashes1: &[Vec<u64>],
    hashes2: &[Vec<u64>],
    selected: &[usize],
    excluded: usize,
    base_signatures: &[(u64, u64)],
) -> Vec<Vec<usize>> {
    let mut buckets: HashMap<(u64, u64), Vec<usize>> =
        HashMap::with_capacity(base_signatures.len());
    let mut reps: Vec<usize> = Vec::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for candidate in 0..base_signatures.len() {
        let signature = (
            base_signatures[candidate]
                .0
                .wrapping_sub(hashes1[excluded][candidate]),
            base_signatures[candidate]
                .1
                .wrapping_sub(hashes2[excluded][candidate]),
        );
        let entry = buckets.entry(signature).or_default();
        let mut found = None;
        for &group in entry.iter() {
            let rep = reps[group];
            if ids_equal_excluding(ids, selected, excluded, rep, candidate) {
                found = Some(group);
                break;
            }
        }
        match found {
            Some(group) => groups[group].push(candidate),
            None => {
                let group = groups.len();
                entry.push(group);
                reps.push(candidate);
                groups.push(vec![candidate]);
            }
        }
    }
    groups
}

fn choose_split_partition(
    candidates: &[SliceCandidate],
    features: &[FeatureMap],
) -> Option<SplitPlan> {
    let all_labels: BTreeSet<String> = features
        .iter()
        .flat_map(|feature| feature.keys().cloned())
        .collect();
    let mut labels = BTreeSet::new();
    for label in all_labels {
        let mut values = BTreeSet::new();
        for feature in features {
            values.insert(feature.get(&label).cloned());
        }
        if values.len() > 1 {
            labels.insert(label);
        }
    }
    if labels.is_empty() {
        return None;
    }
    let (label_names, ids) = feature_columns(features, &labels);
    let initial = partition_exact_ids(
        &ids,
        &(0..label_names.len()).collect::<Vec<_>>(),
        features.len(),
    );
    if !initial
        .iter()
        .all(|group| group_is_valid_volume(candidates, group))
    {
        return None;
    }
    let hashes1: Vec<Vec<u64>> = (0..label_names.len())
        .map(|label| {
            (0..features.len())
                .map(|candidate| value_hash(label, ids[label][candidate]).0)
                .collect()
        })
        .collect();
    let hashes2: Vec<Vec<u64>> = (0..label_names.len())
        .map(|label| {
            (0..features.len())
                .map(|candidate| value_hash(label, ids[label][candidate]).1)
                .collect()
        })
        .collect();
    // Keep one representative per equivalence class of identical partition
    // columns; this collapses hostile sets of redundant dimensions at once.
    let mut canonical: Vec<Vec<u32>> = Vec::with_capacity(label_names.len());
    for column in &ids {
        let mut remap: HashMap<u32, u32> = HashMap::new();
        let mut canonical_column = Vec::with_capacity(column.len());
        for &value in column {
            let next = remap.len() as u32;
            canonical_column.push(*remap.entry(value).or_insert(next));
        }
        canonical.push(canonical_column);
    }
    let mut class_representative: HashMap<Vec<u32>, usize> = HashMap::new();
    for label in 0..label_names.len() {
        if let Some(&existing) = class_representative.get(&canonical[label]) {
            let existing_rank = attribute_priority(&label_names[existing]);
            let rank = attribute_priority(&label_names[label]);
            let replace = rank < existing_rank
                || (rank == existing_rank && label_names[label] > label_names[existing]);
            if replace {
                class_representative.insert(canonical[label].clone(), label);
            }
        } else {
            class_representative.insert(canonical[label].clone(), label);
        }
    }
    let mut representatives: Vec<usize> = class_representative.into_values().collect();
    representatives.sort_unstable();
    let mut selected = representatives;
    let mut base_signatures: Vec<(u64, u64)> = (0..features.len())
        .map(|candidate| {
            let mut signature = (0u64, 0u64);
            for &label in &selected {
                signature.0 = signature.0.wrapping_add(hashes1[label][candidate]);
                signature.1 = signature.1.wrapping_add(hashes2[label][candidate]);
            }
            signature
        })
        .collect();
    loop {
        let mut best: Option<(usize, u32, String, usize)> = None;
        for (position, &label) in selected.iter().enumerate() {
            let partition = partition_without_label(
                &ids,
                &hashes1,
                &hashes2,
                &selected,
                label,
                &base_signatures,
            );
            if !partition
                .iter()
                .all(|group| group_is_valid_volume(candidates, group))
            {
                continue;
            }
            let group_count = partition.len();
            let label_name = &label_names[label];
            let rank = attribute_priority(label_name);
            let better = match &best {
                None => true,
                Some((best_groups, best_rank, best_label, _)) => {
                    group_count < *best_groups
                        || (group_count == *best_groups
                            && (rank > *best_rank
                                || (rank == *best_rank && label_name < best_label)))
                }
            };
            if better {
                best = Some((group_count, rank, label_name.clone(), position));
            }
        }
        match best {
            Some((_, _, _, position)) => {
                let removed = selected.remove(position);
                for candidate in 0..features.len() {
                    base_signatures[candidate].0 = base_signatures[candidate]
                        .0
                        .wrapping_sub(hashes1[removed][candidate]);
                    base_signatures[candidate].1 = base_signatures[candidate]
                        .1
                        .wrapping_sub(hashes2[removed][candidate]);
                }
            }
            None => break,
        }
    }
    let partition = partition_exact_ids(&ids, &selected, features.len());
    let selected_labels: BTreeSet<String> = selected
        .iter()
        .map(|&label| label_names[label].clone())
        .collect();
    let group_features = partition
        .iter()
        .filter_map(|group| group.first().map(|&index| features[index].clone()))
        .collect();
    Some(SplitPlan {
        partitions: partition,
        labels: selected_labels,
        group_features,
    })
}

fn parse_temporal_number(value: &str) -> Option<f64> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
}

fn temporal_key(candidate: &SliceCandidate) -> Vec<f64> {
    let metadata = &candidate.metadata;
    let mut key = Vec::new();
    if let Some(value) = metadata.trigger_time {
        key.push(value);
    }
    if let Some(value) = metadata.frame_reference_time {
        key.push(value);
    }
    if let Some(value) = metadata
        .acquisition_number
        .as_deref()
        .and_then(parse_temporal_number)
    {
        key.push(value);
    }
    if let Some(value) = metadata
        .temporal_position_identifier
        .as_deref()
        .and_then(parse_temporal_number)
    {
        key.push(value);
    }
    if let Some(value) = metadata.temporal_position_index {
        key.push(f64::from(value));
    }
    if let Some(value) = candidate.instance_number {
        key.push(f64::from(value));
    }
    key
}

fn compare_temporal_keys(left: &[f64], right: &[f64]) -> std::cmp::Ordering {
    left.iter()
        .zip(right)
        .map(|(&a, &b)| a.total_cmp(&b))
        .find(|ordering| ordering.is_ne())
        .unwrap_or_else(|| left.len().cmp(&right.len()))
}

fn temporal_split_plan(candidates: &[SliceCandidate]) -> Option<SplitPlan> {
    let first_orientation =
        validated_orientation(&candidates.first()?.metadata.image_orientation).ok()?;
    let mut projections = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let metadata = &candidate.metadata;
        let orientation = validated_orientation(&metadata.image_orientation).ok()?;
        if (0..3).any(|axis| {
            (orientation.row[axis] - first_orientation.row[axis]).abs() > ORIENTATION_EPS
                || (orientation.col[axis] - first_orientation.col[axis]).abs() > ORIENTATION_EPS
        }) {
            return None;
        }
        if !metadata
            .image_position
            .iter()
            .all(|value| value.is_finite())
        {
            return None;
        }
        projections.push(dot(metadata.image_position, first_orientation.normal));
    }
    let keys: Vec<Vec<f64>> = candidates.iter().map(temporal_key).collect();
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by(|&a, &b| projections[a].total_cmp(&projections[b]));
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    let mut cluster_start = 0.0_f64;
    for &index in &order {
        if clusters
            .last()
            .is_some_and(|_| (projections[index] - cluster_start).abs() < DUPLICATE_EPS)
        {
            clusters.last_mut().expect("cluster exists").push(index);
        } else {
            cluster_start = projections[index];
            clusters.push(vec![index]);
        }
    }
    let max_multiplicity = clusters.iter().map(Vec::len).max().unwrap_or(0);
    if max_multiplicity <= 1 {
        return None;
    }
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); max_multiplicity];
    for mut cluster in clusters {
        if cluster.len() > 1 {
            cluster.sort_by(|&a, &b| {
                compare_temporal_keys(&keys[a], &keys[b]).then_with(|| a.cmp(&b))
            });
            for pair in cluster.windows(2) {
                if compare_temporal_keys(&keys[pair[0]], &keys[pair[1]])
                    == std::cmp::Ordering::Equal
                {
                    return None;
                }
            }
        }
        for (rank, &index) in cluster.iter().enumerate() {
            groups[rank].push(index);
        }
    }
    groups.retain(|group| !group.is_empty());
    if groups.len() < 2
        || !groups
            .iter()
            .all(|group| group_is_valid_volume(candidates, group))
    {
        return None;
    }
    let labels = BTreeSet::from(["temporal_pass".to_string()]);
    let group_features = (0..groups.len())
        .map(|rank| {
            let mut feature = FeatureMap::new();
            feature.insert(
                "temporal_pass".to_string(),
                arc_text((rank + 1).to_string()),
            );
            feature
        })
        .collect();
    Some(SplitPlan {
        partitions: groups,
        labels,
        group_features,
    })
}

fn split_order_key(
    candidates: &[SliceCandidate],
    labels: &BTreeSet<String>,
    feature: &FeatureMap,
) -> (Vec<f64>, String) {
    let mut numbers = Vec::with_capacity(14);
    if let Some(first) = candidates.first() {
        let metadata = &first.metadata;
        numbers.push(metadata.diffusion_b_value.unwrap_or(f64::INFINITY));
        numbers.push(metadata.trigger_time.unwrap_or(f64::INFINITY));
        numbers.push(metadata.frame_reference_time.unwrap_or(f64::INFINITY));
        numbers.push(
            metadata
                .acquisition_number
                .as_deref()
                .and_then(parse_temporal_number)
                .unwrap_or(f64::INFINITY),
        );
        numbers.push(
            metadata
                .temporal_position_identifier
                .as_deref()
                .and_then(parse_temporal_number)
                .unwrap_or(f64::INFINITY),
        );
        numbers.push(
            metadata
                .temporal_position_index
                .map(f64::from)
                .unwrap_or(f64::INFINITY),
        );
        numbers.push(metadata.effective_echo_time.unwrap_or(f64::INFINITY));
        numbers.push(metadata.echo_time.unwrap_or(f64::INFINITY));
        numbers.push(metadata.inversion_time.unwrap_or(f64::INFINITY));
        if let Some(gradient) = metadata.diffusion_gradient_orientation {
            numbers.extend(gradient);
        } else {
            numbers.extend([f64::INFINITY; 3]);
        }
    }
    (numbers, group_canonical_key(labels, feature))
}

fn compare_split_order(
    left: &(Vec<f64>, String),
    right: &(Vec<f64>, String),
) -> std::cmp::Ordering {
    for (a, b) in left.0.iter().zip(&right.0) {
        let ordering = a.total_cmp(b);
        if ordering.is_ne() {
            return ordering;
        }
    }
    left.0
        .len()
        .cmp(&right.0.len())
        .then_with(|| left.1.cmp(&right.1))
}

fn group_description(labels: &BTreeSet<String>, feature: &FeatureMap) -> String {
    labels
        .iter()
        .map(|label| {
            let value = feature.get(label).map(Arc::as_ref).unwrap_or("<none>");
            format!("{label}={value}")
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn group_canonical_key(labels: &BTreeSet<String>, feature: &FeatureMap) -> String {
    let mut canonical = String::new();
    for label in labels {
        canonical.push_str(&format!(
            "{label:?}={:?};",
            feature.get(label).map(Arc::as_ref)
        ));
    }
    canonical
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn derived_volume_uid(original_uid: &str, canonical: &str, used: &mut BTreeSet<String>) -> String {
    let mut hash = fnv1a64(canonical.as_bytes());
    loop {
        let uid = format!("{original_uid}#{hash:016x}");
        if used.insert(uid.clone()) {
            return uid;
        }
        hash = hash.wrapping_add(1);
    }
}

fn ordered_sources(
    candidates: &[SliceCandidate],
    volume: &Volume,
) -> Result<Vec<(usize, usize)>, Error> {
    if candidates.len() != volume.slices {
        return Err(geometry_error(
            "series source candidates do not match assembled slice count",
        ));
    }
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by(|&a, &b| {
        dot(candidates[a].metadata.image_position, volume.normal)
            .total_cmp(&dot(candidates[b].metadata.image_position, volume.normal))
    });
    let base = dot(candidates[order[0]].metadata.image_position, volume.normal);
    for (slice_index, &candidate_index) in order.iter().enumerate() {
        let z = dot(
            candidates[candidate_index].metadata.image_position,
            volume.normal,
        ) - base;
        if (z - volume.z_positions_mm[slice_index]).abs() > 1e-6 {
            return Err(geometry_error(
                "series source ordering does not match assembled slice positions",
            ));
        }
    }
    Ok(order
        .into_iter()
        .map(|candidate_index| {
            let candidate = &candidates[candidate_index];
            (candidate.image_index, candidate.frame_index)
        })
        .collect())
}

fn ensure_volume_memory_budget(volume: &Volume) -> Result<(), Error> {
    let samples_per_slice = volume
        .rows
        .checked_mul(volume.cols)
        .ok_or_else(|| geometry_error("volume sample count overflow"))?;
    let samples = samples_per_slice
        .checked_mul(volume.slices)
        .ok_or_else(|| geometry_error("volume sample count overflow"))?;
    let sample_bytes = samples
        .checked_mul(2)
        .ok_or_else(|| geometry_error("volume memory requirement overflow"))?;
    let metadata_bytes = volume
        .slices
        .checked_mul(
            std::mem::size_of::<SliceData>()
                + std::mem::size_of::<[f64; 3]>()
                + std::mem::size_of::<[f64; 2]>()
                + std::mem::size_of::<f64>(),
        )
        .ok_or_else(|| geometry_error("volume metadata memory requirement overflow"))?;
    let required = sample_bytes
        .checked_add(metadata_bytes)
        .ok_or_else(|| geometry_error("volume memory requirement overflow"))?;
    let budget = configured_decode_memory_budget()?;
    if required > budget {
        return Err(geometry_error(format!(
            "volume decoded memory requirement {required} bytes exceeds the configured memory budget limit of {budget} bytes; set VOXEL_DECODE_MEMORY_MB to adjust the limit"
        )));
    }
    Ok(())
}

fn assemble_series_groups(images: &[DicomImage]) -> Result<Vec<AssembledSeries>, Error> {
    if images.is_empty() {
        return Err(geometry_error("cannot assemble an empty series"));
    }
    let candidates = expand_candidates(images)?;
    if candidates.is_empty() {
        return Err(geometry_error("cannot assemble an empty series"));
    }
    let (candidates, duplicate_warnings) = prune_exact_duplicates(candidates, images);
    let all_indices: Vec<usize> = (0..candidates.len()).collect();
    let plan = if group_is_valid_volume(&candidates, &all_indices) {
        None
    } else {
        let features: Vec<FeatureMap> = candidates
            .iter()
            .map(|candidate| candidate_features(candidate, images))
            .collect();
        let attribute_plan = choose_split_partition(&candidates, &features);
        let temporal_plan = temporal_split_plan(&candidates);
        match (attribute_plan, temporal_plan) {
            (Some(attribute), Some(temporal))
                if temporal.partitions.len() < attribute.partitions.len() =>
            {
                Some(temporal)
            }
            (Some(attribute), _) => Some(attribute),
            (None, temporal) => temporal,
        }
    };
    let (partitions, split_labels, mut group_features) = match plan {
        Some(plan) if plan.partitions.len() > 1 => {
            (plan.partitions, Some(plan.labels), plan.group_features)
        }
        _ => (vec![all_indices], None, Vec::new()),
    };
    let split = partitions.len() > 1;
    let mut slots: Vec<Option<SliceCandidate>> = candidates.into_iter().map(Some).collect();
    let mut groups: Vec<Vec<SliceCandidate>> = Vec::with_capacity(partitions.len());
    for (partition_index, partition) in partitions.iter().enumerate() {
        if partition.is_empty() {
            return Err(geometry_error("internal error: empty split partition"));
        }
        let _ = partition_index;
        let mut group = Vec::with_capacity(partition.len());
        for &index in partition {
            let candidate = slots[index]
                .take()
                .ok_or_else(|| geometry_error("internal error: slice candidate used twice"))?;
            group.push(candidate);
        }
        groups.push(group);
    }
    if split && groups.len() > 1 {
        let labels = split_labels
            .as_ref()
            .ok_or_else(|| geometry_error("internal error: split labels are missing"))?;
        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.sort_by(|&a, &b| {
            compare_split_order(
                &split_order_key(&groups[a], labels, &group_features[a]),
                &split_order_key(&groups[b], labels, &group_features[b]),
            )
        });
        let mut old_groups: Vec<Option<Vec<SliceCandidate>>> =
            groups.into_iter().map(Some).collect();
        groups = order
            .iter()
            .map(|&index| {
                old_groups[index]
                    .take()
                    .expect("split group permutation is a bijection")
            })
            .collect();
        let mut old_features: Vec<Option<FeatureMap>> =
            group_features.into_iter().map(Some).collect();
        group_features = order
            .iter()
            .map(|&index| {
                old_features[index]
                    .take()
                    .expect("split feature permutation is a bijection")
            })
            .collect();
    }
    let descriptions: Vec<String> = if split {
        let Some(labels) = &split_labels else {
            return Err(geometry_error(
                "internal error: split partition has no distinguishing attributes",
            ));
        };
        group_features
            .iter()
            .map(|feature| group_description(labels, feature))
            .collect()
    } else {
        vec![String::new()]
    };
    let original_uid = images[0].series_uid.clone();
    let mut used_uids = BTreeSet::new();
    let mut assembled = Vec::with_capacity(groups.len());
    for (group_index, group_candidates) in groups.into_iter().enumerate() {
        let classic_single_group = !split
            && group_candidates.len() == images.len()
            && group_candidates
                .iter()
                .enumerate()
                .all(|(index, candidate)| {
                    !candidate.enhanced
                        && candidate.image_index == index
                        && candidate.frame_index == 0
                });
        let mut volume = if classic_single_group {
            assemble_series_single(images)?
        } else {
            let synthetic: Vec<DicomImage> = group_candidates
                .iter()
                .map(|candidate| candidate_image(&images[candidate.image_index], candidate))
                .collect();
            assemble_series_single(&synthetic)?
        };
        if let Some(first_candidate) = group_candidates.first() {
            volume.diffusion_b_value = first_candidate.metadata.diffusion_b_value;
            volume.diffusion_gradient_orientation =
                first_candidate.metadata.diffusion_gradient_orientation;
        }
        ensure_volume_memory_budget(&volume)?;
        for warning in &duplicate_warnings {
            push_warning_unique(&mut volume.warnings, warning.clone());
        }
        if split {
            let Some(labels) = &split_labels else {
                return Err(geometry_error(
                    "internal error: split partition has no distinguishing attributes",
                ));
            };
            let canonical = group_canonical_key(labels, &group_features[group_index]);
            volume.series_uid = derived_volume_uid(&original_uid, &canonical, &mut used_uids);
            volume.description = Some(descriptions[group_index].clone());
        }
        let slice_sources = ordered_sources(&group_candidates, &volume)?;
        assembled.push(AssembledSeries {
            volume,
            slice_sources,
        });
    }
    Ok(assembled)
}

/// Assemble one volume from parsed DICOM images. Series that contain several
/// distinct volumes must be loaded through directory scanning/selection.
pub fn assemble_series(images: &[DicomImage]) -> Result<Volume, Error> {
    let mut groups = assemble_series_groups(images)?;
    if groups.len() == 1 {
        Ok(groups.remove(0).volume)
    } else {
        Err(geometry_error(format!(
            "series contains {} separate volumes (for example split by dimensions, orientation, or other distinguishing attributes); select one through the directory API",
            groups.len()
        )))
    }
}

struct ScannedFile {
    path: PathBuf,
    image: DicomImage,
}

fn parallel_map<I, T, F>(items: &[I], map: F) -> Vec<T>
where
    I: Sync,
    T: Send,
    F: Fn(&I) -> T + Sync,
{
    if items.is_empty() {
        return Vec::new();
    }
    let threads = if items.len() == 1 {
        1
    } else {
        thread::available_parallelism()
            .map(|value| value.get())
            .unwrap_or(1)
            .min(items.len())
            .max(1)
    };
    if threads <= 1 {
        return items.iter().map(map).collect();
    }
    let chunk_size = items.len().div_ceil(threads);
    let mut slots: Vec<Option<T>> = (0..items.len()).map(|_| None).collect();
    let collected: Vec<Vec<(usize, T)>> = thread::scope(|scope| {
        let mut handles = Vec::new();
        for (chunk_index, chunk) in items.chunks(chunk_size).enumerate() {
            let start = chunk_index * chunk_size;
            let map_ref = &map;
            handles.push(scope.spawn(move || {
                chunk
                    .iter()
                    .enumerate()
                    .map(|(offset, item)| (start + offset, map_ref(item)))
                    .collect::<Vec<(usize, T)>>()
            }));
        }
        handles
            .into_iter()
            .map(|handle| handle.join().expect("voxel worker thread panicked"))
            .collect()
    });
    for chunk in collected {
        for (index, value) in chunk {
            slots[index] = Some(value);
        }
    }
    slots
        .into_iter()
        .map(|slot| slot.expect("voxel worker result missing"))
        .collect()
}

struct ParsedDirectoryFiles {
    files: Vec<ScannedFile>,
    file_skips: Vec<SkippedEntry>,
    skip_reasons_by_key: BTreeMap<(String, PathBuf), Vec<String>>,
    non_image_reasons_by_key: BTreeMap<(String, PathBuf), Vec<String>>,
    unreadable_files: Vec<(PathBuf, String)>,
}

struct FileOutcome {
    directory: PathBuf,
    scanned: Option<ScannedFile>,
    skip: Option<(String, String)>,
    uid_problem: Option<(String, String)>,
    non_image_problem: Option<(String, String)>,
    unreadable: Option<String>,
}

enum BoundedFileRead {
    Bytes(Vec<u8>),
    NotDicom,
    TooLarge(u64),
    Io(String),
}

fn read_dicom_file_bounded(path: &Path) -> BoundedFileRead {
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(err) => return BoundedFileRead::Io(err.to_string()),
    };
    let mut prefix = [0u8; 132];
    let mut read = 0usize;
    while read < prefix.len() {
        match file.read(&mut prefix[read..]) {
            Ok(0) => break,
            Ok(count) => read += count,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return BoundedFileRead::Io(err.to_string()),
        }
    }
    if read < 132 || prefix.get(128..132) != Some(b"DICM") {
        return BoundedFileRead::NotDicom;
    }
    let metadata = match file.metadata() {
        Ok(metadata) => metadata,
        Err(err) => return BoundedFileRead::Io(err.to_string()),
    };
    if metadata.len() > MAX_DICOM_FILE_BYTES {
        return BoundedFileRead::TooLarge(metadata.len());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    bytes.extend_from_slice(&prefix[..read]);
    let remaining_limit = MAX_DICOM_FILE_BYTES.saturating_sub(read as u64);
    let mut extra = Vec::new();
    let mut handle = (&mut file).take(remaining_limit.saturating_add(1));
    if let Err(err) = handle.read_to_end(&mut extra) {
        return BoundedFileRead::Io(err.to_string());
    }
    if extra.len() as u64 > remaining_limit {
        return BoundedFileRead::TooLarge(read as u64 + extra.len() as u64);
    }
    bytes.extend_from_slice(&extra);
    BoundedFileRead::Bytes(bytes)
}

fn process_directory_file(path: &Path, metadata_only: bool) -> FileOutcome {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    process_directory_file_as(path, file_name, metadata_only)
}

fn process_directory_file_as(path: &Path, file_name: String, metadata_only: bool) -> FileOutcome {
    let directory = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let bytes = match read_dicom_file_bounded(path) {
        BoundedFileRead::Bytes(bytes) => bytes,
        BoundedFileRead::NotDicom => {
            return FileOutcome {
                directory,
                scanned: None,
                skip: Some((
                    file_name,
                    "not a DICOM Part 10 file (missing DICM magic at offset 128)".to_string(),
                )),
                uid_problem: None,
                non_image_problem: None,
                unreadable: None,
            };
        }
        BoundedFileRead::TooLarge(size) => {
            return FileOutcome {
                directory,
                scanned: None,
                skip: Some((
                    file_name,
                    format!(
                        "file is too large ({size} bytes; maximum supported file size is {MAX_DICOM_FILE_BYTES} bytes)"
                    ),
                )),
                uid_problem: None,
                non_image_problem: None,
                unreadable: None,
            };
        }
        BoundedFileRead::Io(reason) => {
            let reason = format!("I/O error reading file: {reason}");
            return FileOutcome {
                directory,
                scanned: None,
                skip: Some((file_name.clone(), reason)),
                uid_problem: None,
                non_image_problem: None,
                unreadable: Some(file_name),
            };
        }
    };
    let parsed = if metadata_only {
        parse_dicom_metadata(&bytes)
    } else {
        parse_dicom(&bytes)
    };
    match parsed {
        Ok(image) => FileOutcome {
            directory,
            scanned: Some(ScannedFile {
                path: path.to_path_buf(),
                image,
            }),
            skip: None,
            uid_problem: None,
            non_image_problem: None,
            unreadable: None,
        },
        Err(err) => {
            let non_image = matches!(&err, Error::NotImage(_));
            let reason = err.to_string();
            let uid_reason = extract_series_uid(&bytes)
                .map(|uid| (uid, format!("file '{file_name}': {reason}")));
            let (uid_problem, non_image_problem) = if non_image {
                (None, uid_reason)
            } else {
                (uid_reason, None)
            };
            FileOutcome {
                directory,
                scanned: None,
                skip: Some((file_name, reason)),
                uid_problem,
                non_image_problem,
                unreadable: None,
            }
        }
    }
}

fn is_link_like_metadata(metadata: &fs::Metadata) -> bool {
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

fn collect_recursive_entries(
    root: &Path,
    current: &Path,
    paths: &mut Vec<(PathBuf, String)>,
    non_file_skips: &mut Vec<(String, String)>,
) -> Result<(), Error> {
    let entries = fs::read_dir(current).map_err(|err| Error::Io(err).with_path(current))?;
    let mut items: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| Error::Io(err).with_path(current))?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        items.push((name, path));
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, path) in items {
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .components()
            .map(|component| component.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(err) => {
                non_file_skips.push((
                    relative,
                    format!("could not inspect directory entry: {err}"),
                ));
                continue;
            }
        };
        if is_link_like_metadata(&metadata) {
            non_file_skips.push((
                relative,
                "symbolic link or reparse point was not traversed".to_string(),
            ));
            continue;
        }
        if metadata.is_dir() {
            collect_recursive_entries(root, &path, paths, non_file_skips)?;
        } else if metadata.is_file() {
            paths.push((path, relative));
        } else {
            non_file_skips.push((relative, "not a regular file; skipped".to_string()));
        }
    }
    Ok(())
}

fn collect_directory_files(dir: &Path, metadata_only: bool) -> Result<ParsedDirectoryFiles, Error> {
    collect_directory_files_mode(dir, metadata_only, false)
}

fn collect_directory_files_mode(
    dir: &Path,
    metadata_only: bool,
    recursive: bool,
) -> Result<ParsedDirectoryFiles, Error> {
    if recursive {
        let mut paths: Vec<(PathBuf, String)> = Vec::new();
        let mut non_file_skips: Vec<(String, String)> = Vec::new();
        collect_recursive_entries(dir, dir, &mut paths, &mut non_file_skips)?;
        paths.sort_by(|a, b| a.1.cmp(&b.1));
        let outcomes = parallel_map(&paths, |(path, name)| {
            process_directory_file_as(path, name.clone(), metadata_only)
        });
        return finish_directory_files(outcomes, non_file_skips);
    }
    let entries = fs::read_dir(dir).map_err(|err| Error::Io(err).with_path(dir))?;
    let mut paths = Vec::new();
    let mut non_file_skips: Vec<(String, String)> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| Error::Io(err).with_path(dir))?;
        let path = entry.path();
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        match entry.file_type() {
            Ok(file_type) if file_type.is_file() => paths.push(path),
            Ok(file_type) if file_type.is_dir() => non_file_skips.push((
                file_name,
                "directory entry was not scanned (voxel reads a flat directory only)".to_string(),
            )),
            Ok(_) => non_file_skips.push((file_name, "not a regular file; skipped".to_string())),
            Err(err) => non_file_skips.push((
                file_name,
                format!("could not inspect directory entry: {err}"),
            )),
        }
    }
    paths.sort();
    let outcomes = parallel_map(&paths, |path| process_directory_file(path, metadata_only));
    finish_directory_files(outcomes, non_file_skips)
}

fn finish_directory_files(
    outcomes: Vec<FileOutcome>,
    non_file_skips: Vec<(String, String)>,
) -> Result<ParsedDirectoryFiles, Error> {
    let capacity = outcomes.len();
    let mut files = Vec::with_capacity(capacity);
    let mut file_skips = non_file_skips;
    let mut skip_reasons_by_key: BTreeMap<(String, PathBuf), Vec<String>> = BTreeMap::new();
    let mut non_image_reasons_by_key: BTreeMap<(String, PathBuf), Vec<String>> = BTreeMap::new();
    let mut unreadable_files = Vec::new();
    for outcome in outcomes {
        let directory = outcome.directory;
        if let Some(scanned) = outcome.scanned {
            files.push(scanned);
        }
        if let Some((uid, problem)) = outcome.uid_problem {
            skip_reasons_by_key
                .entry((uid, directory.clone()))
                .or_default()
                .push(problem);
        }
        if let Some((uid, problem)) = outcome.non_image_problem {
            non_image_reasons_by_key
                .entry((uid, directory.clone()))
                .or_default()
                .push(problem);
        }
        if let Some(skip) = outcome.skip {
            file_skips.push(skip);
        }
        if let Some(file) = outcome.unreadable {
            unreadable_files.push((directory, file));
        }
    }
    file_skips.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let file_skips = file_skips
        .into_iter()
        .map(|(file, reason)| SkippedEntry::file(file, reason))
        .collect();
    Ok(ParsedDirectoryFiles {
        files,
        file_skips,
        skip_reasons_by_key,
        non_image_reasons_by_key,
        unreadable_files,
    })
}

/// Load valid image objects from `dir`, skipping unusable files. Use
/// [`scan_directory`] when the skipped entries are needed too.
pub fn load_images_from_dir(dir: &Path) -> Result<Vec<DicomImage>, Error> {
    Ok(collect_directory_files(dir, false)?
        .files
        .into_iter()
        .map(|file| file.image)
        .collect())
}

/// Group parsed images by SeriesInstanceUID in ascending UID order.
pub fn group_by_series(images: Vec<DicomImage>) -> BTreeMap<String, Vec<DicomImage>> {
    let mut grouped: BTreeMap<String, Vec<DicomImage>> = BTreeMap::new();
    for image in images {
        grouped
            .entry(image.series_uid.clone())
            .or_default()
            .push(image);
    }
    grouped
}

fn scan_directory_with_mode(dir: &Path, metadata_only: bool) -> Result<DirectoryScan, Error> {
    scan_directory_with_mode_options(dir, metadata_only, false)
}

fn series_source_directory(paths: &[PathBuf], slice_sources: &[(usize, usize)]) -> Option<PathBuf> {
    let mut directories = slice_sources.iter().filter_map(|(image_index, _)| {
        paths
            .get(*image_index)
            .and_then(|path| path.parent())
            .map(Path::to_path_buf)
    });
    let first = directories.next()?;
    Some(first)
}

fn scan_directory_with_mode_options(
    dir: &Path,
    metadata_only: bool,
    recursive: bool,
) -> Result<DirectoryScan, Error> {
    let parsed = collect_directory_files_mode(dir, true, recursive)?;
    let mut grouped: BTreeMap<(String, PathBuf), Vec<ScannedFile>> = BTreeMap::new();
    for file in parsed.files {
        let directory = file
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        grouped
            .entry((file.image.series_uid.clone(), directory))
            .or_default()
            .push(file);
    }
    let image_uids: BTreeSet<String> = grouped.keys().map(|(uid, _)| uid.clone()).collect();
    let non_image_reasons = parsed.non_image_reasons_by_key;
    let mut volumes = Vec::new();
    let mut series_skips = Vec::new();
    let skipped_reasons_by_key = parsed.skip_reasons_by_key;
    let mut output_skipped_reasons: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut assembled_uids = BTreeSet::new();
    for ((uid, directory), files) in grouped {
        let unreadable_in_directory: Vec<&str> = parsed
            .unreadable_files
            .iter()
            .filter(|(unreadable_dir, _)| unreadable_dir == &directory)
            .map(|(_, name)| name.as_str())
            .collect();
        if !unreadable_in_directory.is_empty() {
            let reason = format!(
                "directory contains unreadable file(s) ({}) that could belong to this series; refusing to assemble a possibly partial series",
                unreadable_in_directory.join(", ")
            );
            series_skips.push(SkippedEntry::series(uid.clone(), reason.clone()));
            output_skipped_reasons
                .entry(uid.clone())
                .or_default()
                .push(reason);
            continue;
        }
        let file_problems = skipped_reasons_by_key
            .get(&(uid.clone(), directory.clone()))
            .cloned()
            .unwrap_or_default();
        if !file_problems.is_empty() {
            // Never assemble a partial series whose other member files were
            // unusable: that could silently distort geometry.
            let reason = format!(
                "series contains one or more unusable files: {}",
                file_problems.join("; ")
            );
            series_skips.push(SkippedEntry::series(uid.clone(), reason.clone()));
            output_skipped_reasons
                .entry(uid.clone())
                .or_default()
                .push(reason);
            continue;
        }
        let paths: Vec<PathBuf> = files.iter().map(|file| file.path.clone()).collect();
        let images: Vec<DicomImage> = files.into_iter().map(|file| file.image).collect();
        match assemble_series_groups(&images) {
            Ok(assembled) => {
                if metadata_only {
                    for group in assembled {
                        let source_directory =
                            series_source_directory(&paths, &group.slice_sources);
                        let mut volume = group.volume;
                        volume.source_directory = source_directory;
                        volumes.push(volume);
                        assembled_uids.insert(uid.clone());
                    }
                } else {
                    let mut loaded_volumes = Vec::with_capacity(assembled.len());
                    let mut load_error = None;
                    for group in assembled {
                        let source_directory =
                            series_source_directory(&paths, &group.slice_sources);
                        let slice_sources = group
                            .slice_sources
                            .into_iter()
                            .map(|(image_index, frame_index)| SliceSource {
                                path: paths[image_index].clone(),
                                frame_index,
                            })
                            .collect();
                        let mut selected = SelectedSeries {
                            volume: group.volume,
                            slice_sources,
                        };
                        let all: Vec<usize> = (0..selected.volume.slices).collect();
                        if let Err(err) = selected.load_native_slices(&all) {
                            load_error = Some(err.to_string());
                            break;
                        }
                        selected.volume.source_directory = source_directory;
                        loaded_volumes.push(selected.volume);
                    }
                    if let Some(reason) = load_error {
                        series_skips.push(SkippedEntry::series(uid.clone(), reason.clone()));
                        output_skipped_reasons
                            .entry(uid.clone())
                            .or_default()
                            .push(reason);
                    } else {
                        volumes.extend(loaded_volumes);
                        assembled_uids.insert(uid.clone());
                    }
                }
            }
            Err(err) => {
                let reason = err.to_string();
                series_skips.push(SkippedEntry::series(uid.clone(), reason.clone()));
                output_skipped_reasons
                    .entry(uid.clone())
                    .or_default()
                    .push(reason);
            }
        }
    }
    for uid in &assembled_uids {
        output_skipped_reasons.remove(uid);
    }
    for ((uid, _), reasons) in non_image_reasons {
        if !image_uids.contains(&uid) {
            output_skipped_reasons
                .entry(uid)
                .or_default()
                .extend(reasons);
        }
    }
    let mut skipped = parsed.file_skips;
    skipped.extend(series_skips);
    Ok(DirectoryScan {
        volumes,
        skipped,
        skipped_reasons: output_skipped_reasons,
    })
}

/// Scan `dir` and assemble every usable series, reporting all skipped files
/// and series instead of aborting on the first unusable object.
pub fn scan_directory(dir: &Path) -> Result<DirectoryScan, Error> {
    scan_directory_with_mode(dir, false)
}

/// Fast metadata-only directory scan used by the `series` command. Pixel
/// payloads are structurally validated (including JPEG Lossless headers/tables
/// and EOI presence) but not decoded. Returned volumes have empty slice data.
pub(crate) fn scan_series_metadata(dir: &Path) -> Result<DirectoryScan, Error> {
    scan_directory_with_mode(dir, true)
}

/// Recursive metadata-only scan for MCP study/series discovery.
pub(crate) fn scan_series_metadata_recursive(dir: &Path) -> Result<DirectoryScan, Error> {
    scan_directory_with_mode_options(dir, true, true)
}

/// Load and assemble every usable series in `dir`, sorted by UID, ignoring
/// skipped entries. Use [`scan_directory`] to retrieve the skipped list.
pub fn load_volumes(dir: &Path) -> Result<Vec<Volume>, Error> {
    Ok(scan_directory(dir)?.volumes)
}

/// Load and assemble one selected series from `dir`.
pub fn load_volume(dir: &Path, series_uid: &str) -> Result<Volume, Error> {
    let scan = scan_directory(dir)?;
    let skipped_reason = scan.skipped_reason(series_uid);
    if let Some(volume) = scan
        .volumes
        .into_iter()
        .find(|volume| volume.series_uid == series_uid)
    {
        return Ok(volume);
    }
    if let Some(reason) = skipped_reason {
        return Err(Error::Usage(format!(
            "series '{series_uid}' was skipped: {reason}"
        )));
    }
    Err(Error::Usage(format!(
        "series '{series_uid}' was not found in directory {}",
        dir.display()
    )))
}

/// Metadata-only selected series plus the source file path for each ordered
/// native slice. Pixel data is decoded lazily only for slices actually needed.
#[derive(Clone)]
struct SliceSource {
    path: PathBuf,
    frame_index: usize,
}

pub(crate) struct SelectedSeries {
    pub(crate) volume: Volume,
    slice_sources: Vec<SliceSource>,
}

impl SelectedSeries {
    pub(crate) fn load_native_slices(&mut self, indices: &[usize]) -> Result<(), Error> {
        if self.slice_sources.len() != self.volume.slices
            || self.volume.data.len() != self.volume.slices
        {
            return Err(geometry_error(
                "series source paths do not match assembled slice count",
            ));
        }
        for &index in indices {
            if self.slice_sources.get(index).is_none() {
                return Err(geometry_error(format!(
                    "native slice index {index} is out of range 0..{}",
                    self.volume.slices.saturating_sub(1)
                )));
            }
        }
        let mut unique_indices = indices.to_vec();
        unique_indices.sort_unstable();
        unique_indices.dedup();
        let mut by_path: BTreeMap<PathBuf, Vec<(usize, usize)>> = BTreeMap::new();
        for &index in &unique_indices {
            let source = &self.slice_sources[index];
            by_path
                .entry(source.path.clone())
                .or_default()
                .push((index, source.frame_index));
        }
        let groups: Vec<(PathBuf, Vec<(usize, usize)>)> = by_path.into_iter().collect();
        let results = parallel_map(&groups, |group| load_slices_from_file(&group.0, &group.1));
        for result in results {
            for (slice_index, loaded) in result? {
                let slice = self.volume.data.get_mut(slice_index).ok_or_else(|| {
                    geometry_error("internal error: selected slice table is too short")
                })?;
                slice.raw = loaded.raw;
                slice.signed = loaded.signed;
                slice.slope = loaded.slope;
                slice.intercept = loaded.intercept;
            }
        }
        Ok(())
    }
}

struct LoadedSlice {
    raw: Vec<u16>,
    signed: bool,
    slope: f64,
    intercept: f64,
}

fn load_slices_from_file(
    path: &Path,
    requests: &[(usize, usize)],
) -> Result<Vec<(usize, LoadedSlice)>, Error> {
    let bytes = match read_dicom_file_bounded(path) {
        BoundedFileRead::Bytes(bytes) => bytes,
        BoundedFileRead::Io(err) => {
            return Err(Error::Io(std::io::Error::other(err)).with_path(path));
        }
        BoundedFileRead::NotDicom => {
            return Err(Error::Parse(format!(
                "{}: not a DICOM Part 10 file",
                path.display()
            )));
        }
        BoundedFileRead::TooLarge(size) => {
            return Err(Error::Parse(format!(
                "{}: file is too large ({size} bytes; maximum supported file size is {MAX_DICOM_FILE_BYTES} bytes)",
                path.display()
            )));
        }
    };
    let frame_indices: Vec<usize> = requests
        .iter()
        .map(|&(_, frame_index)| frame_index)
        .collect();
    let (image, decoded) =
        parse_dicom_selected_frames(&bytes, &frame_indices).map_err(|err| err.with_path(path))?;
    let signed = image.pixel_representation == 1;
    let mut by_frame: BTreeMap<usize, Vec<u16>> = decoded.into_iter().collect();
    let mut loaded = Vec::with_capacity(requests.len());
    for &(slice_index, frame_index) in requests {
        let (slope, intercept) = image
            .frame_metadata
            .get(frame_index)
            .map(|metadata| (metadata.rescale_slope, metadata.rescale_intercept))
            .unwrap_or((image.rescale_slope, image.rescale_intercept));
        let raw = match by_frame.remove(&frame_index) {
            Some(samples) => samples,
            None => {
                return Err(Error::Parse(format!(
                    "{}: decoded image has no frame {frame_index}",
                    path.display()
                )));
            }
        };
        loaded.push((
            slice_index,
            LoadedSlice {
                raw,
                signed,
                slope,
                intercept,
            },
        ));
    }
    Ok(loaded)
}

enum SelectedFileOutcome {
    Other,
    Parsed {
        path: PathBuf,
        image: Box<DicomImage>,
    },
    Failed {
        file_name: String,
        reason: String,
    },
    NonImage {
        file_name: String,
        reason: String,
    },
    Unreadable {
        file_name: String,
        reason: String,
    },
}

fn scan_selected_file(path: &Path, original_series_uid: &str) -> SelectedFileOutcome {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let bytes = match read_dicom_file_bounded(path) {
        BoundedFileRead::Bytes(bytes) => bytes,
        BoundedFileRead::NotDicom | BoundedFileRead::TooLarge(_) => {
            return SelectedFileOutcome::Other;
        }
        BoundedFileRead::Io(reason) => {
            return SelectedFileOutcome::Unreadable { file_name, reason };
        }
    };
    if extract_series_uid(&bytes).as_deref() != Some(original_series_uid) {
        return SelectedFileOutcome::Other;
    }
    match parse_dicom_metadata(&bytes) {
        Ok(image) if image.series_uid == original_series_uid => SelectedFileOutcome::Parsed {
            path: path.to_path_buf(),
            image: Box::new(image),
        },
        Ok(_) => SelectedFileOutcome::Other,
        Err(err @ Error::NotImage(_)) => SelectedFileOutcome::NonImage {
            file_name,
            reason: err.to_string(),
        },
        Err(err) => SelectedFileOutcome::Failed {
            file_name,
            reason: err.to_string(),
        },
    }
}

/// Whether any *other* folder under `root` contains a file whose recoverable
/// SeriesInstanceUID matches `series_uid` (ignoring a derived `#hash` suffix).
/// Does not traverse symbolic links or reparse points.
pub(crate) fn series_uid_appears_in_other_directory(
    root: &Path,
    source_directory: &Path,
    series_uid: &str,
) -> bool {
    let base_uid = series_uid.split('#').next().unwrap_or(series_uid);
    let root_canonical = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let source =
        fs::canonicalize(source_directory).unwrap_or_else(|_| source_directory.to_path_buf());
    let mut stack = vec![root.to_path_buf()];
    while let Some(current) = stack.pop() {
        let canonical = fs::canonicalize(&current).unwrap_or_else(|_| current.clone());
        if !canonical.starts_with(&root_canonical) {
            continue;
        }
        let in_source = canonical == source;
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if is_link_like_metadata(&metadata) {
                continue;
            }
            if metadata.is_dir() {
                stack.push(path);
            } else if metadata.is_file()
                && !in_source
                && let BoundedFileRead::Bytes(bytes) = read_dicom_file_bounded(&path)
                && extract_series_uid(&bytes).as_deref() == Some(base_uid)
            {
                return true;
            }
        }
    }
    false
}

pub(crate) fn load_selected_series_metadata(
    dir: &Path,
    series_uid: &str,
) -> Result<SelectedSeries, Error> {
    load_selected_series_metadata_impl(dir, series_uid, series_uid, false)
}

pub(crate) fn load_selected_series_metadata_private(
    dir: &Path,
    series_uid: &str,
    reported_series_uid: &str,
) -> Result<SelectedSeries, Error> {
    load_selected_series_metadata_impl(dir, series_uid, reported_series_uid, true)
}

fn load_selected_series_metadata_impl(
    dir: &Path,
    series_uid: &str,
    reported_series_uid: &str,
    private_details: bool,
) -> Result<SelectedSeries, Error> {
    let original_series_uid = series_uid
        .split('#')
        .next()
        .unwrap_or(series_uid)
        .to_string();
    let entries = fs::read_dir(dir).map_err(|err| {
        if private_details {
            Error::Usage("directory is not accessible".to_string())
        } else {
            Error::Io(err).with_path(dir)
        }
    })?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| {
            if private_details {
                Error::Usage("directory is not accessible".to_string())
            } else {
                Error::Io(err).with_path(dir)
            }
        })?;
        let path = entry.path();
        if matches!(entry.file_type(), Ok(file_type) if file_type.is_file()) {
            paths.push(path);
        }
    }
    paths.sort();
    let outcomes = parallel_map(&paths, |path| {
        scan_selected_file(path, &original_series_uid)
    });
    let mut paths_and_images: Vec<(PathBuf, DicomImage)> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    let mut non_image_problems: Vec<String> = Vec::new();
    let mut unreadable: Option<(String, String)> = None;
    for outcome in outcomes {
        match outcome {
            SelectedFileOutcome::Other => {}
            SelectedFileOutcome::Parsed { path, image } => {
                paths_and_images.push((path, *image));
            }
            SelectedFileOutcome::Failed { file_name, reason } => {
                if private_details {
                    problems.push(safe_skip_reason(&reason));
                } else {
                    problems.push(format!("file '{file_name}': {reason}"));
                }
            }
            SelectedFileOutcome::NonImage { file_name, reason } => {
                if private_details {
                    non_image_problems.push(safe_skip_reason(&reason));
                } else {
                    non_image_problems.push(format!("file '{file_name}': {reason}"));
                }
            }
            SelectedFileOutcome::Unreadable { file_name, reason } => {
                if unreadable.is_none() {
                    unreadable = Some((file_name, reason));
                }
            }
        }
    }
    if let Some((file_name, reason)) = unreadable {
        let message = if private_details {
            format!(
                "cannot select series '{reported_series_uid}': a file could not be read; refusing to assemble a possibly partial series"
            )
        } else {
            format!(
                "cannot select series '{reported_series_uid}': file '{file_name}' could not be read ({reason}); refusing to assemble a possibly partial series"
            )
        };
        return Err(Error::Usage(message));
    }
    if !problems.is_empty() {
        let reason = if paths_and_images.is_empty() {
            problems.join("; ")
        } else {
            format!(
                "series contains one or more unusable files: {}",
                problems.join("; ")
            )
        };
        return Err(Error::Usage(format!(
            "series '{reported_series_uid}' was skipped: {reason}"
        )));
    }
    if !non_image_problems.is_empty() && paths_and_images.is_empty() {
        return Err(Error::Usage(format!(
            "series '{reported_series_uid}' was skipped: {}",
            non_image_problems.join("; ")
        )));
    }
    if paths_and_images.is_empty() {
        let message = if private_details {
            format!("series '{reported_series_uid}' was not found")
        } else {
            format!(
                "series '{reported_series_uid}' was not found in directory {}",
                dir.display()
            )
        };
        return Err(Error::Usage(message));
    }
    let paths: Vec<PathBuf> = paths_and_images
        .iter()
        .map(|(path, _)| path.clone())
        .collect();
    let images: Vec<DicomImage> = paths_and_images
        .into_iter()
        .map(|(_, image)| image)
        .collect();
    let mut groups = assemble_series_groups(&images).map_err(|err| {
        let reason = if private_details {
            safe_skip_reason(&err.to_string())
        } else {
            err.to_string()
        };
        Error::Usage(format!(
            "series '{reported_series_uid}' was skipped: {reason}"
        ))
    })?;
    if let Some(position) = groups
        .iter()
        .position(|group| group.volume.series_uid == series_uid)
    {
        let group = groups.remove(position);
        let source_directory = series_source_directory(&paths, &group.slice_sources);
        let slice_sources = group
            .slice_sources
            .into_iter()
            .map(|(image_index, frame_index)| SliceSource {
                path: paths[image_index].clone(),
                frame_index,
            })
            .collect();
        let mut volume = group.volume;
        volume.source_directory = source_directory;
        Ok(SelectedSeries {
            volume,
            slice_sources,
        })
    } else if groups.len() > 1 && series_uid == original_series_uid {
        if private_details {
            Err(Error::Usage(format!(
                "series '{reported_series_uid}' was split into {} volumes; select a derived volume from list_series",
                groups.len()
            )))
        } else {
            let uids: Vec<String> = groups
                .iter()
                .map(|group| group.volume.series_uid.clone())
                .collect();
            Err(Error::Usage(format!(
                "series '{reported_series_uid}' was split into {} volumes; select one of: {}",
                groups.len(),
                uids.join(", ")
            )))
        }
    } else {
        let message = if private_details {
            format!("series '{reported_series_uid}' was not found")
        } else {
            format!(
                "series '{reported_series_uid}' was not found in directory {}",
                dir.display()
            )
        };
        Err(Error::Usage(message))
    }
}
