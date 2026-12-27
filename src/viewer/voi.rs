//! What there is inside a ball of a PET, through all its slices: how much of it
//! takes up, and how much it takes up.
//!
//! A voxel is counted whole if its middle is inside, as the pixels of an area.
//! Only the SUVpeak, whose ball is not much larger than a voxel, counts the part
//! of each one. Nothing is made up: with a slice missing inside, or a piece of
//! the ball out of the images, there is no number.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::doctor::Grid;

use super::cuts::Cut;
use super::solid::Solid;

/// Of the ball of the SUVpeak, in mm³: 1 ml.
const PEAK_VOLUME: f64 = 1000.0;
/// In how many parts two of the sides of a voxel are split to know how much of it
/// is inside that ball.
const PARTS: usize = 40;
/// The most values that are added up for a SUVpeak: some seconds. Those of a
/// person, with the smallest voxels that a PET has, are far from it. The size of
/// the voxels is what a file says, and it may say anything.
const MOST_PEAK_SUMS: f64 = 1e9;
/// The largest ball that is asked for, in mm: more than a person.
const MOST_RADIUS: f64 = 1000.0;

/// What is counted of a ball.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Rule {
    All,
    /// From this part of its highest value on.
    Part(f64),
    /// From this SUV on.
    Suv(f64),
}

/// A number without a sign or an exponent.
pub(super) fn decimal(text: &str) -> Option<f64> {
    let plain = text
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.');
    let number: f64 = text.parse().ok()?;
    (plain && text.len() <= 24 && number.is_finite()).then_some(number)
}

impl Rule {
    /// `all`, `41p` or `2.5`: a percentage of the highest value, or an SUV.
    pub(super) fn named(name: &str) -> Option<Self> {
        if name == "all" {
            return Some(Self::All);
        }
        match name.strip_suffix('p') {
            Some(part) => decimal(part)
                .filter(|part| *part > 0.0 && *part <= 100.0)
                .map(|part| Self::Part(part / 100.0)),
            None => decimal(name).filter(|suv| *suv > 0.0).map(Self::Suv),
        }
    }
}

/// Its middle, in mm of the patient, and its radius.
#[derive(Debug, Clone, Copy)]
pub(super) struct Ball {
    pub(super) center: [f64; 3],
    pub(super) radius: f64,
}

impl Ball {
    pub(super) fn is_sensible(&self) -> bool {
        self.radius > 0.0 && self.radius <= MOST_RADIUS
    }
}

/// Why there are no numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Nothing {
    /// A piece of it is out of what was scanned.
    Outside,
    /// A slice is missing inside.
    Missing,
    /// No voxel has its middle inside, or none of them gets to the threshold.
    Empty(Option<f64>),
}

/// The values of a grid as SUV, by their place.
struct Uptake<'a> {
    solid: &'a Solid,
    grid: &'a Grid,
    factor: f64,
}

impl Uptake<'_> {
    fn at(&self, point: [usize; 3]) -> Option<f64> {
        let inside = (0..3).all(|axis| point[axis] < self.grid.size[axis]);
        let value = inside.then(|| self.solid.value(self.grid, point))?;
        value.map(|value| value * self.factor)
    }

    /// One a few points away from another.
    fn near(&self, point: [usize; 3], by: [isize; 3]) -> Option<f64> {
        self.at(moved(point, by)?)
    }
}

fn moved(point: [usize; 3], by: [isize; 3]) -> Option<[usize; 3]> {
    let mut there = [0; 3];
    for axis in 0..3 {
        there[axis] = point[axis].checked_add_signed(by[axis])?;
    }
    Some(there)
}

/// What is counted.
struct Region {
    points: Vec<[usize; 3]>,
    values: Vec<f64>,
    /// The value from which on it is counted, if not all of it is.
    from: Option<f64>,
    /// Whether what is around the ball would be counted too: it may go on.
    goes_on: bool,
}

