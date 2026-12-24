//! Directory loading, series grouping, geometry validation, volume assembly,
//! and voxel probing.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

use serde::Serialize;

use crate::dicom::{DicomImage, extract_series_uid, parse_dicom, parse_dicom_metadata};
use crate::error::Error;

const ORIENTATION_EPS: f64 = 1e-4;
const DUPLICATE_EPS: f64 = 1e-4;
const TILT_EPS: f64 = 1e-3;
const SPACING_REL_TOL: f64 = 1e-3;
const SPACING_ABS_TOL: f64 = 1e-4;
const TILT_WARNING_DEGREES: f64 = 0.5;
const TILT_WARNING_EPS: f64 = 1e-6;
const TILT_ROUNDING_EPS: f64 = 0.01;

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
    pub raw: Vec<i32>,
    pub slope: f64,
    pub intercept: f64,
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
    images: &[DicomImage],
    name: &str,
    get: impl Fn(&DicomImage) -> Option<f64>,
    warnings: &mut Vec<String>,
) -> Result<Option<f64>, Error> {
    let mut value: Option<f64> = None;
    let mut ignored_invalid = false;
    for image in images {
        let Some(current) = get(image) else {
            continue;
        };
        if !current.is_finite() || current <= 0.0 {
            ignored_invalid = true;
            continue;
        }
        match value {
            None => value = Some(current),
            Some(previous) if !spacing_close(previous, current) => {
                return Err(geometry_error(format!(
                    "inconsistent {name} across slices: {previous} vs {current}"
                )));
            }
            Some(_) => {}
        }
    }
    if ignored_invalid {
        warnings.push(format!(
            "ignoring non-positive or non-finite {name} hint in one or more slices; using slice positions instead"
        ));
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
            .raw
            .get(index)
            .ok_or_else(|| geometry_error("voxel data is shorter than declared dimensions"))?;
        let value = *raw as f64 * slice.slope + slice.intercept;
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
        let Some(&raw) = slice.raw.get(index) else {
            return 0.0;
        };
        clean_zero(raw as f64 * slice.slope + slice.intercept)
    }
}

/// Assemble one series from parsed single-frame DICOM images.
pub fn assemble_series(images: &[DicomImage]) -> Result<Volume, Error> {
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
    let monochrome1 = first.monochrome1;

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
        images,
        "SpacingBetweenSlices",
        |image| image.spacing_between_slices_mm,
        &mut warnings,
    )?;
    let thickness_hint = consistent_optional_hint(
        images,
        "SliceThickness",
        |image| image.slice_thickness_mm,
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
        if delta <= DUPLICATE_EPS {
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
            SliceData {
                raw: image
                    .frames
                    .first()
                    .map(|frame| frame.samples.clone())
                    .unwrap_or_default(),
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
        image_position: origin,
        row_dir: row0,
        col_dir: col0,
        normal: oriented_normal,
        z_positions_mm,
        gantry_tilt,
        data,
    })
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
    skip_reasons_by_uid: BTreeMap<String, Vec<String>>,
    unreadable_files: Vec<String>,
}

struct FileOutcome {
    scanned: Option<ScannedFile>,
    skip: Option<(String, String)>,
    uid_problem: Option<(String, String)>,
    unreadable: Option<String>,
}

fn process_directory_file(path: &Path, metadata_only: bool) -> FileOutcome {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            let reason = format!("I/O error reading file: {err}");
            return FileOutcome {
                scanned: None,
                skip: Some((file_name.clone(), reason)),
                uid_problem: None,
                unreadable: Some(file_name),
            };
        }
    };
    let looks_like_part10 =
        bytes.len() >= 132 && bytes.get(128..132).is_some_and(|magic| magic == b"DICM");
    if !looks_like_part10 {
        return FileOutcome {
            scanned: None,
            skip: Some((
                file_name,
                "not a DICOM Part 10 file (missing DICM magic at offset 128)".to_string(),
            )),
            uid_problem: None,
            unreadable: None,
        };
    }
    let parsed = if metadata_only {
        parse_dicom_metadata(&bytes)
    } else {
        parse_dicom(&bytes)
    };
    match parsed {
        Ok(image) => FileOutcome {
            scanned: Some(ScannedFile {
                path: path.to_path_buf(),
                image,
            }),
            skip: None,
            uid_problem: None,
            unreadable: None,
        },
        Err(err) => {
            let reason = err.to_string();
            let uid_problem = extract_series_uid(&bytes)
                .map(|uid| (uid, format!("file '{file_name}': {reason}")));
            FileOutcome {
                scanned: None,
                skip: Some((file_name, reason)),
                uid_problem,
                unreadable: None,
            }
        }
    }
}

