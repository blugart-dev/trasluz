//! Where the voxels of a volume are, as NIfTI says it.

use crate::volume::Volume;

use super::Unfit;

/// How far a slice may be from its place, as a part of the distance between two:
/// the file has one distance for all.
const OUT_OF_PLACE: f64 = 0.05;
/// How far from a right angle two axes may be, as a cosine.
const RIGHT_ANGLE: f64 = 1e-4;

pub(super) type Vector = [f64; 3];

pub(super) struct Place {
    /// How far the next column, the next row and the next slice are.
    pub(super) steps: [Vector; 3],
    pub(super) origin: Vector,
    pub(super) largest_error_mm: f64,
    /// Whether the slices do not go straight up, as with a tilted scanner.
    pub(super) leans: bool,
}

fn dot(a: Vector, b: Vector) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn length(vector: Vector) -> f64 {
    dot(vector, vector).sqrt()
}

/// From left, back and head to right, front and head.
fn turned([left, back, head]: Vector) -> Vector {
    // Never "-0".
    [0.0 - left, 0.0 - back, head]
}

impl Place {
    pub(super) fn of(volume: &Volume) -> Result<Self, Unfit> {
        if volume.color || !volume.has_geometry || volume.slices < 2 {
            return Err(Unfit::NoVolume);
        }
        let origins: Vec<Vector> = (0..volume.slices)
            .map(|slice| volume.patient_mm(0, 0, slice))
            .collect::<Result<_, _>>()
            .map_err(|_| Unfit::NoVolume)?;
        let (first, last) = (origins[0], origins[origins.len() - 1]);
        // From end to end, so that small differences do not add up.
        let leaning: Vector =
            std::array::from_fn(|axis| (last[axis] - first[axis]) / (origins.len() - 1) as f64);
        let up = dot(leaning, volume.normal);
        let straight = volume.normal.map(|part| part * up);
        let largest_error = |step: Vector| {
            let error = |(slice, origin): (usize, &Vector)| {
                length(std::array::from_fn(|axis| {
                    origin[axis] - first[axis] - step[axis] * slice as f64
                }))
            };
            origins.iter().enumerate().map(error).fold(0.0, f64::max)
        };
        // Positions are rounded: what is within the tolerance does not lean.
        let fits = |step: Vector| {
            let error = largest_error(step);
            (error <= OUT_OF_PLACE * length(step)).then_some((step, error))
        };
        let upright = fits(straight);
        let leans = upright.is_none();
        let (step, largest_error_mm) = upright.or_else(|| fits(leaning)).ok_or(Unfit::Uneven)?;
        let [_, row_mm, col_mm] = volume.spacing_mm;
        let good = [length(step), row_mm, col_mm]
            .iter()
            .all(|mm| mm.is_finite() && *mm > 0.0);
        if !good {
            return Err(Unfit::Uneven);
        }
        let steps = [
            volume.row_dir.map(|part| part * col_mm),
            volume.col_dir.map(|part| part * row_mm),
            step,
        ];
        Ok(Self {
            steps: steps.map(turned),
            origin: turned(first),
            largest_error_mm,
            leans,
        })
    }

    /// The same without leaning, and beginning this many columns and rows later.
    pub(super) fn straightened(&self, volume: &Volume, later: [f64; 2]) -> Self {
        let [across, down, step] = self.steps;
        let normal = turned(volume.normal);
        let up = dot(step, normal);
        Self {
            steps: [across, down, normal.map(|part| part * up)],
            origin: std::array::from_fn(|axis| {
                self.origin[axis] + across[axis] * later[0] + down[axis] * later[1]
            }),
            largest_error_mm: self.largest_error_mm,
            leans: false,
        }
    }

    pub(super) fn spacing(&self) -> Vector {
        self.steps.map(length)
    }

    fn directions(&self) -> [Vector; 3] {
        self.steps.map(|step| {
            let mm = length(step);
            step.map(|part| part / mm)
        })
    }

