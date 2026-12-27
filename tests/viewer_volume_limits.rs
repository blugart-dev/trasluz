//! Volumes of a PET at the ends of what can be asked for: the ball that is too
//! large, the spot of some voxels, and the one that has something brighter at its
//! side. The page is run by Node, as in `viewer_volumes.rs`.

mod common;
#[path = "common/counting.rs"]
mod counting;

use std::sync::atomic::{AtomicBool, Ordering};

use common::doctor::*;
use common::facts::*;
use common::viewer::*;
use common::*;
use counting::{MB, alone, within};
use serde_json::Value;
use trasluz::doctor::Language;

/// Of each side of the largest one, whose voxels are of 1 mm.
const SIDE: usize = 170;

/// A cube of slices of PET, with this in each point.
fn cube(
    dir: &TempDir,
    [series, side]: [usize; 2],
    mm: f64,
    dose: &Dose,
    name: &str,
    stored: impl Fn([usize; 3]) -> i32,
) {
    for slice in 0..side {
        let mut spec = image(&series.to_string(), slice);
        (spec.rows, spec.cols) = (side as u16, side as u16);
        spec.spacing = [mm, mm];
        spec.ipp = [0.0, 0.0, mm * slice as f64];
        spec.samples = (0..side * side)
            .map(|at| stored([slice, at / side, at % side]))
            .collect();
        dosed(&mut spec, slice, dose);
        spec.slope = 1.0;
        extra_text(&mut spec, TAG_SERIES_DESCRIPTION, "LO", name);
        dir.write(&format!("S{series}-{slice:03}"), &image_bytes(&spec));
    }
}

/// One voxel yes and one no, the worst there is to draw.
fn huge(dir: &TempDir, series: usize) {
    cube(dir, [series, SIDE], 1.0, &USUAL, "Enorme", |at| {
        1000 * (at.iter().sum::<usize>() % 2) as i32 + 1
    });
}

/// A ball in the middle of the largest one, whose first voxel is at 0 mm.
fn middle(radius: f64) -> String {
    let mm = SIDE / 2;
    format!("v/1/{mm}/{mm}/{mm}/{radius}/41p")
}

fn ask(open: &Open, radius: f64) -> Value {
    let route = middle(radius);
    let answer = open.get(&route);
    assert_eq!(answer.status, 200, "{route}");
    serde_json::from_slice(&answer.body).unwrap()
}

/// Some millions of voxels are measured with little memory, and the rest are not
/// begun: a ball may have as many as a file says.
#[test]
fn a_huge_ball_takes_little_memory() {
    let _alone = alone();
    let dir = TempDir::new("volume-huge");
    huge(&dir, 1);
    let open = Open::new(dir.path(), Language::En);
    // With the series in memory already.
    let small = ask(&open, 5.0);
    assert!(small["count"].as_u64().unwrap() > 200);
    // With the answer, that here has three numbers for each voxel, and that who asks
    // keeps twice.
    let answer = within(200 * MB, "two million voxels", || open.get(&middle(79.9)));
    let said: Value = serde_json::from_slice(&answer.body).unwrap();
    let ball = 4.0 / 3.0 * std::f64::consts::PI * 79.9_f64.powi(3);
    let part = said["count"].as_f64().unwrap() / ball;
    assert!((0.49..0.51).contains(&part), "{part}");
    // They touch by their edges.
    assert_eq!(said["pieces"], 1);
    let much = within(MB, "one with too many", || ask(&open, 84.0));
    assert_eq!(much["none"], "toomany");
    // Out of the images, that is what is said.
    assert_eq!(ask(&open, 400.0)["none"], "outside");
}

/// The images do not wait for a ball that takes some time.
#[test]
fn the_planes_go_on_meanwhile() {
    let _alone = alone();
    let dir = TempDir::new("volume-meanwhile");
    huge(&dir, 1);
    let open = Open::new(dir.path(), Language::En);
    ask(&open, 5.0);
    let is_over = AtomicBool::new(false);
    let seen = std::thread::scope(|scope| {
        scope.spawn(|| {
            ask(&open, 79.9);
            is_over.store(true, Ordering::SeqCst);
        });
        let mut seen = 0;
        while !is_over.load(Ordering::SeqCst) {
            let answer = open.get(&format!("i/1-cor/{}", seen % SIDE));
            assert_eq!(answer.status, 200);
            seen += usize::from(!is_over.load(Ordering::SeqCst));
        }
        seen
    });
    // Before, only those that were asked for before the ball itself.
    assert!(seen > 4, "{seen}");
}

#[test]
fn the_page_says_what_is_small_and_what_is_next_to_it() {
    let _alone = alone();
    let dir = TempDir::new("volume-page");
    // An animal of 300 g: eight voxels, and all of them half a cubic millimetre.
    let animal = Dose {
        weight: "0.3",
        dose: "10000000",
        ..USUAL
    };
    cube(&dir, [1, 24], 0.4, &animal, "Raton", |at| {
        match at.iter().all(|one| (11..13).contains(one)) {
            true => 20_000,
            false => 100,
        }
    });
    // Something dim, with something bright next to it.
    cube(
        &dir,
        [2, 20],
        4.0,
        &USUAL,
        "Vecino",
        |[_, _, col]| match col {
            0..=8 => 3000 + 50 * col as i32,
            _ => 30_000,
        },
    );
    huge(&dir, 3);
    run_page(
        Open::new(dir.path(), Language::Es),
        "viewer_volume_limits.mjs",
    );
}

/// What is said of each one, in every language and in its own words.
#[test]
fn it_is_said_in_every_language() {
    let _alone = alone();
    let dir = TempDir::new("volume-words");
    cube(&dir, [1, 12], 4.0, &USUAL, "Uno", |_| 100);
    let mut all = std::collections::BTreeSet::new();
    for lang in Language::ALL {
        let page = Open::new(dir.path(), lang).page();
        let (_, list) = page.split_once(" id=\"volumes-list\"").unwrap();
        let (list, _) = list.split_once('>').unwrap();
        let above = attribute(list, "data-above").unwrap();
        assert!(
            above.contains("SUVpeak") && above.contains("SUVmax"),
            "{above}"
        );
        assert!(all.insert(above));
        assert!(all.insert(attribute(list, "data-toomany").unwrap()));
    }
}
