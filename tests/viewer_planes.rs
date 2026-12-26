//! A series in three planes: which ones can be, that each value is that of its
//! point of the patient, and what is seen where there is none. The page is run by
//! Node with a small imitation of a browser: without Node that test does nothing,
//! except in the CI.

mod common;

use common::doctor::*;
use common::facts::*;
use common::viewer::*;
use common::*;
use serde_json::Value;
use trasluz::doctor::Language;

const TAG_REFERENCE: Tag = (0x0020, 0x0052);
const COLS: usize = 13;
const ROWS: usize = 11;
/// Height and width of a pixel.
const PIXEL: [f64; 2] = [0.75, 0.5];
const LYING: [f64; 6] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];

/// The one at each point, which no other has.
fn stored(col: usize, row: usize, slice: usize) -> i32 {
    (col + 16 * row + 256 * slice) as i32
}

/// How the slices of a series are.
#[derive(Clone)]
struct Way {
    iop: [f64; 6],
    /// Of the first slice, and from one to the next.
    corner: [f64; 3],
    step: [f64; 3],
    slices: Vec<usize>,
}

impl Way {
    fn new(iop: [f64; 6], step: [f64; 3]) -> Self {
        Self {
            iop,
            corner: [-40.0, 12.5, -30.0],
            step,
            slices: (0..12).collect(),
        }
    }

    fn origin(&self, slice: usize) -> [f64; 3] {
        std::array::from_fn(|axis| self.corner[axis] + self.step[axis] * slice as f64)
    }

    fn spec(&self, slice: usize) -> ImageSpec {
        let mut spec = image("1", slice);
        (spec.rows, spec.cols) = (ROWS as u16, COLS as u16);
        spec.spacing = PIXEL;
        spec.samples = (0..ROWS * COLS)
            .map(|at| stored(at % COLS, at / COLS, slice))
            .collect();
        spec.iop = self.iop;
        spec.ipp = self.origin(slice);
        extra_text(&mut spec, TAG_REFERENCE, "UI", "1.2.3.77.1");
        spec
    }

    /// The files are not in the order of the slices.
    fn write(&self, dir: &TempDir, change: impl Fn(&mut ImageSpec, usize)) {
        for &slice in &self.slices {
            let mut spec = self.spec(slice);
            change(&mut spec, slice);
            dir.write(&format!("IM{:02}", 50 - slice), &image_bytes(&spec));
        }
    }