    pub(super) fn is_straight(&self) -> bool {
        let [a, b, c] = self.directions();
        [dot(a, b), dot(a, c), dot(b, c)]
            .iter()
            .all(|cosine| cosine.abs() <= RIGHT_ANGLE)
    }

    pub(super) fn affine(&self) -> [[f64; 4]; 3] {
        std::array::from_fn(|axis| {
            let [a, b, c] = self.steps.map(|step| step[axis]);
            [a, b, c, self.origin[axis]]
        })
    }

    /// The turn as a quaternion, without its first number, and whether the third
    /// axis goes the other way: a turn alone cannot be a mirror.
    pub(super) fn quaternion(&self) -> ([f64; 3], f64) {
        let [a, b, mut c] = self.directions();
        let cross = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let way = if dot(cross, c) < 0.0 { -1.0 } else { 1.0 };
        c = c.map(|part| part * way);
        // Four times the square of each number: the largest one is not near zero.
        let squares = [
            1.0 + a[0] + b[1] + c[2],
            1.0 + a[0] - b[1] - c[2],
            1.0 - a[0] + b[1] - c[2],
            1.0 - a[0] - b[1] + c[2],
        ];
        let largest = (0..4)
            .max_by(|&i, &j| squares[i].total_cmp(&squares[j]))
            .unwrap_or(0);
        let (yz, xz, xy) = (b[2] - c[1], c[0] - a[2], a[1] - b[0]);
        let numbers = match largest {
            0 => [squares[0], yz, xz, xy],
            1 => [yz, squares[1], b[0] + a[1], c[0] + a[2]],
            2 => [xz, b[0] + a[1], squares[2], c[1] + b[2]],
            _ => [xy, c[0] + a[2], c[1] + b[2], squares[3]],
        };
        let size = numbers.iter().map(|one| one * one).sum::<f64>().sqrt();
        // The first one is taken for positive.
        let sign = if numbers[0] < 0.0 { -1.0 } else { 1.0 };
        let [_, x, y, z] = numbers.map(|one| one * sign / size);
        ([x, y, z], way)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The formula of the standard, from the quaternion back to the axes.
    fn axes([b, c, d]: [f64; 3], way: f64) -> [Vector; 3] {
        let a = (1.0 - b * b - c * c - d * d).max(0.0).sqrt();
        [
            [
                a * a + b * b - c * c - d * d,
                2.0 * (b * c + a * d),
                2.0 * (b * d - a * c),
            ],
            [
                2.0 * (b * c - a * d),
                a * a + c * c - b * b - d * d,
                2.0 * (c * d + a * b),
            ],
            [
                2.0 * (b * d + a * c),
                2.0 * (c * d - a * b),
                a * a + d * d - c * c - b * b,
            ]
            .map(|part| part * way),
        ]
    }

    #[test]
    fn a_quaternion_says_the_same_as_the_matrix() {
        let axis = |at: usize, sign: f64| -> Vector {
            std::array::from_fn(|i| if i == at { sign } else { 0.0 })
        };
        let mut all = Vec::new();
        // Every way of lying along the axes, mirrored or not: some have no first
        // number, where the usual formula divides by zero.
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            for signs in 0..8 {
                let sign = |i: usize| if signs >> i & 1 == 1 { -1.0 } else { 1.0 };
                all.push([0, 1, 2].map(|i| axis(order[i], sign(i))));
            }
        }
        // And leaning.
        let (sin, cos) = 0.3_f64.sin_cos();
        all.push([[cos, sin, 0.0], [-sin, cos, 0.0], [0.0, 0.0, 1.0]]);
        all.push([[cos, 0.0, sin], [0.0, -1.0, 0.0], [-sin, 0.0, cos]]);
        for steps in all {
            let place = Place {
                steps,
                origin: [0.0; 3],
                largest_error_mm: 0.0,
                leans: false,
            };
            let (numbers, way) = place.quaternion();
            let back = axes(numbers, way);
            for (one, other) in back.iter().flatten().zip(steps.iter().flatten()) {
                assert!((one - other).abs() < 1e-7, "{steps:?}: {back:?}");
            }
        }
    }
}