/// The points whose middle is inside a ball. `center` is in mm along each
/// direction of the grid, from the middle of its first point.
fn inside(uptake: &Uptake<'_>, center: [f64; 3], radius: f64) -> Result<Region, Nothing> {
    let grid = uptake.grid;
    let mut ends = [(0, 0); 3];
    for axis in 0..3 {
        let mm = grid.mm[axis];
        let (low, high) = ((center[axis] - radius) / mm, (center[axis] + radius) / mm);
        // Up to the sides of the first and the last one. What is lost in a sum
        // is not out of the images.
        let last = grid.size[axis] as f64 - 0.5;
        if !(low >= -0.5 - 1e-6 && high <= last + 1e-6) {
            return Err(Nothing::Outside);
        }
        ends[axis] = (
            low.ceil().max(0.0) as usize,
            high.floor().max(-1.0) as isize,
        );
    }
    let along = |axis: usize| {
        let (first, last) = ends[axis];
        let last = usize::try_from(last + 1).unwrap_or(0);
        first..last.min(grid.size[axis])
    };
    let square = |axis: usize, at: usize| (at as f64 * grid.mm[axis] - center[axis]).powi(2);
    // One that is right on it is inside, whatever is lost in the sums.
    let most = radius * radius * (1.0 + 1e-9);
    let mut region = Region {
        points: Vec::new(),
        values: Vec::new(),
        from: None,
        goes_on: false,
    };
    for layer in along(2) {
        for row in along(1) {
            let away = square(2, layer) + square(1, row);
            for col in along(0) {
                if away + square(0, col) > most {
                    continue;
                }
                let point = [col, row, layer];
                let value = uptake.at(point);
                region
                    .values
                    .push(value.ok_or(match uptake.solid.image_at(layer) {
                        Some(_) => Nothing::Outside,
                        None => Nothing::Missing,
                    })?);
                region.points.push(point);
            }
        }
    }
    match region.points.is_empty() {
        true => Err(Nothing::Empty(None)),
        false => Ok(region),
    }
}

fn highest(values: &[f64]) -> f64 {
    values.iter().copied().fold(f64::MIN, f64::max)
}

impl Region {
    /// Where the highest value is: of several, the first one.
    fn top(&self) -> [usize; 3] {
        let highest = highest(&self.values);
        let at = self.values.iter().position(|value| *value == highest);
        self.points[at.unwrap_or_default()]
    }
}

/// The points of a ball that a rule counts: all those that get to it, also if
/// they do not touch each other. Others would have to be drawn in another ball,
/// and leaving some out would not be seen in a number.
fn counted(uptake: &Uptake<'_>, ball: Region, rule: Rule) -> Result<Region, Nothing> {
    let from = match rule {
        Rule::All => return Ok(ball),
        Rule::Part(part) => part * highest(&ball.values),
        Rule::Suv(suv) => suv,
    };
    // Of a highest value that is nothing, there are no parts.
    if from.is_nan() || from <= 0.0 {
        return Err(Nothing::Empty(None));
    }
    let all = Block::of(&ball.points);
    let (points, values): (Vec<_>, Vec<_>) = ball
        .points
        .iter()
        .zip(&ball.values)
        .filter(|(_, value)| **value >= from)
        .unzip();
    if points.is_empty() {
        return Err(Nothing::Empty(Some(from)));
    }
    let goes_on = points.iter().any(|&point| {
        sides().any(|by| {
            let there = moved(point, by);
            let in_ball = there.is_some_and(|there| all.has(there));
            // Where nothing is known, it may be.
            !in_ball && uptake.near(point, by).is_none_or(|value| value >= from)
        })
    });
    Ok(Region {
        points,
        values,
        from: Some(from),
        goes_on,
    })
}

/// The six points that touch another one with a side.
fn sides() -> impl Iterator<Item = [isize; 3]> {
    (0..6).map(|side| {
        let mut by = [0; 3];
        by[side / 2] = if side % 2 == 0 { -1 } else { 1 };
        by
    })
}

/// Which points there are, in the smallest box with all of them.
struct Block {
    first: [usize; 3],
    size: [usize; 3],
    there: Vec<bool>,
}

impl Block {
    fn of(points: &[[usize; 3]]) -> Self {
        let end = |pick: fn(usize, usize) -> usize, from: usize| -> [usize; 3] {
            std::array::from_fn(|axis| points.iter().map(|one| one[axis]).fold(from, pick))
        };
        let (first, last) = (end(usize::min, usize::MAX), end(usize::max, 0));
        let size = std::array::from_fn(|axis| (last[axis] + 1).saturating_sub(first[axis]));
        let mut all = Self {
            first,
            size,
            there: vec![false; size.iter().product()],
        };
        for &point in points {
            if let Some(at) = all.index(point) {
                all.there[at] = true;
            }
        }
        all
    }

    fn index(&self, point: [usize; 3]) -> Option<usize> {
        let mut at = 0;
        for axis in (0..3).rev() {
            let here = point[axis].checked_sub(self.first[axis])?;
            if here >= self.size[axis] {
                return None;
            }
            at = at * self.size[axis] + here;
        }
        Some(at)
    }

    fn has(&self, point: [usize; 3]) -> bool {
        self.index(point).is_some_and(|at| self.there[at])
    }

    /// Takes one away, if it is there.
    fn take(&mut self, point: [usize; 3]) -> bool {
        self.index(point)
            .is_some_and(|at| std::mem::take(&mut self.there[at]))
    }
}

