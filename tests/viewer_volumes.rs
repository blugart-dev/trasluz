//! Volumes of a PET in the viewer: what is inside a ball, against the plainest
//! way to work it out, and when no number is given. The page is run by Node with a
//! small imitation of a browser: without Node that test does nothing, except in
//! the CI.

mod common;

use std::collections::BTreeSet;

use common::doctor::*;
use common::facts::*;
use common::viewer::*;
use common::*;
use serde_json::Value;
use trasluz::doctor::Language;

const COLS: usize = 22;
const ROWS: usize = 20;
const SLICES: usize = 16;
/// Between slices, rows and columns.
const MM: [f64; 3] = [3.27, 4.1, 3.9];

/// The radius of a ball of 1 ml.
const PEAK_MM: f64 = 6.2035;

/// A bright spot, a smaller one next to it, and a little of everything.
fn stored([slice, row, col]: [usize; 3]) -> i32 {
    let far = |at: [f64; 3]| {
        [slice, row, col]
            .iter()
            .zip(at)
            .zip(MM)
            .map(|((here, at), mm)| ((*here as f64 - at) * mm).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let spot = |mm: f64, high: f64, wide: f64| high * (-(mm / wide).powi(2)).exp();
    let noise = (col * 7919 + row * 104_729 + slice * 1_299_709 + 17) % 97;
    let real = spot(far([7.3, 9.2, 10.4]), 9000.0, 11.0)
        + spot(far([7.0, 9.0, 16.0]), 5000.0, 5.0)
        + noise as f64;
    // As each slice has its own scale: see `dosed`.
    (real * 30.0 / (2.0 + slice as f64)).round() as i32
}

fn write(dir: &TempDir, series: usize, change: impl Fn(&mut ImageSpec, usize)) {
    for slice in 0..SLICES {
        let mut spec = image(&series.to_string(), slice);
        (spec.rows, spec.cols) = (ROWS as u16, COLS as u16);
        spec.spacing = [MM[1], MM[2]];
        spec.samples = (0..ROWS * COLS)
            .map(|at| stored([slice, at / COLS, at % COLS]))
            .collect();
        spec.ipp = [-40.0, -35.0, 100.0 + MM[0] * slice as f64];
        dosed(&mut spec, slice, &USUAL);
        change(&mut spec, slice);
        // One that is not there has no name.
        if !spec.series_uid.is_empty() {
            dir.write(&format!("S{series}-{slice:02}"), &image_bytes(&spec));
        }
    }
}

struct Pet {
    open: Open,
    _dir: TempDir,
    /// SUV for each Bq/ml.
    factor: f64,
}

impl Pet {
    fn new(change: impl Fn(&mut ImageSpec, usize)) -> Self {
        let dir = TempDir::new("viewer-volumes");
        write(&dir, 1, change);
        let open = Open::new(dir.path(), Language::En);
        // The dose left an hour after the injection, for 70 kg.
        let left = 370e6 * 0.5_f64.powf(3600.0 / 6586.2);
        Self {
            open,
            _dir: dir,
            factor: 70_000.0 / left,
        }
    }

    fn suv(&self, at: [usize; 3]) -> f64 {
        f64::from(stored(at)) * (2.0 + at[0] as f64) * self.factor
    }

    fn ask(&self, route: &str) -> Value {
        let answer = self.open.get(route);
        assert_eq!(answer.status, 200, "{route}");
        serde_json::from_slice(&answer.body).unwrap()
    }

    /// A ball with its middle in a slice, a row and a column.
    fn ball(&self, at: [f64; 3], radius: f64, rule: &str) -> Value {
        let [x, y, z] = place(at);
        self.ask(&format!("v/1/{x:.6}/{y:.6}/{z:.6}/{radius}/{rule}"))
    }

    /// The number in the list of the images of each slice: the first may be that
    /// of either end.
    fn image(&self, slice: usize) -> usize {
        let places = self.open.get("p/1").body;
        let places: Vec<Vec<Value>> = serde_json::from_slice(&places).unwrap();
        let mm = place([slice as f64, 0.0, 0.0])[2];
        places
            .iter()
            .position(|place| (place[2].as_f64().unwrap() - mm).abs() < 1e-3)
            .unwrap()
    }
}

/// Where a slice, a row and a column are in the patient.
fn place([slice, row, col]: [f64; 3]) -> [f64; 3] {
    [
        -40.0 + MM[2] * col,
        -35.0 + MM[1] * row,
        100.0 + MM[0] * slice,
    ]
}

/// Every voxel, in the order of `stored`.
fn all() -> impl Iterator<Item = [usize; 3]> {
    (0..SLICES).flat_map(|slice| {
        (0..ROWS).flat_map(move |row| (0..COLS).map(move |col| [slice, row, col]))
    })
}

fn distance(a: [f64; 3], b: [usize; 3]) -> f64 {
    (0..3)
        .map(|axis| ((a[axis] - b[axis] as f64) * MM[axis]).powi(2))
        .sum::<f64>()
        .sqrt()
}

fn near(got: &Value, expected: f64, error: f64, what: &str) {
    let got = got.as_f64().unwrap_or_else(|| panic!("{what}: {got}"));
    assert!(
        (got - expected).abs() <= expected.abs() * error,
        "{what}: {got} and not {expected}"
    );
}

/// The mean of a ball of 1 ml around a voxel, from many points in each one.
fn mean_around(pet: &Pet, at: [usize; 3]) -> f64 {
    const PARTS: usize = 12;
    let (mut sum, mut count) = (0.0, 0.0);
    for voxel in all().filter(|voxel| distance(at.map(|one| one as f64), *voxel) < 12.0) {
        let mut inside = 0;
        for part in 0..PARTS.pow(3) {
            let parts = [part % PARTS, part / PARTS % PARTS, part / PARTS / PARTS];
            let point: [f64; 3] = std::array::from_fn(|axis| {
                voxel[axis] as f64 + (parts[axis] as f64 + 0.5) / PARTS as f64 - 0.5
            });
            inside += usize::from(distance(point, at) <= PEAK_MM);
        }
        sum += inside as f64 * pet.suv(voxel);
        count += inside as f64;
    }
    sum / count
}

#[test]
fn a_ball_has_what_is_inside_of_it() {
    let pet = Pet::new(|_, _| {});
    // A row and a column, not at the middle of any voxel.
    let (row, col) = (9.31, 10.77);
    let mut peaks = 0;
    for (radius, rule) in [
        (17.0, "all"),
        (17.0, "41p"),
        (17.0, "50.5p"),
        (24.0, "4"),
        (24.0, "2.5"),
        (24.0, "100p"),
        (2.2, "all"),
    ] {
        let what = format!("{radius} mm, {rule}");
        let said = pet.ball([7.0, row, col], radius, rule);
        let ball: Vec<_> = all()
            .filter(|voxel| distance([7.0, row, col], *voxel) <= radius)
            .collect();
        let most = |some: &[[usize; 3]]| some.iter().map(|one| pet.suv(*one)).fold(0.0, f64::max);
        let from = match rule {
            "all" => None,
            _ => Some(match rule.strip_suffix('p') {
                Some(part) => part.parse::<f64>().unwrap() / 100.0 * most(&ball),
                None => rule.parse().unwrap(),
            }),
        };
        let mut counted = ball.clone();
        // What is right on it is not left to the last digit.
        counted.retain(|one| from.is_none_or(|from| pet.suv(*one) >= from * (1.0 - 1e-12)));
        assert!(!counted.is_empty(), "{what}");
        let count = counted.len() as f64;
        assert_eq!(said["count"], counted.len(), "{what}");
        near(
            &said["ml"],
            count * MM.iter().product::<f64>() / 1e3,
            1e-6,
            &what,
        );
        near(&said["max"], most(&counted), 1e-6, &what);
        // Where that one is.
        let highest = counted
            .iter()
            .max_by(|a, b| pet.suv(**a).total_cmp(&pet.suv(**b)))
            .unwrap();
        for (axis, mm) in place(highest.map(|one| one as f64)).into_iter().enumerate() {
            let got = said["top"][axis].as_f64().unwrap();
            assert!((got - mm).abs() < 1e-3, "{what}: {got} and not {mm}");
        }
        for (got, mm) in [
            (&said["voxel"][0], MM[2]),
            (&said["voxel"][1], MM[1]),
            (&said["voxel"][2], MM[0]),
        ] {
            near(got, mm, 1e-9, &what);
        }
        let sum: f64 = counted.iter().map(|one| pet.suv(*one)).sum();
        near(&said["mean"], sum / count, 1e-6, &what);
        match from {
            Some(from) => near(&said["from"], from, 1e-6, &what),
            None => assert!(said["from"].is_null(), "{what}"),
        }
        // What touches the ball and would be counted.
        let goes_on = from.is_some_and(|from| {
            counted.iter().any(|one| {
                all().any(|other| {
                    let steps: usize = (0..3).map(|axis| one[axis].abs_diff(other[axis])).sum();
                    steps == 1 && !ball.contains(&other) && pet.suv(other) >= from
                })
            })
        });
        assert_eq!(said["goes_on"], goes_on, "{what}");
        // The one that is highest is one of the highest. Without all of the balls
        // there is none.
        let whole = counted.iter().all(|one| {
            [SLICES, ROWS, COLS]
                .iter()
                .zip(one)
                .zip(MM)
                .all(|((size, at), mm)| {
                    let side = |voxels: usize| (voxels as f64 + 0.5) * mm;
                    side(*at) >= PEAK_MM && side(size - 1 - at) >= PEAK_MM
                })
        });
        if whole {
            let mut best = counted.clone();
            best.sort_by(|a, b| pet.suv(*b).total_cmp(&pet.suv(*a)));
            best.truncate(5);
            let peak = best.iter().map(|one| mean_around(&pet, *one));
            near(&said["peak"], peak.fold(0.0, f64::max), 4e-3, &what);
            peaks += 1;
        } else {
            assert!(said["peak"].is_null(), "{what}");
        }
        // And what is drawn is what is counted, in the slices and in the cuts.
        let expected: BTreeSet<_> = counted
            .iter()
            .map(|&[slice, row, col]| (pet.image(slice), row, col))
            .collect();
        let mut drawn = BTreeSet::new();
        for (image, rows) in said["drawn"][""].as_object().unwrap() {
            for row in rows.as_array().unwrap() {
                let [y, from, to] = [0, 1, 2].map(|i| row[i].as_u64().unwrap() as usize);
                drawn.extend((from..to).map(|x| (image.parse().unwrap(), y, x)));
            }
        }
        assert_eq!(drawn, expected, "{what}");
        // From the front, the head is up: the last slice is the first row.
        let front = said["drawn"]["-cor"].as_object().unwrap();
        let rows: BTreeSet<usize> = front.keys().map(|row| row.parse().unwrap()).collect();
        assert_eq!(rows, counted.iter().map(|one| one[1]).collect(), "{what}");
        let up = front.values().flat_map(|rows| rows.as_array().unwrap());
        let up: BTreeSet<usize> = up.map(|row| row[0].as_u64().unwrap() as usize).collect();
        let slices = counted.iter().map(|one| SLICES - 1 - one[0]);
        assert_eq!(up, slices.collect(), "{what}");
    }
    assert!(peaks >= 4, "{peaks}");
}

/// The two spots are apart from half of the smaller one on.
#[test]
fn what_is_apart_is_told() {
    let pet = Pet::new(|_, _| {});
    let pieces = |rule: &str| pet.ball([7.0, 9.0, 12.0], 24.0, rule)["pieces"].clone();
    assert_eq!(pieces("all"), 1);
    assert_eq!(pieces("0.5"), 1);
    assert_eq!(pieces("45p"), 2);
}

#[test]
fn without_all_of_it_there_is_no_number() {
    let whole = Pet::new(|_, _| {});
    let none = |pet: &Pet, at: [f64; 3], radius: f64, rule: &str| {
        let said = pet.ball(at, radius, rule);
        let none = said["none"].as_str().unwrap_or("").to_string();
        assert!(none.is_empty() || said.get("max").is_none(), "{said}");
        none
    };
    // Out by the last slice, by a side, and altogether; and right to it.
    for at in [[0.0, 8.5, 9.5], [7.0, 8.5, 0.5], [7.0, 90.0, 9.5]] {
        assert_eq!(none(&whole, at, 5.0, "all"), "outside", "{at:?}");
    }
    assert_eq!(none(&whole, [0.0, 8.5, 9.5], 1.6, "all"), "empty");
    let edge = whole.ball([0.0, 9.0, 10.0], 1.6, "all");
    assert_eq!(
        (&edge["count"], &edge["peak"]),
        (&Value::from(1), &Value::Null)
    );
    // Nothing gets there, and it says what it did not get to.
    let said = whole.ball([7.0, 9.0, 10.0], 15.0, "900");
    assert_eq!(
        (said["none"].as_str(), said["from"].as_f64()),
        (Some("empty"), Some(900.0))
    );
    // With a slice missing inside; the ball that does not get to it is right.
    let gap = Pet::new(|spec, slice| {
        if slice == 9 {
            spec.series_uid.clear();
        }
    });
    let at = [7.0, 9.0, 10.0];
    assert_eq!(none(&gap, at, 12.0, "41p"), "missing");
    let [some, same] = [&gap, &whole].map(|pet| pet.ball(at, 6.0, "all"));
    assert_eq!(
        (&some["count"], &some["mean"]),
        (&same["count"], &same["mean"])
    );
    // But the ball of its SUVpeak needs that slice.
    assert!(some["peak"].is_null() && same["peak"].is_f64());
}

/// Only of a PET whose SUV leaves no doubt, and only what the page asks.
#[test]
fn nothing_else_has_volumes() {
    let without = Pet::new(|spec, slice| {
        let mut plain = image("1", slice);
        std::mem::swap(&mut spec.extra_elements, &mut plain.extra_elements);
        let dose = Dose {
            weight: "",
            ..USUAL
        };
        dosed(spec, slice, &dose);
    });
    assert!(without.open.page().contains("data-nosuv"));
    assert_eq!(without.open.get("v/1/0/0/125/5/all").status, 404);
    let pet = Pet::new(|_, _| {});
    assert_eq!(pet.open.get("v/1/0/-0.5/125/5/all").status, 200);
    for wrong in [
        "v/1/0/0/125/5",
        "v/1/0/0/125/5/all/",
        "v/1/0/0/125/5/none",
        "v/1/0/0/125/0/all",
        "v/1/0/0/125/-5/all",
        "v/1/0/0/125/1e9/all",
        "v/1/0/0/125/99999/all",
        "v/1/0/0/125/nan/all",
        "v/1/--1/0/125/5/all",
        "v/1/+1/0/125/5/all",
        "v/1/1e2/0/125/5/all",
        "v/1/0//125/5/all",
        "v/1-all/0/0/125/5/all",
        "v/1-cor/0/0/125/5/all",
        "v/2/0/0/125/5/all",
        "v/01/0/0/125/5/all",
        "v/1/0/0/125/5/0p",
        "v/1/0/0/125/5/101p",
        "v/",
    ] {
        assert_eq!(pet.open.get(wrong).status, 404, "{wrong}");
    }
}

/// What the page is tried with: one that can be measured, and two that cannot.
fn folder(name: &str) -> TempDir {
    let dir = TempDir::new(name);
    let named = |spec: &mut ImageSpec, name: &str| {
        extra_text(spec, TAG_SERIES_DESCRIPTION, "LO", name);
    };
    write(&dir, 1, |spec, _| named(spec, "Cuerpo"));
    write(&dir, 2, |spec, slice| {
        let mut plain = image("2", slice);
        std::mem::swap(&mut spec.extra_elements, &mut plain.extra_elements);
        spec.modality = "CT".to_string();
        named(spec, "Torax");
    });
    // Slices at any distance: there is no grid.
    write(&dir, 3, |spec, slice| {
        named(spec, "Desigual");
        spec.ipp[2] = 100.0 + (slice * slice) as f64;
    });
    dir
}

#[test]
fn the_page_measures_them() {
    let dir = folder("viewer-volumes-page");
    run_page(Open::new(dir.path(), Language::Es), "viewer_volumes.mjs");
}

/// One that is drawn is moved, made larger and counted as it is wanted.
#[test]
fn the_page_changes_them() {
    let dir = folder("viewer-volumes-hands");
    run_page(
        Open::new(dir.path(), Language::Es),
        "viewer_volume_hands.mjs",
    );
}

/// In a small one both lines are nearly in the same place.
#[test]
fn a_ball_is_not_taken_for_what_is_counted() {
    let css = include_str!("../src/viewer/viewer.css");
    let [ball, counted] = ["#balls path {", "#outlines path {"].map(|of| {
        let (rule, _) = css.split_once(of).unwrap().1.split_once('}').unwrap();
        let colour = rule.split_once("stroke: ").unwrap().1;
        (
            colour.split_once(';').unwrap().0,
            rule.contains("dasharray"),
        )
    });
    assert_ne!(ball.0, counted.0);
    assert_eq!((ball.1, counted.1), (true, false));
}

/// In every language, with the definition of what is told.
#[test]
fn it_is_explained_in_every_language() {
    let dir = TempDir::new("viewer-volumes-words");
    write(&dir, 1, |_, _| {});
    let mut all = BTreeSet::new();
    for lang in [
        Language::En,
        Language::Es,
        Language::Fr,
        Language::De,
        Language::Pt,
        Language::It,
    ] {
        let page = Open::new(dir.path(), lang).page();
        let about = page.split_once("id=\"about-volumes\">").unwrap().1;
        let about = about.split_once("</p>").unwrap().0;
        let ball = if lang == Language::En {
            "12.4 mm"
        } else {
            "12,4 mm"
        };
        for part in ["SUVpeak", "SUVmean", "MTV", "TLG", "1 ml", ball] {
            assert!(about.contains(part), "{part}: {about}");
        }
        assert!(all.insert(about.to_string()));
    }
}
