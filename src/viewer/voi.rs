//! What there is inside a ball of a PET, through all its slices: how much of it
//! takes up, and how much it takes up.
//!
//! A voxel is counted whole if its middle is inside, as the pixels of an area.
//! Only the SUVpeak, whose ball is not much larger than a voxel, counts the part
//! of each one. Nothing is made up: with a slice missing inside, or a piece of
//! the ball out of the images, there is no number.

use std::fmt::Write;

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
/// The most voxels of the box around a ball: two millions in the ball itself. Those
/// of 1.65 mm make one of 9 litres, and those of 1 mm one of 2.
const MOST_VOXELS: usize = 1 << 22;
/// The largest ball that is asked for, in mm: more than a person.
pub(crate) const MOST_RADIUS: f64 = 1000.0;

/// What is counted of a ball.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Rule {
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

/// The same, that may have a `-` before.
pub(super) fn signed(text: &str) -> Option<f64> {
    match text.strip_prefix('-') {
        Some(rest) => decimal(rest).map(|number| -number),
        None => decimal(text),
    }
}

impl Rule {
    /// `all`, `41p` or `2.5`: a percentage of the highest value, or an SUV.
    pub(super) fn named(name: &str) -> Option<Self> {
        if name == "all" {
            return Some(Self::All);
        }
        match name.strip_suffix('p') {
            Some(part) => Self::percent(decimal(part)?),
            None => Self::suv(decimal(name)?),
        }
    }

    pub(crate) fn percent(part: f64) -> Option<Self> {
        (part > 0.0 && part <= 100.0).then_some(Self::Part(part / 100.0))
    }

    pub(crate) fn suv(suv: f64) -> Option<Self> {
        (suv > 0.0 && suv.is_finite()).then_some(Self::Suv(suv))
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
pub(crate) enum Nothing {
    /// A piece of it is out of what was scanned.
    Outside,
    /// A slice is missing inside.
    Missing,
    /// It has so many voxels that it would take too long.
    TooMany,
    /// No voxel has its middle inside, or none of them gets to the threshold.
    Empty(Option<f64>),
}

/// The values of a grid as SUV, by their place.
pub(super) struct Uptake<'a> {
    pub(super) solid: &'a Solid,
    pub(super) grid: &'a Grid,
    /// Makes a value of the files an SUV.
    pub(super) factor: f64,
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

/// The points of a grid around a ball, and which ones are inside of it.
struct Within<'a> {
    grid: &'a Grid,
    /// In mm along each direction of the grid, from the middle of its first point.
    center: [f64; 3],
    /// The square of its radius.
    most: f64,
    first: [usize; 3],
    size: [usize; 3],
}

impl<'a> Within<'a> {
    fn new(grid: &'a Grid, center: [f64; 3], radius: f64) -> Result<Self, Nothing> {
        let (mut first, mut size) = ([0; 3], [0; 3]);
        for axis in 0..3 {
            let mm = grid.mm[axis];
            let (low, high) = ((center[axis] - radius) / mm, (center[axis] + radius) / mm);
            // Up to the sides of the first and the last one. What is lost in a sum
            // is not out of the images.
            let last = grid.size[axis] as f64 - 0.5;
            if !(low >= -0.5 - 1e-6 && high <= last + 1e-6) {
                return Err(Nothing::Outside);
            }
            first[axis] = (low - 1e-9).ceil().max(0.0) as usize;
            let end = (((high + 1e-9).floor() + 1.0).max(0.0) as usize).min(grid.size[axis]);
            size[axis] = end.saturating_sub(first[axis]);
        }
        if size.into_iter().fold(1, usize::saturating_mul) > MOST_VOXELS {
            return Err(Nothing::TooMany);
        }
        Ok(Self {
            grid,
            center,
            // One that is right on it is inside, whatever is lost in the sums.
            most: radius * radius * (1.0 + 1e-9),
            first,
            size,
        })
    }

    fn has(&self, point: [usize; 3]) -> bool {
        let square =
            |axis: usize| (point[axis] as f64 * self.grid.mm[axis] - self.center[axis]).powi(2);
        square(2) + square(1) + square(0) <= self.most
    }