/// In how many parts that do not touch, not even by a corner.
fn pieces(points: &[[usize; 3]]) -> usize {
    let mut left = Block::of(points);
    let mut count = 0;
    let mut next = Vec::new();
    for &point in points {
        if !left.take(point) {
            continue;
        }
        count += 1;
        next.push(point);
        while let Some(point) = next.pop() {
            for way in 0..27 {
                let by = [way % 3 - 1, way / 3 % 3 - 1, way / 9 - 1];
                if let Some(there) = moved(point, by).filter(|there| left.take(*there)) {
                    next.push(there);
                }
            }
        }
    }
    count
}

/// How much of each voxel around another one is inside a ball of 1 ml with its
/// middle in that one: along the rows, exactly, and by thin parts in the other
/// two directions. Nothing if there are so many voxels that it could not be done
/// around all the `counted` ones.
fn peak_weights(mm: [f64; 3], counted: usize) -> Option<Vec<([isize; 3], f64)>> {
    let radius = (PEAK_VOLUME * 3.0 / 4.0 / std::f64::consts::PI).cbrt();
    let reach = mm.map(|mm| (radius / mm + 0.5).ceil());
    let box_of_it: f64 = reach.iter().map(|reach| 2.0 * reach + 1.0).product();
    // Each voxel of one of them takes as much as a sum for each of its parts.
    let work = box_of_it * counted.max(PARTS * PARTS) as f64;
    if work.is_nan() || work > MOST_PEAK_SUMS {
        return None;
    }
    let reach = reach.map(|reach| reach as isize);
    // The squares of the distances to the middles of the parts of a voxel.
    let squares = |axis: usize, at: isize| -> [f64; PARTS] {
        std::array::from_fn(|part| {
            let inside = (part as f64 + 0.5) / PARTS as f64 - 0.5;
            ((at as f64 + inside) * mm[axis]).powi(2)
        })
    };
    let mut weights = Vec::new();
    for z in -reach[2]..=reach[2] {
        let down = squares(2, z);
        for y in -reach[1]..=reach[1] {
            let along = squares(1, y);
            // Half of what is inside of each line, in voxels.
            let halves: Vec<f64> = down
                .iter()
                .flat_map(|a| along.iter().map(move |b| radius * radius - a - b))
                .filter(|left| *left > 0.0)
                .map(|left| left.sqrt() / mm[0])
                .collect();
            for x in -reach[0]..=reach[0] {
                let (from, to) = (x as f64 - 0.5, x as f64 + 0.5);
                let inside = halves
                    .iter()
                    .map(|half| (half.min(to) + half.min(-from)).max(0.0));
                let weight = inside.sum::<f64>() / (PARTS * PARTS) as f64;
                if weight > 0.0 {
                    weights.push(([x, y, z], weight));
                }
            }
        }
    }
    Some(weights)
}

/// The highest mean of a ball of 1 ml with its middle in that of a counted
/// voxel. What is around it is part of it, counted or not. Nothing if one of
/// those balls goes out of the images: the highest could be that one. Nor if it
/// would take too long.
fn peak(uptake: &Uptake<'_>, points: &[[usize; 3]]) -> Option<f64> {
    let weights = peak_weights(uptake.grid.mm, points.len())?;
    let all: f64 = weights.iter().map(|(_, weight)| weight).sum();
    let mut most = f64::MIN;
    for &point in points {
        let mut sum = 0.0;
        for &(by, weight) in &weights {
            sum += uptake.near(point, by)? * weight;
        }
        most = most.max(sum / all);
    }
    Some(most)
}

/// What some points are in the images of the series and in those of its cuts, by
/// what the name of each one ends with. `tell` is given a way to get the image,
/// the row and the column of a point.
fn in_each_view(
    solid: &Solid,
    grid: &Grid,
    tell: impl Fn(&dyn Fn([usize; 3]) -> Option<[usize; 3]>) -> Value,
) -> Value {
    let own = |[col, row, layer]: [usize; 3]| {
        let image = solid.image_at(layer)?;
        let [left, top] = grid.shifts[image];
        Some([image, row.checked_sub(top)?, col.checked_sub(left)?])
    };
    let mut all = serde_json::Map::new();
    all.insert(String::new(), tell(&own));
    for cut in Cut::all(grid) {
        let name = format!("-{}", cut.name());
        all.insert(name, tell(&|point| Some(cut.pixel(grid, point))));
    }
    Value::from(all)
}

