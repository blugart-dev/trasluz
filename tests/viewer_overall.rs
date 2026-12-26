//! The view of a whole PET, from the front and from the side.

mod common;

use common::viewer::*;
use common::*;
use trasluz::doctor::Language;

const SLICES: usize = 14;
const ROWS: usize = 6;
const COLS: usize = 8;

/// What there is in a place of the body, counting from the right, the front
/// and the feet of the person.
fn body(right: usize, front: usize, feet: usize) -> i32 {
    ((right * 131 + front * 57 + feet * 211) * 37 % 900) as i32 + 10
}

/// Each slice has its own scale, as those of a PET.
fn slope(feet: usize) -> f64 {
    0.5 + feet as f64 * 0.25
}

/// Lying on the back or on the front, and stored from the head or from the
/// feet: it is the same body.
fn pet(prone: bool, modality: &str, without: &[usize]) -> TempDir {
    let dir = TempDir::new("overall");
    for feet in (0..SLICES).filter(|feet| !without.contains(feet)) {
        let mut spec = image("1", feet);
        spec.modality = modality.to_string();
        (spec.rows, spec.cols) = (ROWS as u16, COLS as u16);
        spec.samples = (0..ROWS * COLS)
            .map(|at| {
                let (row, col) = (at / COLS, at % COLS);
                match prone {
                    true => body(COLS - 1 - col, ROWS - 1 - row, feet),
                    false => body(col, row, feet),
                }
            })
            .collect();
        spec.spacing = [2.0, 2.0];
        (spec.slope, spec.intercept) = (slope(feet), 0.0);
        spec.ipp = [0.0, 0.0, feet as f64 * 3.0];
        if prone {
            spec.iop = [-1.0, 0.0, 0.0, 0.0, -1.0, 0.0];
            spec.instance_number = 100 - feet as i32;
        }
        dir.write(&format!("IM{feet:02}"), &image_bytes(&spec));
    }
    dir
}

fn value(picture: &Picture, row: usize, col: usize) -> f64 {
    let raw = f64::from(picture.samples[row * picture.width + col]);
    raw * picture.slope + picture.intercept
}

fn view(open: &Open, at: usize) -> Picture {
    let answer = open.get(&format!("i/1-all/{at}"));
    assert_eq!(answer.status, 200, "view {at}");
    Picture::new(&answer.body)
}

/// The head up, and the right of the person on the left, as if they were in
/// front. From the side, the front is on the left.
#[test]
fn it_shows_the_highest_value_behind_each_point() {
    let highest = |values: &mut dyn Iterator<Item = i32>, feet: usize| {
        f64::from(values.max().unwrap()) * slope(feet)
    };
    for (prone, without) in [
        (false, &[][..]),
        (true, &[]),
        (false, &[4, 5]),
        (true, &[9]),
    ] {
        let dir = pet(prone, "PT", without);
        let open = Open::new(dir.path(), Language::En);
        let [front, side] = [0, 1].map(|at| view(&open, at));
        assert_eq!((front.width, front.height), (COLS, SLICES));
        assert_eq!((side.width, side.height), (ROWS, SLICES));
        for picture in [&front, &side] {
            assert_eq!((picture.row_mm, picture.col_mm), (3.0, 2.0));
            // Things at different depths are together: it is not for measuring.
            assert!(!picture.measurable && !picture.color && !picture.inverted);
            assert!(picture.low < picture.high);
        }
        for row in 0..SLICES {
            let feet = SLICES - 1 - row;
            let missing = without.contains(&feet);
            for col in 0..COLS {
                let mut depth = (0..ROWS).map(|front| body(col, front, feet));
                let expected = if missing {
                    0.0
                } else {
                    highest(&mut depth, feet)
                };
                let found = value(&front, row, col);
                assert!(
                    (found - expected).abs() < 0.1,
                    "front {row} {col}: {found} {expected}"
                );
            }
            for col in 0..ROWS {
                let mut depth = (0..COLS).map(|right| body(right, col, feet));
                let expected = if missing {
                    0.0
                } else {
                    highest(&mut depth, feet)
                };
                let found = value(&side, row, col);
                assert!(
                    (found - expected).abs() < 0.1,
                    "side {row} {col}: {found} {expected}"
                );
            }
        }
        assert_eq!(open.get("i/1-all/2").status, 404);
        assert_eq!(open.get("i/2-all/0").status, 404);
        assert_eq!(open.get("i/01-all/0").status, 404);
    }
}

/// In a CT the bones would hide everything, and a few slices are not a body.
#[test]
fn only_a_pet_of_many_slices_has_it() {
    let few: Vec<usize> = (3..SLICES).collect();
    let mut standing = TempDir::new("overall-side");
    for slice in 0..SLICES {
        let mut spec = image("1", slice);
        spec.modality = "PT".to_string();
        spec.iop = [0.0, 1.0, 0.0, 0.0, 0.0, -1.0];
        spec.ipp = [slice as f64, 0.0, 0.0];
        standing.write(&format!("IM{slice:02}"), &image_bytes(&spec));
    }
    let leaning = std::mem::replace(&mut standing, TempDir::new("overall-lean"));
    for slice in 0..SLICES {
        let mut spec = image("1", slice);
        spec.modality = "PT".to_string();
        spec.ipp = [0.0, slice as f64 * 0.5, slice as f64];
        standing.write(&format!("IM{slice:02}"), &image_bytes(&spec));
    }
    for (name, dir, offered) in [
        ("pet", pet(false, "PT", &[]), true),
        ("ct", pet(false, "CT", &[]), false),
        ("few", pet(false, "PT", &few), false),
        ("from the side", leaning, false),
        ("leaning", standing, false),
    ] {
        let open = Open::new(dir.path(), Language::En);
        let page = open.page();
        assert_eq!(page.contains("value=\"1-all\""), offered, "{name}");
        let expected = if offered { 200 } else { 404 };
        assert_eq!(open.get("i/1-all/0").status, expected, "{name}");
        assert_eq!(open.series().len(), 1, "{name}");
    }
}

/// Neither with one that has changed nor with one that is not there: it would
/// be the body of two people, or a hole that nobody explains.
#[test]
fn it_is_not_made_of_images_that_were_not_checked() {
    let dir = pet(false, "PT", &[]);
    let open = Open::new(dir.path(), Language::En);
    let bytes = std::fs::read(dir.path().join("IM03")).unwrap();
    std::fs::write(dir.path().join("IM07"), &bytes).unwrap();
    assert_eq!(open.get("i/1-all/0").status, 500);
    std::fs::remove_file(dir.path().join("IM07")).unwrap();
    assert_eq!(open.get("i/1-all/1").status, 500);
}

#[test]
fn the_page_offers_it() {
    let dir = pet(false, "PT", &[4]);
    run_page(Open::new(dir.path(), Language::Es), "viewer_overall.mjs");
}
