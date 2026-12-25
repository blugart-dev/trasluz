use crate::error::Error;

use super::{AxisAssignment, ORIENTATION_EPS, SPACING_ABS_TOL, SPACING_REL_TOL};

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
pub(super) fn geometry_error(message: impl Into<String>) -> Error {
    Error::Geometry(message.into())
}

pub(super) fn clean_zero(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}

pub(super) fn push_warning_unique(warnings: &mut Vec<String>, warning: String) {
    if !warnings.contains(&warning) {
        warnings.push(warning);
    }
}

pub(super) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(super) fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

pub(super) fn scale(a: [f64; 3], factor: f64) -> [f64; 3] {
    [
        clean_zero(a[0] * factor),
        clean_zero(a[1] * factor),
        clean_zero(a[2] * factor),
    ]
}

pub(super) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(super) fn add_scaled(origin: [f64; 3], direction: [f64; 3], amount: f64) -> [f64; 3] {
    [
        origin[0] + direction[0] * amount,
        origin[1] + direction[1] * amount,
        origin[2] + direction[2] * amount,
    ]
}

pub(super) struct Orientation {
    pub(super) row: [f64; 3],
    pub(super) col: [f64; 3],
    pub(super) normal: [f64; 3],
}

pub(super) fn validated_orientation(iop: &[f64; 6]) -> Result<Orientation, Error> {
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

pub(super) fn spacing_close(a: f64, b: f64) -> bool {
    (a - b).abs() <= SPACING_ABS_TOL + SPACING_REL_TOL * a.abs().max(b.abs())
}

pub(super) fn is_integer_multiple(gap: f64, nominal: f64) -> bool {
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

pub(super) fn consistent_optional_hint(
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

pub(super) fn typical_gap(gaps: &[f64]) -> f64 {
    let mut sorted = gaps.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        (sorted[middle - 1] + sorted[middle]) * 0.5
    } else {
        sorted[middle]
    }
}