/// The pixels that are counted in each image: for each row, from which one to
/// before which one.
fn drawn(solid: &Solid, grid: &Grid, points: &[[usize; 3]]) -> Value {
    type Rows = BTreeMap<usize, Vec<[usize; 3]>>;
    in_each_view(solid, grid, |place| {
        let mut pixels: Vec<_> = points.iter().filter_map(|&point| place(point)).collect();
        pixels.sort_unstable();
        let mut images = Rows::new();
        for [image, y, x] in pixels {
            let rows = images.entry(image).or_default();
            match rows.last_mut() {
                Some(last) if last[0] == y && last[2] == x => last[2] += 1,
                _ => rows.push([y, x, x + 1]),
            }
        }
        json!(images)
    })
}

fn work(uptake: &Uptake<'_>, ball: Ball, rule: Rule) -> Result<Value, Nothing> {
    let grid = uptake.grid;
    let way: [f64; 3] = std::array::from_fn(|axis| ball.center[axis] - grid.origin[axis]);
    // They are at right angles.
    let center = grid
        .directions
        .map(|direction| direction.iter().zip(way).map(|(a, b)| a * b).sum());
    let region = counted(uptake, inside(uptake, center, ball.radius)?, rule)?;
    let count = region.points.len();
    let ml = count as f64 * grid.mm.iter().product::<f64>() / 1000.0;
    Ok(json!({
        "count": count,
        "ml": ml,
        "max": highest(&region.values),
        "top": in_each_view(uptake.solid, grid, |place| json!(place(region.top()))),
        "mean": region.values.iter().sum::<f64>() / count as f64,
        "peak": peak(uptake, &region.points),
        "from": region.from,
        "pieces": pieces(&region.points),
        "goes_on": region.goes_on,
        "drawn": drawn(uptake.solid, grid, &region.points),
    }))
}

/// What the page says of a ball, as JSON. `factor` makes a value of the files
/// an SUV.
pub(super) fn answer(solid: &Solid, grid: &Grid, factor: f64, ball: Ball, rule: Rule) -> Vec<u8> {
    let uptake = Uptake {
        solid,
        grid,
        factor,
    };
    let found = work(&uptake, ball, rule).unwrap_or_else(|nothing| match nothing {
        Nothing::Outside => json!({ "none": "outside" }),
        Nothing::Missing => json!({ "none": "missing" }),
        Nothing::Empty(from) => json!({ "none": "empty", "from": from }),
    });
    found.to_string().into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_is_read_or_refused() {
        assert_eq!(Rule::named("all"), Some(Rule::All));
        assert_eq!(Rule::named("50p"), Some(Rule::Part(0.5)));
        assert_eq!(Rule::named("2.5"), Some(Rule::Suv(2.5)));
        for wrong in [
            "", "p", "0p", "101p", "-4", "+4", "0", "1e3", "nan", "inf", "ALL", "4.1.2", ".",
        ] {
            assert_eq!(Rule::named(wrong), None, "{wrong}");
        }
    }

    /// The parts of the voxels are, all together, 1 ml, whatever their size.
    #[test]
    fn the_ball_of_the_peak_has_one_millilitre() {
        for mm in [
            [4.0, 4.0, 5.0],
            [1.6, 1.6, 2.0],
            [2.7, 2.7, 3.27],
            [12.0, 9.0, 20.0],
        ] {
            let weights = peak_weights(mm, 10_000).unwrap();
            let all: f64 = weights.iter().map(|(_, weight)| weight).sum();
            let ml = all * mm.iter().product::<f64>() / 1000.0;
            assert!((ml - 1.0).abs() < 0.002, "{mm:?}: {ml}");
            assert!(weights.iter().all(|(_, weight)| *weight <= 1.0));
            let middle = weights.iter().find(|(by, _)| *by == [0, 0, 0]).unwrap();
            assert!(middle.1 > 0.4, "{mm:?}: {middle:?}");
        }
    }

    /// A file may say that its voxels are of any size.
    #[test]
    fn a_peak_that_would_never_end_is_not_begun() {
        for mm in [
            [1e-5, 1e-5, 1e-5],
            [4.0, 4.0, 1e-9],
            [f64::MIN_POSITIVE, 4.0, 4.0],
            [0.0, 4.0, 4.0],
        ] {
            assert!(peak_weights(mm, 1).is_none(), "{mm:?}");
        }
        // That of a mouse, and three litres of a person.
        assert!(peak_weights([0.4, 0.4, 0.4], 10_000).is_some());
        assert!(peak_weights([1.65, 1.65, 1.65], 660_000).is_some());
        assert!(peak_weights([1.65, 1.65, 1.65], 100_000_000).is_none());
    }

    #[test]
    fn what_touches_by_a_corner_is_one_piece() {
        assert_eq!(pieces(&[[3, 3, 3], [4, 4, 4], [5, 4, 4]]), 1);
        assert_eq!(pieces(&[[3, 3, 3], [5, 3, 3], [3, 3, 5]]), 3);
        assert_eq!(pieces(&[[0, 0, 0]]), 1);
    }
}
