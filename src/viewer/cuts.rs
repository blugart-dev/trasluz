//! A series cut in the two directions that its slices do not have. Every value
//! is one of the files: there is none between two slices, and where a slice is
//! missing the cut says so.

use serde_json::{Value, json};

use crate::doctor::{Album, Grid, Unit};

use super::images::begin;
use super::sides::{position_of, sides_of};
use super::solid::Solid;

/// The axes of the patient: from right to left, from front to back and from
/// feet to head.
const FEET_TO_HEAD: usize = 2;

/// What each cut is called in an address, by the axis of the patient that goes
/// straight through it.
const NAMES: [&str; 3] = ["sag", "cor", "tra"];

/// Seen as is usual: a person from the front, from the left or from the feet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Cut {
    /// The direction of the grid that goes through it.
    through: usize,
    /// Those of its rows and of its columns, and whether they go backwards.
    across: (usize, bool),
    down: (usize, bool),
    pub(super) kind: usize,
}

/// A rectangle of a picture: left, top, right and bottom.
type Rectangle = [usize; 4];

impl Cut {
    fn new(grid: &Grid, through: usize) -> Self {
        let kind = grid.patient_axes[through];
        let axis = |patient: usize| {
            // `patient_axes` has each one once.
            let axis = grid.patient_axes.iter().position(|&one| one == patient);
            let axis = axis.unwrap_or_default();
            // The head goes up, and the rest as in the patient.
            let forward = grid.directions[axis][patient] >= 0.0;
            (axis, forward == (patient == FEET_TO_HEAD))
        };
        let (across, down) = match kind {
            0 => (axis(1), axis(2)),
            1 => (axis(0), axis(2)),
            _ => (axis(0), axis(1)),
        };
        Self {
            through,
            across,
            down,
            kind,
        }
    }

    /// The two that the series does not have, the one from the front first.
    pub(super) fn all(grid: &Grid) -> [Self; 2] {
        let mut cuts = [0, 1].map(|through| Self::new(grid, through));
        cuts.sort_by_key(|cut| [1, 0, 2][cut.kind]);
        cuts
    }

    /// Which way the slices themselves are.
    pub(super) fn own_kind(grid: &Grid) -> usize {
        grid.patient_axes[2]
    }

    pub(super) fn named(grid: &Grid, name: &str) -> Option<Self> {
        Self::all(grid).into_iter().find(|cut| cut.name() == name)
    }