fn collect_directory_files(dir: &Path, metadata_only: bool) -> Result<ParsedDirectoryFiles, Error> {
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
    let mut files = Vec::with_capacity(paths.len());
    let mut file_skips = non_file_skips;
    let mut skip_reasons_by_uid: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut unreadable_files = Vec::new();
    for outcome in outcomes {
        if let Some(scanned) = outcome.scanned {
            files.push(scanned);
        }
        if let Some((uid, problem)) = outcome.uid_problem {
            skip_reasons_by_uid.entry(uid).or_default().push(problem);
        }
        if let Some(skip) = outcome.skip {
            file_skips.push(skip);
        }
        if let Some(file) = outcome.unreadable {
            unreadable_files.push(file);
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
        skip_reasons_by_uid,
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

fn order_source_paths(
    images: &[DicomImage],
    paths: &[PathBuf],
    volume: &Volume,
) -> Result<Vec<PathBuf>, Error> {
    if images.len() != paths.len() || images.len() != volume.slices {
        return Err(geometry_error(
            "series source paths do not match assembled slice count",
        ));
    }
    let mut order: Vec<usize> = (0..images.len()).collect();
    order.sort_by(|&a, &b| {
        dot(images[a].image_position, volume.normal)
            .total_cmp(&dot(images[b].image_position, volume.normal))
    });
    let base = dot(images[order[0]].image_position, volume.normal);
    for (slice_index, &image_index) in order.iter().enumerate() {
        let z = dot(images[image_index].image_position, volume.normal) - base;
        if (z - volume.z_positions_mm[slice_index]).abs() > 1e-6 {
            return Err(geometry_error(
                "series source ordering does not match assembled slice positions",
            ));
        }
    }
    Ok(order
        .into_iter()
        .map(|image_index| paths[image_index].clone())
        .collect())
}

fn scan_directory_with_mode(dir: &Path, metadata_only: bool) -> Result<DirectoryScan, Error> {
    let parsed = collect_directory_files(dir, metadata_only)?;
    let mut grouped: BTreeMap<String, Vec<ScannedFile>> = BTreeMap::new();
    for file in parsed.files {
        grouped
            .entry(file.image.series_uid.clone())
            .or_default()
            .push(file);
    }
    let mut volumes = Vec::new();
    let mut series_skips = Vec::new();
    let mut skipped_reasons = parsed.skip_reasons_by_uid;
    for (uid, files) in grouped {
        if !parsed.unreadable_files.is_empty() {
            let reason = format!(
                "directory contains unreadable file(s) ({}) that could belong to this series; refusing to assemble a possibly partial series",
                parsed.unreadable_files.join(", ")
            );
            series_skips.push(SkippedEntry::series(uid.clone(), reason.clone()));
            skipped_reasons.insert(uid, vec![reason]);
            continue;
        }
        let file_problems = skipped_reasons.get(&uid).cloned().unwrap_or_default();
        if !file_problems.is_empty() {
            // Never assemble a partial series whose other member files were
            // unusable: that could silently distort geometry.
            let reason = format!(
                "series contains one or more unusable files: {}",
                file_problems.join("; ")
            );
            series_skips.push(SkippedEntry::series(uid.clone(), reason.clone()));
            skipped_reasons.insert(uid, vec![reason]);
            continue;
        }
        if metadata_only {
            let paths: Vec<PathBuf> = files.iter().map(|file| file.path.clone()).collect();
            let images: Vec<DicomImage> = files.into_iter().map(|file| file.image).collect();
            match assemble_series(&images) {
                Ok(volume) => match order_source_paths(&images, &paths, &volume) {
                    Ok(_) => volumes.push(volume),
                    Err(err) => {
                        let reason = err.to_string();
                        series_skips.push(SkippedEntry::series(uid.clone(), reason.clone()));
                        skipped_reasons.insert(uid, vec![reason]);
                    }
                },
                Err(err) => {
                    let reason = err.to_string();
                    series_skips.push(SkippedEntry::series(uid.clone(), reason.clone()));
                    skipped_reasons.insert(uid, vec![reason]);
                }
            }
        } else {
            let images: Vec<DicomImage> = files.into_iter().map(|file| file.image).collect();
            match assemble_series(&images) {
                Ok(volume) => volumes.push(volume),
                Err(err) => {
                    let reason = err.to_string();
                    series_skips.push(SkippedEntry::series(uid.clone(), reason.clone()));
                    skipped_reasons.insert(uid, vec![reason]);
                }
            }
        }
    }
    let mut skipped = parsed.file_skips;
    skipped.extend(series_skips);
    Ok(DirectoryScan {
        volumes,
        skipped,
        skipped_reasons,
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
pub(crate) struct SelectedSeries {
    pub(crate) volume: Volume,
    slice_files: Vec<PathBuf>,
}

impl SelectedSeries {
    pub(crate) fn load_native_slices(&mut self, indices: &[usize]) -> Result<(), Error> {
        if self.slice_files.len() != self.volume.slices
            || self.volume.data.len() != self.volume.slices
        {
            return Err(geometry_error(
                "series source paths do not match assembled slice count",
            ));
        }
        for &index in indices {
            if self.slice_files.get(index).is_none() {
                return Err(geometry_error(format!(
                    "native slice index {index} is out of range 0..{}",
                    self.volume.slices
                )));
            }
        }
        let results = parallel_map(indices, |&index| load_slice_file(&self.slice_files[index]));
        for (&index, result) in indices.iter().zip(results) {
            let loaded = result?;
            let slice = self.volume.data.get_mut(index).ok_or_else(|| {
                geometry_error("internal error: selected slice table is too short")
            })?;
            slice.raw = loaded.raw;
            slice.slope = loaded.slope;
            slice.intercept = loaded.intercept;
        }
        Ok(())
    }
}

struct LoadedSlice {
    raw: Vec<i32>,
    slope: f64,
    intercept: f64,
}

fn load_slice_file(path: &Path) -> Result<LoadedSlice, Error> {
    let bytes = fs::read(path).map_err(|err| Error::Io(err).with_path(path))?;
    let mut image = parse_dicom(&bytes).map_err(|err| err.with_path(path))?;
    let raw = match image.frames.first_mut() {
        Some(frame) => std::mem::take(&mut frame.samples),
        None => {
            return Err(Error::Parse(format!(
                "{}: decoded image has no frame",
                path.display()
            )));
        }
    };
    Ok(LoadedSlice {
        raw,
        slope: image.rescale_slope,
        intercept: image.rescale_intercept,
    })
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
    Unreadable {
        file_name: String,
        reason: String,
    },
}

fn scan_selected_file(path: &Path, series_uid: &str) -> SelectedFileOutcome {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            return SelectedFileOutcome::Unreadable {
                file_name,
                reason: err.to_string(),
            };
        }
    };
    if bytes.len() < 132 || bytes.get(128..132) != Some(b"DICM") {
        return SelectedFileOutcome::Other;
    }
    if extract_series_uid(&bytes).as_deref() != Some(series_uid) {
        return SelectedFileOutcome::Other;
    }
    match parse_dicom_metadata(&bytes) {
        Ok(image) if image.series_uid == series_uid => SelectedFileOutcome::Parsed {
            path: path.to_path_buf(),
            image: Box::new(image),
        },
        Ok(_) => SelectedFileOutcome::Other,
        Err(err) => SelectedFileOutcome::Failed {
            file_name,
            reason: err.to_string(),
        },
    }
}

pub(crate) fn load_selected_series_metadata(
    dir: &Path,
    series_uid: &str,
) -> Result<SelectedSeries, Error> {
    let entries = fs::read_dir(dir).map_err(|err| Error::Io(err).with_path(dir))?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| Error::Io(err).with_path(dir))?;
        let path = entry.path();
        if matches!(entry.file_type(), Ok(file_type) if file_type.is_file()) {
            paths.push(path);
        }
    }
    paths.sort();
    let outcomes = parallel_map(&paths, |path| scan_selected_file(path, series_uid));
    let mut paths_and_images: Vec<(PathBuf, DicomImage)> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    let mut unreadable: Option<(String, String)> = None;
    for outcome in outcomes {
        match outcome {
            SelectedFileOutcome::Other => {}
            SelectedFileOutcome::Parsed { path, image } => {
                paths_and_images.push((path, *image));
            }
            SelectedFileOutcome::Failed { file_name, reason } => {
                problems.push(format!("file '{file_name}': {reason}"));
            }
            SelectedFileOutcome::Unreadable { file_name, reason } => {
                if unreadable.is_none() {
                    unreadable = Some((file_name, reason));
                }
            }
        }
    }
    if let Some((file_name, reason)) = unreadable {
        return Err(Error::Usage(format!(
            "cannot select series '{series_uid}': file '{file_name}' could not be read ({reason}); refusing to assemble a possibly partial series"
        )));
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
            "series '{series_uid}' was skipped: {reason}"
        )));
    }
    if paths_and_images.is_empty() {
        return Err(Error::Usage(format!(
            "series '{series_uid}' was not found in directory {}",
            dir.display()
        )));
    }
    let paths: Vec<PathBuf> = paths_and_images
        .iter()
        .map(|(path, _)| path.clone())
        .collect();
    let images: Vec<DicomImage> = paths_and_images
        .into_iter()
        .map(|(_, image)| image)
        .collect();
    let volume = assemble_series(&images)
        .map_err(|err| Error::Usage(format!("series '{series_uid}' was skipped: {}", err)))?;
    let slice_files = order_source_paths(&images, &paths, &volume)
        .map_err(|err| Error::Usage(format!("series '{series_uid}' was skipped: {}", err)))?;
    Ok(SelectedSeries {
        volume,
        slice_files,
    })
}
