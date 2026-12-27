//! A PET at the points of an image of another series: what its colour is over.
//!
//! The two are only put together by the place in the patient that the scanner
//! gives to each one. What is not known here is whether the patient moved.

use serde_json::json;

use crate::doctor::{Grid, Unit};

use super::images::begin;
use super::solid::{Solid, pack};

/// Where the pixels of an image are: a corner of it, how far its rows and its
/// columns go, and how many there are.
pub(super) struct Canvas {
    pub(super) corner: [f64; 3],
    pub(super) across: [f64; 3],
    pub(super) down: [f64; 3],
    pub(super) size: [usize; 2],
}

/// The two points of the grid around a place along one direction, and how much
/// of the second one there is. Up to half a step out of the first or the last
/// point it is still theirs. Nothing further away.
fn around(place: f64, count: usize) -> Option<(usize, usize, f64)> {
    let last = count.checked_sub(1)?;
    if !(place >= -0.5 && place < count as f64 - 0.5) {
        return None;
    }
    let place = place.clamp(0.0, last as f64);
    let first = place.floor() as usize;
    Some((first, (first + 1).min(last), place - first as f64))
}

/// Why there is no value at a place.
#[derive(Clone, Copy, PartialEq)]
enum Nothing {
    /// Its slice is missing.
    Missing,
    /// It is out of what was scanned.
    Outside,
}

/// The value of the nearest point, which is one of the file, and another for the
/// colour, smooth between the points around. Nothing if the nearest one is not
/// there; and one that is not there does not count for the colour.
fn values(solid: &Solid, grid: &Grid, place: [f64; 3]) -> Result<(f64, f64), Nothing> {
    let mut ends = [(0, 0, 0.0); 3];
    for axis in 0..3 {
        ends[axis] = around(place[axis], grid.size[axis]).ok_or(Nothing::Outside)?;
    }
    let near = ends.map(|(first, second, part)| if part < 0.5 { first } else { second });
    let own = solid
        .value(grid, near)
        .ok_or(match solid.image_at(near[2]) {
            Some(_) => Nothing::Outside,
            None => Nothing::Missing,
        })?;
    let (mut sum, mut weights) = (0.0, 0.0);
    for corner in 0..8 {
        let mut point = [0; 3];
        let mut weight = 1.0;
        for axis in 0..3 {
            let (first, second, part) = ends[axis];
            let is_second = corner >> axis & 1 == 1;
            point[axis] = if is_second { second } else { first };
            weight *= if is_second { part } else { 1.0 - part };
        }
        if weight > 0.0
            && let Some(value) = solid.value(grid, point)
        {
            sum += value * weight;
            weights += weight;
        }
    }
    Ok((own, sum / weights))
}

/// As `encode` in `images.rs`, with two values for each pixel: 32 bits for the
/// one of the file, which is not a number where there is none, and then 16 bits
/// for the colour. `gap` says whether there is none somewhere because a slice of
/// the PET is missing.
pub(super) fn picture(
    solid: &Solid,
    grid: &Grid,
    unit: Unit,
    (low, high): (f64, f64),
    canvas: &Canvas,
) -> Vec<u8> {
    let [width, height] = canvas.size;
    // Along the directions of the grid, in its points. They are at right angles.
    let along = |way: [f64; 3]| -> [f64; 3] {
        std::array::from_fn(|axis| {
            let direction = grid.directions[axis];
            let mm: f64 = way.iter().zip(direction).map(|(a, b)| a * b).sum();
            mm / grid.mm[axis]
        })
    };
    let start = along(std::array::from_fn(|axis| {
        canvas.corner[axis] - grid.origin[axis]
    }));
    let (across, down) = (along(canvas.across), along(canvas.down));
    let mut own = Vec::with_capacity(4 * width * height);
    let mut smooth = Vec::with_capacity(width * height);
    let mut gap = false;
    for y in 0..height {
        // The middle of each pixel.
        let v = (y as f64 + 0.5) / height as f64;
        for x in 0..width {
            let u = (x as f64 + 0.5) / width as f64;
            let place = std::array::from_fn(|axis| start[axis] + u * across[axis] + v * down[axis]);
            let found = values(solid, grid, place);
            gap |= found == Err(Nothing::Missing);
            let found = found.ok();
            let value = found.map_or(f64::NAN, |(own, _)| own * unit.factor());
            own.extend((value as f32).to_le_bytes());
            smooth.push(found.map(|(_, smooth)| smooth));
        }
    }
    let smooth = pack(smooth.iter().copied());
    let head = [
        width as f64,
        height as f64,
        1.0,
        0.0,
        smooth.slope * unit.factor(),
        smooth.intercept * unit.factor(),
        0.0,
        low * unit.factor(),
        high * unit.factor(),
        1.0,
        1.0,
        0.0,
    ];
    let more = json!({ "unit": unit.name(), "gap": gap });
    let mut out = begin(&head, &more, 6 * width * height);
    out.extend(own);
    out.extend(smooth.values.iter().flat_map(|value| value.to_le_bytes()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_between_two_points() {
        assert_eq!(around(1.25, 4), Some((1, 2, 0.25)));
        assert_eq!(around(0.0, 4), Some((0, 1, 0.0)));
        assert_eq!(around(3.0, 4), Some((3, 3, 0.0)));
        // The half of a point that is out of all the middles.
        assert_eq!(around(-0.5, 4), Some((0, 1, 0.0)));
        assert_eq!(around(3.49, 4), Some((3, 3, 0.0)));
        for out in [-0.51, 3.5, 9.0, f64::NAN] {
            assert_eq!(around(out, 4), None, "{out}");
        }
    }
}