    pub(super) fn name(self) -> &'static str {
        NAMES[self.kind]
    }

    /// How many there are.
    pub(super) fn count(self, grid: &Grid) -> usize {
        grid.size[self.through]
    }

    pub(super) fn size(self, grid: &Grid) -> [usize; 2] {
        [grid.size[self.across.0], grid.size[self.down.0]]
    }

    /// From one side to the other, along its rows or its columns, in mm.
    fn side(grid: &Grid, (axis, backwards): (usize, bool)) -> [f64; 3] {
        let mm = grid.size[axis] as f64 * grid.mm[axis] * if backwards { -1.0 } else { 1.0 };
        grid.directions[axis].map(|part| part * mm)
    }

    /// As `Place`: a corner of the picture, and how far its rows and its columns
    /// go.
    pub(super) fn place(self, grid: &Grid, at: usize) -> [[f64; 3]; 3] {
        let along = |axis: usize, points: f64| {
            grid.directions[axis].map(|part| part * points * grid.mm[axis])
        };
        let start = |(axis, backwards): (usize, bool)| match backwards {
            true => along(axis, grid.size[axis] as f64 - 0.5),
            false => along(axis, -0.5),
        };
        let parts = [
            grid.origin,
            along(self.through, at as f64),
            start(self.across),
            start(self.down),
        ];
        [
            std::array::from_fn(|axis| parts.iter().map(|part| part[axis]).sum()),
            Self::side(grid, self.across),
            Self::side(grid, self.down),
        ]
    }

    /// The point of the grid of a pixel of the picture.
    fn point(self, grid: &Grid, at: usize, x: usize, y: usize) -> [usize; 3] {
        let mut point = [at; 3];
        for ((axis, backwards), here) in [(self.across, x), (self.down, y)] {
            point[axis] = match backwards {
                true => grid.size[axis] - 1 - here,
                false => here,
            };
        }
        point
    }

    /// And the other way: which picture a point of the grid is in, and its row and
    /// column there.
    pub(super) fn pixel(self, grid: &Grid, point: [usize; 3]) -> [usize; 3] {
        let here = |(axis, backwards): (usize, bool)| match backwards {
            true => grid.size[axis] - 1 - point[axis],
            false => point[axis],
        };
        [point[self.through], here(self.down), here(self.across)]
    }

    /// The directions of the grid that its pictures, their rows and their columns
    /// follow, and whether they go backwards.
    pub(super) fn ways(self) -> [(usize, bool); 3] {
        [(self.through, false), self.down, self.across]
    }

    /// Where the picture has nothing: because a slice is missing, and because
    /// the scanner did not get there.
    fn holes(self, grid: &Grid, at: usize, solid: &Solid) -> [Vec<Rectangle>; 2] {
        let [width, height] = self.size(grid);
        // Either its rows or its columns go from one slice to another.
        let (lies, layers, other) = match self.down.0 {
            2 => (true, self.down, self.across),
            _ => (false, self.across, self.down),
        };
        let long = grid.size[other.0];
        let rectangle = |from: usize, to: usize, start: usize, end: usize| match lies {
            true => [start, from, end, to],
            false => [from, start, to, end],
        };
        let mut holes = [Vec::<Rectangle>::new(), Vec::new()];
        for here in 0..grid.size[2] {
            let layer = match layers.1 {
                true => grid.size[2] - 1 - here,
                false => here,
            };
            let (kind, empty) = match solid.image_at(layer) {
                None => (0, vec![(0, long)]),
                Some(image) => {
                    let begins = grid.shifts[image];
                    let ends = [0, 1].map(|axis| begins[axis] + grid.image[axis]);
                    let inside = (begins[self.through]..ends[self.through]).contains(&at);
                    let (from, to) = match (inside, other.1) {
                        (false, _) => (long, long),
                        (true, false) => (begins[other.0], ends[other.0]),
                        (true, true) => (long - ends[other.0], long - begins[other.0]),
                    };
                    (1, vec![(0, from), (to, long)])
                }
            };
            for (start, end) in empty.into_iter().filter(|(start, end)| start < end) {
                let next = rectangle(here, here + 1, start, end);
                // A band of several is one.
                let grows = holes[kind]
                    .iter_mut()
                    .rev()
                    .take(2)
                    .find(|last| match lies {
                        true => last[3] == here && [last[0], last[2]] == [start, end],
                        false => last[2] == here && [last[1], last[3]] == [start, end],
                    });
                match grows {
                    Some(last) if lies => last[3] = here + 1,
                    Some(last) => last[2] = here + 1,
                    None => holes[kind].push(next),
                }
            }
        }
        debug_assert!(
            holes
                .iter()
                .flatten()
                .all(|hole| hole[2] <= width && hole[3] <= height)
        );
        holes
    }

    /// As the page gets any other image, with what it has to know besides: how
    /// far the slices are from each other, and where there is nothing.
    pub(super) fn picture(
        self,
        grid: &Grid,
        at: usize,
        solid: &Solid,
        album: &Album,
        (low, high): (f64, f64),
    ) -> Vec<u8> {
        let [width, height] = self.size(grid);
        let [corner, across, down] = self.place(grid, at);
        let points = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        let points = points.map(|(x, y)| self.point(grid, at, x, y));
        let samples = solid.samples(grid, points);
        let unit = album.unit.factor();
        let yes = |yes: bool| f64::from(u8::from(yes));
        let head = [
            width as f64,
            height as f64,
            1.0,
            yes(samples.signed),
            samples.slope * unit,
            samples.intercept * unit,
            yes(solid.inverted),
            low * unit,
            high * unit,
            grid.mm[self.down.0],
            grid.mm[self.across.0],
            yes(album.measurable),
        ];
        let [missing, outside] = self.holes(grid, at, solid);
        let person = grid.is_person;
        let more = json!({
            "unit": Unit::name(album.unit),
            "sides": person.then(|| sides_of(&across, &down)).flatten(),
            "areas": true,
            "position": position_of(corner, across, down, person),
            "spacing": grid.mm[2],
            "missing": missing,
            "outside": outside,
        });
        let mut out = begin(&head, &more, 2 * samples.values.len());
        out.extend(
            samples
                .values
                .iter()
                .flat_map(|sample| sample.to_le_bytes()),
        );
        out
    }

    /// Where all of them are, as `Places` says it of the slices.
    pub(super) fn places(self, grid: &Grid, reference: Option<usize>) -> Vec<Value> {
        let place = |at: usize| {
            let numbers = self.place(grid, at).concat();
            let mut plane: Vec<Value> = numbers.into_iter().map(Value::from).collect();
            plane.push(json!(reference));
            Value::from(plane)
        };
        (0..self.count(grid)).map(place).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(directions: [[f64; 3]; 3], patient_axes: [usize; 3]) -> Grid {
        Grid {
            size: [4, 3, 5],
            mm: [0.5, 1.0, 2.0],
            origin: [10.0, 20.0, 30.0],
            directions,
            patient_axes,
            image: [4, 3],
            layers: (0..5).collect(),
            shifts: vec![[0, 0]; 5],
            is_person: true,
        }
    }

    /// The middle of a pixel of the picture, by its place, is that of the point
    /// of the grid that is drawn there.
    #[test]
    fn a_pixel_is_drawn_where_it_is_in_the_patient() {
        let ways = [
            ([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], [0, 1, 2]),
            ([[-1., 0., 0.], [0., -1., 0.], [0., 0., -1.]], [0, 1, 2]),
            ([[1., 0., 0.], [0., 0., -1.], [0., 1., 0.]], [0, 2, 1]),
            ([[0., 1., 0.], [0., 0., -1.], [1., 0., 0.]], [1, 2, 0]),
        ];
        for (directions, patient_axes) in ways {
            let grid = grid(directions, patient_axes);
            for cut in Cut::all(&grid) {
                let [width, height] = cut.size(&grid);
                for at in 0..cut.count(&grid) {
                    let [corner, across, down] = cut.place(&grid, at);
                    for (x, y) in [(0, 0), (width - 1, 0), (1, height - 1)] {
                        let point = cut.point(&grid, at, x, y);
                        assert_eq!(cut.pixel(&grid, point), [at, y, x]);
                        for axis in 0..3 {
                            let seen = corner[axis]
                                + across[axis] * (x as f64 + 0.5) / width as f64
                                + down[axis] * (y as f64 + 0.5) / height as f64;
                            let real = grid.origin[axis]
                                + (0..3)
                                    .map(|way| {
                                        directions[way][axis] * point[way] as f64 * grid.mm[way]
                                    })
                                    .sum::<f64>();
                            assert!((seen - real).abs() < 1e-9, "{cut:?} {at} {x} {y}");
                        }
                    }
                    // The head up; the left of the patient or the back, on the right.
                    let letters = sides_of(&across, &down).unwrap();
                    let expected = match cut.kind {
                        0 => ["A", "P", "H", "F"],
                        1 => ["R", "L", "H", "F"],
                        _ => ["R", "L", "A", "P"],
                    };
                    assert_eq!(letters, expected, "{cut:?}");
                }
            }
        }
    }
}