    fn open(&self) -> Open {
        let dir = TempDir::new("viewer-planes");
        self.write(&dir, |_, _| {});
        let open = Open::new(dir.path(), Language::En);
        // The program must not need more than what it has read.
        for name in names(&open, 1) {
            assert_eq!(open.get(&format!("i/{name}/0")).status, 200);
        }
        open
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn cross(a: &[f64], b: &[f64]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// What the page is told of the planes of a series, if it can be cut.
fn planes(open: &Open, series: usize) -> Option<Vec<Value>> {
    let (_, attributes) = open.series().into_iter().find(|(one, _)| *one == series)?;
    let list = attribute(&attributes, "data-planes")?;
    Some(serde_json::from_str(&list).unwrap())
}

/// Those of its two cuts in the addresses.
fn names(open: &Open, series: usize) -> Vec<String> {
    let planes = planes(open, series).expect("it can be cut");
    let cuts = planes[1..].iter();
    cuts.map(|cut| cut[0].as_str().unwrap().to_string())
        .collect()
}

fn picture(open: &Open, route: &str) -> Picture {
    let answer = open.get(&format!("i/{route}"));
    assert_eq!(answer.status, 200, "{route}");
    Picture::new(&answer.body)
}

fn places(open: &Open, name: &str) -> Vec<Vec<f64>> {
    let answer = open.get(&format!("p/{name}"));
    assert_eq!(answer.status, 200, "{name}");
    serde_json::from_slice(&answer.body).unwrap()
}

/// 1 where a slice is missing, 2 where the scanner did not get, 0 elsewhere.
fn holes(picture: &Picture) -> Vec<u8> {
    let mut holes = vec![0; picture.width * picture.height];
    for (kind, list) in [(1, &picture.missing), (2, &picture.outside)] {
        for &[left, top, right, bottom] in list {
            for y in top..bottom {
                for x in left..right {
                    assert_eq!(holes[y * picture.width + x], 0, "two holes in one place");
                    holes[y * picture.width + x] = kind;
                }
            }
        }
    }
    holes
}

/// Each pixel of each cut is the value of the file at the point of the patient
/// that the page thinks it is at, to half a pixel; and says that there is none
/// where there is none. Gives how many pixels were compared.
fn check_every_point(way: &Way, open: &Open) -> usize {
    let (across, down) = way.iop.split_at(3);
    let normal = cross(across, down);
    let step = dot(&way.step, &normal);
    let mut compared = 0;
    for name in names(open, 1) {
        let places = places(open, &name);
        assert!(!places.is_empty());
        for (at, place) in places.iter().enumerate() {
            let picture = picture(open, &format!("{name}/{at}"));
            assert!((picture.spacing.unwrap() - step.abs()).abs() < 1e-9);
            let holes = holes(&picture);
            for y in 0..picture.height {
                for x in 0..picture.width {
                    let part = [x, y].map(|one| one as f64 + 0.5);
                    let point: Vec<f64> = (0..3)
                        .map(|axis| {
                            place[axis]
                                + place[3 + axis] * part[0] / picture.width as f64
                                + place[6 + axis] * part[1] / picture.height as f64
                                - way.corner[axis]
                        })
                        .collect();
                    let slice = dot(&point, &normal) / step;
                    assert!((slice - slice.round()).abs() < 1e-6, "between two slices");
                    let slice = slice.round();
                    let here: Vec<f64> = (0..3)
                        .map(|axis| point[axis] - way.step[axis] * slice)
                        .collect();
                    let col = dot(&here, across) / PIXEL[1];
                    let row = dot(&here, down) / PIXEL[0];
                    let hole = holes[y * picture.width + x];
                    let there = way.slices.contains(&(slice as usize));
                    // Half a pixel is on either side.
                    let near = |value: f64| (value.rem_euclid(1.0) - 0.5).abs() < 1e-6;
                    let inside =
                        |value: f64, side: usize| value > -0.5 && value < side as f64 - 0.5;
                    if near(col) || near(row) {
                        continue;
                    }
                    let expected = match (there, inside(col, COLS) && inside(row, ROWS)) {
                        (false, _) => 1,
                        (true, false) => 2,
                        (true, true) => 0,
                    };
                    assert_eq!(
                        hole, expected,
                        "{name}/{at} at {x},{y}: {col} {row} {slice}"
                    );
                    if expected == 0 {
                        let value =
                            stored(col.round() as usize, row.round() as usize, slice as usize);
                        let got = i32::from(picture.samples[y * picture.width + x]);
                        assert_eq!(got, value, "{name}/{at} at {x},{y}");
                        compared += 1;
                    }
                }
            }
        }
    }
    compared
}

/// Without tilt a cut is the same numbers in another order, and nothing else.
#[test]
fn a_cut_has_the_values_of_the_files_in_another_order() {
    let way = Way::new(LYING, [0.0, 0.0, 2.5]);
    let dir = TempDir::new("viewer-planes-order");
    way.write(&dir, |_, _| {});
    let open = Open::new(dir.path(), Language::En);
    let list = planes(&open, 1).unwrap();
    assert_eq!(
        Value::from(list),
        serde_json::json!([
            "Axial",
            ["1-cor", ROWS, "Coronal"],
            ["1-sag", COLS, "Sagittal"]
        ])
    );
    let front = picture(&open, "1-cor/4");
    assert_eq!((front.width, front.height), (COLS, 12));
    assert_eq!((front.col_mm, front.row_mm), (0.5, 2.5));
    assert_eq!(front.sides.unwrap(), ["R", "L", "H", "F"]);
    // 12.5 + 4 * 0.75, towards the back.
    assert_eq!(front.position, Some((Some("P".to_string()), 15.5)));
    assert_eq!(front.spacing, Some(2.5));
    assert_eq!((front.slope, front.intercept), (1.0, -1000.0));
    assert!(front.measurable && front.areas && !front.reduced);
    assert!(front.missing.is_empty() && front.outside.is_empty());
    assert_eq!(front.thickness, None);
    let expected: Vec<u16> = (0..12)
        .rev()
        .flat_map(|slice| (0..COLS).map(move |col| stored(col, 4, slice) as u16))
        .collect();
    assert_eq!(front.samples, expected);

    let side = picture(&open, "1-sag/9");
    assert_eq!((side.width, side.height), (ROWS, 12));
    assert_eq!((side.col_mm, side.row_mm), (0.75, 2.5));
    assert_eq!(side.sides.unwrap(), ["A", "P", "H", "F"]);
    // -40 + 9 * 0.5.
    assert_eq!(side.position, Some((Some("R".to_string()), 35.5)));
    let expected: Vec<u16> = (0..12)
        .rev()
        .flat_map(|slice| (0..ROWS).map(move |row| stored(9, row, slice) as u16))
        .collect();
    assert_eq!(side.samples, expected);

    // The same window as the slices.
    let slice = picture(&open, "1/5");
    assert_eq!((front.low, front.high), (slice.low, slice.high));
    assert_eq!(slice.spacing, None);
    for wrong in [
        "1-cor/11", "1-sag/13", "1-tra/0", "1-/0", "01-cor/0", "1-cor", "2-cor/0",
    ] {
        assert_eq!(open.get(&format!("i/{wrong}")).status, 404, "{wrong}");
    }
    for wrong in ["1-tra", "1-all", "2-cor", "1-cor/0"] {
        assert_eq!(open.get(&format!("p/{wrong}")).status, 404, "{wrong}");
    }
}

/// However the slices are and whichever way they go, with the scanner tilted or
/// not. The head is always up.
#[test]
fn every_point_of_a_cut_is_where_it_says() {
    // Twenty degrees.
    let (sin, cos) = 20.0_f64.to_radians().sin_cos();
    let ways = [
        ("lying", LYING, [0.0, 0.0, 2.5], ["cor", "sag"]),
        ("from the head", LYING, [0.0, 0.0, -2.5], ["cor", "sag"]),
        (
            "prone",
            [-1., 0., 0., 0., -1., 0.],
            [0.0, 0.0, 3.0],
            ["cor", "sag"],
        ),
        (
            "mirrored",
            [-1., 0., 0., 0., 1., 0.],
            [0.0, 0.0, 3.0],
            ["cor", "sag"],
        ),
        (
            "from the front",
            [1., 0., 0., 0., 0., -1.],
            [0.0, 4.0, 0.0],
            ["sag", "tra"],
        ),
        (
            "from the side",
            [0., 1., 0., 0., 0., -1.],
            [-3.5, 0.0, 0.0],
            ["cor", "tra"],
        ),
        (
            "leaning",
            [1., 0., 0., 0., cos, -sin],
            [0.0, 2.0 * sin, 2.0 * cos],
            ["cor", "sag"],
        ),
        // The table goes straight and the slices do not.
        (
            "tilted",
            [1., 0., 0., 0., cos, -sin],
            [0.0, 0.0, 5.0],
            ["cor", "sag"],
        ),
        (
            "tilted back",
            [1., 0., 0., 0., cos, sin],
            [0.0, 0.0, 5.0],
            ["cor", "sag"],
        ),
        (
            "tilted, from the head",
            [1., 0., 0., 0., cos, sin],
            [0.0, 0.0, -5.0],
            ["cor", "sag"],
        ),
        (
            "turned",
            [cos, 0., sin, 0., 1., 0.],
            [0.0, 0.0, 4.0],
            ["cor", "sag"],
        ),
    ];
    for (name, iop, step, cuts) in ways {
        let way = Way::new(iop, step);
        let open = way.open();
        let expected = cuts.map(|cut| format!("1-{cut}"));
        assert_eq!(names(&open, 1), expected, "{name}");
        let compared = check_every_point(&way, &open);
        // All the values of the files, at least once in each cut.
        assert!(compared > ROWS * COLS * 12 * 3 / 2, "{name}: {compared}");
        for cut in expected {
            let sides = picture(&open, &format!("{cut}/3")).sides.unwrap();
            let up = if cut.ends_with("tra") { "A" } else { "H" };
            assert!(sides[2].starts_with(up), "{name} {cut}: {sides:?}");
        }
    }
}

/// Nothing is drawn where there is no slice, and it is not made up from those
/// next to it.
#[test]
fn a_missing_slice_is_empty() {
    let mut way = Way::new(LYING, [0.0, 0.0, 2.5]);
    way.slices = (0..24).filter(|slice| ![7, 8].contains(slice)).collect();
    let open = way.open();
    check_every_point(&way, &open);
    let front = picture(&open, "1-cor/4");
    assert_eq!(front.height, 24);
    // From the head: 23 is the first row.
    assert_eq!(front.missing, [[0, 15, COLS, 17]]);

    // One that does not open is not there either.
    let dir = TempDir::new("viewer-planes-cut");
    way.slices = (0..24).collect();
    way.write(&dir, |_, _| {});
    let path = dir.path().join("IM40");
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, &bytes[..bytes.len() - 40]).unwrap();
    let open = Open::new(dir.path(), Language::En);
    let side = picture(&open, "1-sag/2");
    assert_eq!(side.missing, [[0, 13, ROWS, 14]]);
    let row = |y: usize| side.samples[y * ROWS];
    assert_eq!(row(12), stored(2, 0, 11) as u16);
    assert_eq!(row(14), stored(2, 0, 9) as u16);

    // With the slices on the horizontal of the picture.
    let mut way = Way::new([0., 1., 0., 0., 0., -1.], [2.0, 0.0, 0.0]);
    way.slices = (0..24).filter(|slice| *slice != 3).collect();
    let open = way.open();
    check_every_point(&way, &open);
    assert_eq!(picture(&open, "1-cor/0").missing, [[3, 0, 4, ROWS]]);
}

/// Where the place of a slice is not certain, or too much is missing.
#[test]
fn it_is_not_offered_when_in_doubt() {
    type Change = fn(&mut ImageSpec, usize);
    let cases: [(&str, usize, Change, bool); 9] = [
        ("good", 12, |_, _| {}, true),
        // As written with few decimals.
        (
            "nearly even",
            12,
            |spec, at| spec.ipp[2] += [0.0, 0.04, -0.04][at % 3],
            true,
        ),
        (
            "uneven",
            12,
            |spec, at| spec.ipp[2] += if at > 5 { 1.3 } else { 0.0 },
            false,
        ),
        (
            "many missing",
            12,
            |spec, at| spec.ipp[2] += if at > 5 { 5.0 } else { 0.0 },
            false,
        ),
        ("few", 7, |_, _| {}, false),
        (
            "two points of reference",
            12,
            |spec, at| {
                if at > 5 {
                    spec.extra_elements.pop();
                    extra_text(spec, TAG_REFERENCE, "UI", "1.2.3.77.2");
                }
            },
            false,
        ),
        (
            "ultrasound",
            12,
            |spec, _| spec.modality = "US".to_string(),
            false,
        ),
        (
            "to plan others",
            12,
            |spec, _| {
                extra_text(spec, TAG_SERIES_DESCRIPTION, "LO", "SCOUT");
            },
            false,
        ),
        (
            "without a place",
            12,
            |spec, _| spec.instance_number *= 2,
            true,
        ),
    ];
    for (name, count, change, offered) in cases {
        let mut way = Way::new(LYING, [0.0, 0.0, 2.5]);
        way.slices = (0..count).collect();
        let dir = TempDir::new("viewer-planes-not");
        way.write(&dir, change);
        let open = Open::new(dir.path(), Language::En);
        assert_eq!(planes(&open, 1).is_some(), offered, "{name}");
        let status = if offered { 200 } else { 404 };
        assert_eq!(open.get("i/1-cor/2").status, status, "{name}");
        assert_eq!(open.get("p/1-cor").status, status, "{name}");
        let page = open.page();
        assert_eq!(
            page.contains(" data-noplanes"),
            !offered && !["few", "ultrasound", "to plan others"].contains(&name),
            "{name}"
        );
    }
}

/// Each slice of a PET has its own scale, and a cut has one for all of them.
#[test]
fn slices_with_other_scales_keep_their_values() {
    let dir = TempDir::new("viewer-planes-pet");
    let way = Way::new(LYING, [0.0, 0.0, 2.5]);
    // 2, 3, 4… Bq/ml for each unit, as `dosed` writes them.
    way.write(&dir, |spec, slice| dosed(spec, slice, &USUAL));
    let open = Open::new(dir.path(), Language::En);
    let slice = picture(&open, "1/0");
    assert_eq!(slice.unit, "SUVbw");
    let factor = slice.slope / 2.0;
    let front = picture(&open, "1-cor/6");
    assert_eq!(front.unit, "SUVbw");
    assert_eq!((front.low, front.high), (0.0, 7.0));
    let (mut most, mut largest) = (0.0_f64, 0.0_f64);
    for y in 0..12 {
        for col in 0..COLS {
            let slice = 11 - y;
            let real = f64::from(stored(col, 6, slice)) * (2.0 + slice as f64) * factor;
            let sample = f64::from(front.samples[y * COLS + col]);
            most = most.max((sample * front.slope + front.intercept - real).abs());
            largest = largest.max(real);
        }
    }
    assert!(
        most <= largest / 65535.0 / 2.0 * 1.0001,
        "{most} of {largest}"
    );
}

/// The values are those of the files that were checked, or there are none.
#[test]
fn another_disc_is_not_cut() {
    let way = Way::new(LYING, [0.0, 0.0, 2.5]);
    let dir = TempDir::new("viewer-planes-disc");
    way.write(&dir, |_, _| {});
    let open = Open::new(dir.path(), Language::En);
    let before = picture(&open, "1-cor/4").samples;
    // One of its slices is another one now.
    let mut other = way.spec(3);
    other.samples[4 * COLS] += 1;
    dir.write("IM47", &image_bytes(&other));
    // What was read is still that of the copy that was checked.
    assert_eq!(picture(&open, "1-cor/4").samples, before);
    // Once it is forgotten, it cannot be read again.
    assert_eq!(open.get("rest").status, 204);
    assert_ne!(open.get("i/1-cor/4").status, 200);
    assert_ne!(open.get("i/1-sag/0").status, 200);
    dir.write("IM47", &image_bytes(&way.spec(3)));
    assert_eq!(picture(&open, "1-cor/4").samples, before);
}

/// In an animal, front and back are others: no letters, as in its slices.
#[test]
fn an_animal_has_no_letters() {
    let dir = TempDir::new("viewer-planes-animal");
    let way = Way::new(LYING, [0.0, 0.0, 2.5]);
    way.write(&dir, |spec, _| {
        extra_text(spec, (0x0010, 0x2210), "CS", "QUADRUPED");
    });
    let open = Open::new(dir.path(), Language::En);
    let front = picture(&open, "1-cor/4");
    assert_eq!(front.sides, None);
    assert_eq!(front.position, Some((None, 15.5)));
}

#[test]
fn the_page_has_three_planes() {
    let dir = TempDir::new("viewer-planes-page");
    let way = Way::new(LYING, [0.0, 0.0, 2.5]);
    let mut lost = way.clone();
    lost.slices = (0..24).filter(|slice| *slice != 7).collect();
    // A CT with one slice missing, a coronal MR, and one that cannot be cut.
    let coronal = Way::new([1., 0., 0., 0., 0., -1.], [0.0, 4.0, 0.0]);
    let mut few = way.clone();
    few.slices = (0..6).collect();
    let uneven = way.clone();
    for (number, way, name) in [
        (1, &lost, "Torax"),
        (2, &coronal, "Rodilla"),
        (3, &few, "Pocos"),
        (4, &uneven, "Desigual"),
    ] {
        for &slice in &way.slices {
            let mut spec = way.spec(slice);
            spec.series_uid = format!("{STUDY}.{number}");
            if number == 2 {
                spec.modality = "MR".to_string();
            }
            if number == 4 && slice > 5 {
                spec.ipp[2] += 1.3;
            }
            extra_text(&mut spec, TAG_SERIES_DESCRIPTION, "LO", name);
            dir.write(&format!("S{number}-{slice:02}"), &image_bytes(&spec));
        }
    }
    run_page(Open::new(dir.path(), Language::Es), "viewer_planes.mjs");
}