    fn points(&self) -> impl Iterator<Item = [usize; 3]> {
        let points = box_of(self.first, self.size);
        points.filter(|&point| self.has(point))
    }
}

/// The points of a box, along its rows first.
fn box_of(first: [usize; 3], size: [usize; 3]) -> impl Iterator<Item = [usize; 3]> {
    let along = move |axis: usize| first[axis]..first[axis] + size[axis];
    along(2).flat_map(move |layer| {
        along(1).flat_map(move |row| along(0).map(move |col| [col, row, layer]))
    })
}

/// What is counted. A ball may have millions of voxels, so of each one there is
/// only whether it is.
pub(super) struct Region {
    block: Block,
    pub(super) count: usize,
    sum: f64,
    pub(super) max: f64,
    /// Where that one is: of several, the first one.
    pub(super) top: [usize; 3],
    /// The value from which on it is counted, if not all of it is.
    pub(super) from: Option<f64>,
    /// Whether what is around the ball would be counted too: it may go on.
    pub(super) goes_on: bool,
}

/// The value at a point that is inside of a ball: with one of them missing there
/// are no numbers.
fn value_in(uptake: &Uptake<'_>, point: [usize; 3]) -> Result<f64, Nothing> {
    uptake
        .at(point)
        .ok_or_else(|| match uptake.solid.image_at(point[2]) {
            Some(_) => Nothing::Outside,
            None => Nothing::Missing,
        })
}

/// The points of a ball that a rule counts: all those that get to it, also if
/// they do not touch each other. Others would have to be drawn in another ball,
/// and leaving some out would not be seen in a number.
fn counted(uptake: &Uptake<'_>, ball: &Within<'_>, rule: Rule) -> Result<Region, Nothing> {
    let mut highest = None;
    for point in ball.points() {
        let value = value_in(uptake, point)?;
        highest = Some(value.max(highest.unwrap_or(f64::MIN)));
    }
    let highest = highest.ok_or(Nothing::Empty(None))?;
    let from = match rule {
        Rule::All => None,
        Rule::Part(part) => Some(part * highest),
        Rule::Suv(suv) => Some(suv),
    };
    // Of a highest value that is nothing, there are no parts.
    if from.is_some_and(|from| from.is_nan() || from <= 0.0) {
        return Err(Nothing::Empty(None));
    }
    let mut region = Region {
        block: Block::new(ball.first, ball.size),
        count: 0,
        sum: 0.0,
        max: f64::MIN,
        top: [0; 3],
        from,
        goes_on: false,
    };
    for point in ball.points() {
        let value = value_in(uptake, point)?;
        if from.is_some_and(|from| value < from) {
            continue;
        }
        region.block.put(point);
        region.count += 1;
        region.sum += value;
        if value > region.max {
            (region.max, region.top) = (value, point);
        }
        if let Some(from) = from.filter(|_| !region.goes_on) {
            region.goes_on = sides().any(|by| {
                let in_ball = moved(point, by).is_some_and(|there| ball.has(there));
                // Where nothing is known, it may be.
                !in_ball && uptake.near(point, by).is_none_or(|value| value >= from)
            });
        }
    }
    match region.count {
        0 => Err(Nothing::Empty(from)),
        _ => Ok(region),
    }
}

/// The six points that touch another one with a side.
fn sides() -> impl Iterator<Item = [isize; 3]> {
    (0..6).map(|side| {
        let mut by = [0; 3];
        by[side / 2] = if side % 2 == 0 { -1 } else { 1 };
        by
    })
}

/// Which points of a box there are.
#[derive(Clone)]
struct Block {
    first: [usize; 3],
    size: [usize; 3],
    there: Vec<bool>,
}

impl Block {
    fn new(first: [usize; 3], size: [usize; 3]) -> Self {
        let there = vec![false; size.iter().product()];
        Self { first, size, there }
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

    /// And the other way.
    fn point(&self, at: usize) -> [usize; 3] {
        let [cols, rows, _] = self.size;
        let here = [at % cols, at / cols % rows, at / cols / rows];
        std::array::from_fn(|axis| self.first[axis] + here[axis])
    }

    fn has(&self, point: [usize; 3]) -> bool {
        self.index(point).is_some_and(|at| self.there[at])
    }

    fn put(&mut self, point: [usize; 3]) {
        if let Some(at) = self.index(point) {
            self.there[at] = true;
        }
    }

    fn points(&self) -> impl Iterator<Item = [usize; 3]> {
        let places = (0..self.there.len()).filter(|&at| self.there[at]);
        places.map(|at| self.point(at))
    }
}

/// In how many parts that do not touch, not even by a corner.
fn pieces(block: &Block) -> usize {
    let mut left = block.clone();
    let mut count = 0;
    // `MOST_VOXELS` fits.
    let mut next: Vec<u32> = Vec::new();
    for at in 0..left.there.len() {
        if !std::mem::take(&mut left.there[at]) {
            continue;
        }
        count += 1;
        next.push(at as u32);
        while let Some(at) = next.pop() {
            let point = left.point(at as usize);
            for way in 0..27 {
                let by = [way % 3 - 1, way / 3 % 3 - 1, way / 9 - 1];
                let there = moved(point, by).and_then(|there| left.index(there));
                if let Some(there) = there.filter(|&there| std::mem::take(&mut left.there[there])) {
                    next.push(there as u32);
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
fn peak(uptake: &Uptake<'_>, region: &Region) -> Option<f64> {
    let weights = peak_weights(uptake.grid.mm, region.count)?;
    let all: f64 = weights.iter().map(|(_, weight)| weight).sum();
    let mut most = f64::MIN;
    for point in region.block.points() {
        let mut sum = 0.0;
        for &(by, weight) in &weights {
            sum += uptake.near(point, by)? * weight;
        }
        most = most.max(sum / all);
    }
    Some(most)
}

/// How the points of a grid are seen in the images of a series, or in those of one
/// of its cuts.
struct View<'a> {
    /// What the name of its images ends with.
    name: String,
    /// Of its images, its rows and its columns: which direction of the grid each one
    /// is, and whether it goes backwards.
    ways: [(usize, bool); 3],
    /// The image, the row and the column of a point.
    pixel: Box<dyn Fn([usize; 3]) -> Option<[usize; 3]> + 'a>,
}

fn views<'a>(solid: &'a Solid, grid: &'a Grid) -> impl Iterator<Item = View<'a>> {
    let own = View {
        name: String::new(),
        ways: [(2, false), (1, false), (0, false)],
        pixel: Box::new(|[col, row, layer]| {
            let image = solid.image_at(layer)?;
            let [left, top] = grid.shifts[image];
            Some([image, row.checked_sub(top)?, col.checked_sub(left)?])
        }),
    };
    let cuts = Cut::all(grid).map(|cut| View {
        name: format!("-{}", cut.name()),
        ways: cut.ways(),
        pixel: Box::new(move |point| Some(cut.pixel(grid, point))),
    });
    std::iter::once(own).chain(cuts)
}

/// The pixels that are counted in each image of a view, as JSON: for each row, from
/// which one to before which one. It is written as it is found, as there may be a
/// million.
fn drawn(view: &View<'_>, block: &Block, out: &mut String) {
    let along = |way: usize| {
        let (axis, backwards) = view.ways[way];
        let (first, size) = (block.first[axis], block.size[axis]);
        (0..size).map(move |at| match backwards {
            true => first + size - 1 - at,
            false => first + at,
        })
    };
    let [images, rows, cols] = view.ways.map(|(axis, _)| axis);
    let mut point = [0; 3];
    let mut image_before = None;
    out.push('{');
    for image in along(0) {
        point[images] = image;
        for row in along(1) {
            point[rows] = row;
            // The first pixel of those that go on, and the last one.
            let mut run: Option<([usize; 3], usize)> = None;
            let mut write = |run: &mut Option<([usize; 3], usize)>| {
                let Some(([image, y, from], last)) = run.take() else {
                    return;
                };
                let before = match image_before.replace(image) {
                    Some(before) if before == image => ",",
                    Some(_) => "],",
                    None => "",
                };
                // Writing to a String cannot fail.
                let _ = match before {
                    "," => write!(out, ",[{y},{from},{}]", last + 1),
                    _ => write!(out, "{before}\"{image}\":[[{y},{from},{}]", last + 1),
                };
            };
            for col in along(2) {
                point[cols] = col;
                match (view.pixel)(point).filter(|_| block.has(point)) {
                    Some(pixel) => match &mut run {
                        Some((_, last)) => *last = pixel[2],
                        None => run = Some((pixel, pixel[2])),
                    },
                    None => write(&mut run),
                }
            }
            write(&mut run);
        }
    }
    if image_before.is_some() {
        out.push(']');
    }
    out.push('}');
}

/// What there is inside a ball.
pub(super) struct Found {
    pub(super) region: Region,
    pub(super) ml: f64,
    pub(super) mean: f64,
    pub(super) peak: Option<f64>,
    pub(super) pieces: usize,
}

pub(super) fn work(uptake: &Uptake<'_>, ball: Ball, rule: Rule) -> Result<Found, Nothing> {
    let grid = uptake.grid;
    let way: [f64; 3] = std::array::from_fn(|axis| ball.center[axis] - grid.origin[axis]);
    // They are at right angles.
    let center = grid
        .directions
        .map(|direction| direction.iter().zip(way).map(|(a, b)| a * b).sum());
    let region = counted(uptake, &Within::new(grid, center, ball.radius)?, rule)?;
    let count = region.count as f64;
    Ok(Found {
        ml: count * grid.mm.iter().product::<f64>() / 1000.0,
        mean: region.sum / count,
        peak: peak(uptake, &region),
        pieces: pieces(&region.block),
        region,
    })
}

/// Where the middle of a voxel is in the patient.
pub(super) fn place(grid: &Grid, point: [usize; 3]) -> [f64; 3] {
    std::array::from_fn(|side| {
        let along = |axis: usize| point[axis] as f64 * grid.mm[axis] * grid.directions[axis][side];
        grid.origin[side] + along(0) + along(1) + along(2)
    })
}

impl Nothing {
    fn told(self) -> Value {
        match self {
            Self::Outside => json!({ "none": "outside" }),
            Self::Missing => json!({ "none": "missing" }),
            Self::TooMany => json!({ "none": "toomany" }),
            Self::Empty(from) => json!({ "none": "empty", "from": from }),
        }
    }
}

/// What the page says of a ball, as JSON.
pub(super) fn answer(uptake: &Uptake<'_>, ball: Ball, rule: Rule) -> Vec<u8> {
    let (solid, grid) = (uptake.solid, uptake.grid);
    let found = match work(uptake, ball, rule) {
        Ok(found) => found,
        Err(nothing) => return nothing.told().to_string().into_bytes(),
    };
    let region = &found.region;
    let mut said = json!({
        "count": region.count,
        "ml": found.ml,
        "max": region.max,
        // In mm of the patient, and how far a voxel is from the next ones.
        "top": place(grid, region.top),
        "voxel": grid.mm,
        "mean": found.mean,
        "peak": found.peak,
        "from": region.from,
        "pieces": found.pieces,
        "goes_on": region.goes_on,
    })
    .to_string();
    // Inside of the same braces.
    said.pop();
    said.push_str(",\"drawn\":{");
    for (i, view) in views(solid, grid).enumerate() {
        let _ = write!(said, "{}\"{}\":", if i > 0 { "," } else { "" }, view.name);
        drawn(&view, &region.block, &mut said);
    }
    said.push_str("}}");
    said.into_bytes()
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
        let parts = |points: &[[usize; 3]]| {
            let mut block = Block::new([0, 0, 0], [7, 6, 8]);
            points.iter().for_each(|&point| block.put(point));
            assert_eq!(block.points().count(), points.len());
            pieces(&block)
        };
        assert_eq!(parts(&[[3, 3, 3], [4, 4, 4], [5, 4, 4]]), 1);
        assert_eq!(parts(&[[3, 3, 3], [5, 3, 3], [3, 3, 5]]), 3);
        // The last of a row does not touch the first of the next one.
        assert_eq!(parts(&[[6, 0, 0], [0, 1, 0], [6, 5, 7]]), 3);
        assert_eq!(parts(&[[0, 0, 0]]), 1);
    }
}
