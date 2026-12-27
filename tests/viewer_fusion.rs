//! A PET in colour over a CT: over which ones it may be, and that each pixel has
//! the value of its place in the patient. The page is run by Node with a small
//! imitation of a browser: without Node that test does nothing, except in the CI.

mod common;

use common::doctor::*;
use common::facts::*;
use common::viewer::*;
use common::*;
use serde_json::Value;
use trasluz::doctor::Language;

const TAG_REFERENCE: Tag = (0x0020, 0x0052);
const REFERENCE: &str = "1.2.3.77.1";
const LYING: [f64; 6] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];

/// A series of slices, not at the same points as the other ones.
#[derive(Clone)]
struct Block {
    size: [usize; 3],
    /// Between columns, rows and slices.
    mm: [f64; 3],
    first: [f64; 3],
    iop: [f64; 6],
    /// From a slice to the next one.
    step: [f64; 3],
    missing: Vec<usize>,
}

fn ct() -> Block {
    Block {
        size: [24, 20, 14],
        mm: [0.9, 1.1, 2.5],
        first: [-11.0, -9.0, 100.0],
        iop: LYING,
        step: [0.0, 0.0, 2.5],
        missing: Vec::new(),
    }
}

/// It does not get to all the sides of the CT, and goes out of it by others.
fn pet() -> Block {
    Block {
        size: [7, 6, 12],
        mm: [4.0, 4.0, 3.27],
        first: [-8.3, -12.1, 95.2],
        iop: LYING,
        step: [0.0, 0.0, 3.27],
        missing: Vec::new(),
    }
}

/// Values that nothing in the program could guess.
fn stored([col, row, slice]: [usize; 3]) -> i32 {
    ((col * 7919 + row * 104_729 + slice * 1_299_709 + 17) % 9973) as i32
}

impl Block {
    fn spec(&self, series: usize, slice: usize) -> ImageSpec {
        let [cols, rows, _] = self.size;
        let mut spec = image(&series.to_string(), slice);
        (spec.rows, spec.cols) = (rows as u16, cols as u16);
        spec.spacing = [self.mm[1], self.mm[0]];
        spec.samples = (0..rows * cols)
            .map(|at| stored([at % cols, at / cols, slice]))
            .collect();
        spec.iop = self.iop;
        spec.ipp = std::array::from_fn(|axis| self.first[axis] + self.step[axis] * slice as f64);
        spec
    }

    fn write(&self, dir: &TempDir, series: usize, change: impl Fn(&mut ImageSpec, usize)) {
        for slice in (0..self.size[2]).filter(|slice| !self.missing.contains(slice)) {
            let mut spec = self.spec(series, slice);
            change(&mut spec, slice);
            dir.write(&format!("S{series}-{slice:02}"), &image_bytes(&spec));
        }
    }
}

fn refer(spec: &mut ImageSpec) {
    extra_text(spec, TAG_REFERENCE, "UI", REFERENCE);
}

/// A PET whose slices have other scales: 2, 3, 4… Bq/ml for each unit.
fn as_pet(spec: &mut ImageSpec, slice: usize) {
    refer(spec);
    dosed(spec, slice, &USUAL);
}

/// The two, in one study and told from one point.
fn pair(ct: &Block, pet: &Block) -> (Open, TempDir) {
    let dir = TempDir::new("viewer-fusion");
    ct.write(&dir, 1, |spec, _| refer(spec));
    pet.write(&dir, 2, as_pet);
    (Open::new(dir.path(), Language::En), dir)
}

/// What the page gets: the value of the file and that of the colour.
struct Over {
    size: [usize; 2],
    own: Vec<f32>,
    smooth: Vec<f64>,
    step: f64,
    window: [f64; 2],
    unit: String,
}

fn over(open: &Open, route: &str) -> Over {
    let answer = open.get(route);
    assert_eq!(answer.status, 200, "{route}");
    let (head, rest) = answer.body.split_at(HEAD);
    let head: Vec<f64> = head
        .chunks(8)
        .map(|eight| f64::from_le_bytes(eight.try_into().unwrap()))
        .collect();
    let (more, pixels) = rest.split_at(head[12] as usize);
    let more: Value = serde_json::from_slice(more).unwrap();
    let count = (head[0] * head[1]) as usize;
    let (own, smooth) = pixels.split_at(4 * count);
    assert_eq!(smooth.len(), 2 * count);
    let own = own.chunks(4);
    let smooth = smooth.chunks(2);
    Over {
        size: [head[0] as usize, head[1] as usize],
        own: own
            .map(|four| f32::from_le_bytes(four.try_into().unwrap()))
            .collect(),
        smooth: smooth
            .map(|two| f64::from(u16::from_le_bytes([two[0], two[1]])) * head[4] + head[5])
            .collect(),
        step: head[4],
        window: [head[7], head[8]],
        unit: more["unit"].as_str().unwrap().to_string(),
    }
}

fn places(open: &Open, name: &str) -> Vec<Vec<f64>> {
    serde_json::from_slice(&open.get(&format!("p/{name}")).body).unwrap()
}

/// SUV for each Bq/ml, from the first slice of the PET alone.
fn suv(open: &Open) -> f64 {
    let first = places(open, "2")[0][2];
    // Whichever end is the first.
    let slice = if (first - pet().first[2]).abs() < 1e-6 {
        0.0
    } else {
        11.0
    };
    open.picture(2, 0).slope / (2.0 + slice)
}

/// At each pixel of each image of the CT, from the place that the page thinks it
/// has: the nearest value of the PET, and the one between the eight around, both
/// worked out here from how the files were made.
fn check_every_pixel(open: &Open, pet: &Block, factor: f64) -> [usize; 2] {
    let value = |at: [usize; 3]| f64::from(stored(at)) * (2.0 + at[2] as f64) * factor;
    let (mut inside, mut outside) = (0, 0);
    for name in ["1", "1-cor", "1-sag"] {
        for (at, place) in places(open, name).iter().enumerate() {
            let under = Picture::new(&open.get(&format!("i/{name}/{at}")).body);
            let over = over(open, &format!("f/2/{name}/{at}"));
            assert_eq!(over.size, [under.width, under.height], "{name}/{at}");
            for y in 0..under.height {
                for x in 0..under.width {
                    let point: [f64; 3] = std::array::from_fn(|axis| {
                        let across = place[3 + axis] * (x as f64 + 0.5) / under.width as f64;
                        let down = place[6 + axis] * (y as f64 + 0.5) / under.height as f64;
                        // In points of the PET, which lies straight.
                        (place[axis] + across + down - pet.first[axis]) / pet.mm[axis]
                    });
                    let pixel = y * under.width + x;
                    let last = pet.size.map(|side| side as f64 - 1.0);
                    let is_in = (0..3).all(|a| point[a] > -0.5 && point[a] < last[a] + 0.5);
                    let near = point.map(|one| one.round().max(0.0) as usize);
                    if !is_in || pet.missing.contains(&near[2]) {
                        assert!(over.own[pixel].is_nan(), "{name}/{at} {x},{y}: {point:?}");
                        outside += 1;
                        continue;
                    }
                    inside += 1;
                    let own = value(near);
                    let got = f64::from(over.own[pixel]);
                    assert!(
                        (got - own).abs() <= own * 1e-6,
                        "{name}/{at} {x},{y}: {got} {own}"
                    );
                    // Without the slices that are missing.
                    let (mut sum, mut all) = (0.0, 0.0);
                    for corner in 0..8 {
                        let far: [usize; 3] = std::array::from_fn(|axis| corner >> axis & 1);
                        let (mut weight, mut at) = (1.0, [0; 3]);
                        for axis in 0..3 {
                            let here = point[axis].clamp(0.0, last[axis]);
                            let part = here - here.floor();
                            weight *= if far[axis] == 1 { part } else { 1.0 - part };
                            at[axis] = here.floor() as usize + far[axis];
                        }
                        if weight > 0.0 && !pet.missing.contains(&at[2]) {
                            sum += weight * value(at);
                            all += weight;
                        }
                    }
                    let error = (over.smooth[pixel] - sum / all).abs();
                    assert!(error <= 0.501 * over.step, "{name}/{at} {x},{y}: {error}");
                }
            }
        }
    }
    [inside, outside]
}

#[test]
fn each_pixel_has_the_pet_of_its_place() {
    let pet = pet();
    let (open, _dir) = pair(&ct(), &pet);
    let factor = suv_of_the_folder();
    let [inside, outside] = check_every_pixel(&open, &pet, factor);
    assert!(inside > 5000 && outside > 2000, "{inside} {outside}");
    let some = over(&open, "f/2/1/5");
    assert_eq!((some.window, some.unit.as_str()), ([0.0, 7.0], "SUVbw"));
}

/// The same for any pair that is made here.
fn suv_of_the_folder() -> f64 {
    let dir = TempDir::new("viewer-fusion-suv");
    ct().write(&dir, 1, |spec, _| refer(spec));
    pet().write(&dir, 2, as_pet);
    suv(&Open::new(dir.path(), Language::En))
}

/// Nothing is made up where a slice of the PET is missing, nor where the CT is
/// between two of its slices.
#[test]
fn a_gap_of_the_pet_has_no_colour() {
    let mut pet = pet();
    pet.missing = vec![4];
    let (open, _dir) = pair(&ct(), &pet);
    check_every_pixel(&open, &pet, suv_of_the_folder());
    // The slice of the CT at the place of that one: 95.2 + 4 * 3.27 is 108.28.
    let places = places(&open, "1");
    let at = places.iter().position(|place| place[2] == 107.5).unwrap();
    assert!(
        over(&open, &format!("f/2/1/{at}"))
            .own
            .iter()
            .all(|one| one.is_nan())
    );
}

/// With the scanner of the CT tilted, or its slices seen from the front, it is
/// still the same place.
#[test]
fn it_is_in_its_place_over_any_slices() {
    let (sin, cos) = 15.0_f64.to_radians().sin_cos();
    let factor = suv_of_the_folder();
    let mut tilted = ct();
    tilted.iop = [1.0, 0.0, 0.0, 0.0, cos, -sin];
    let (open, _dir) = pair(&tilted, &pet());
    check_every_pixel(&open, &pet(), factor);
}

/// One point that shines, in one place of the patient, and what is seen of it in
/// the three planes: its middle is there, and not half a pixel away.
#[test]
fn a_spot_is_where_it_is() {
    let pet = pet();
    let spot = [3, 3, 5];
    let place: [f64; 3] = std::array::from_fn(|a| pet.first[a] + pet.mm[a] * spot[a] as f64);
    let dir = TempDir::new("viewer-fusion-spot");
    ct().write(&dir, 1, |spec, _| refer(spec));
    pet.write(&dir, 2, |spec, slice| {
        as_pet(spec, slice);
        let shines = |at: usize| slice == spot[2] && at == spot[1] * pet.size[0] + spot[0];
        spec.samples = (0..spec.samples.len())
            .map(|at| if shines(at) { 9000 } else { 0 })
            .collect();
    });
    let open = Open::new(dir.path(), Language::En);
    for name in ["1", "1-cor", "1-sag"] {
        // The image that is nearest to it.
        let places = places(&open, name);
        let normal = |plane: &[f64]| {
            let (a, d) = (&plane[3..6], &plane[6..9]);
            (0..3)
                .position(|axis| a[axis] == 0.0 && d[axis] == 0.0)
                .unwrap()
        };
        let through = normal(&places[0]);
        let far = |plane: &Vec<f64>| (plane[through] - place[through]).abs();
        let at = (0..places.len())
            .min_by(|&a, &b| far(&places[a]).total_cmp(&far(&places[b])))
            .unwrap();
        let over = over(&open, &format!("f/2/{name}/{at}"));
        let [width, height] = over.size;
        let (mut all, mut middle) = (0.0, [0.0; 2]);
        for (pixel, value) in over.smooth.iter().enumerate() {
            if over.own[pixel].is_nan() {
                continue;
            }
            let part = [
                ((pixel % width) as f64 + 0.5) / width as f64,
                ((pixel / width) as f64 + 0.5) / height as f64,
            ];
            all += value;
            middle = [0, 1].map(|i| middle[i] + part[i] * value);
        }
        for axis in (0..3).filter(|axis| *axis != through) {
            let plane = &places[at];
            let seen =
                plane[axis] + (plane[3 + axis] * middle[0] + plane[6 + axis] * middle[1]) / all;
            let error = (seen - place[axis]).abs();
            // A tenth of a pixel of the PET. Half of one would be 2 mm.
            assert!(error < 0.4, "{name}, axis {axis}: {error} mm");
        }
    }
}

fn offered(open: &Open, series: usize) -> Vec<Value> {
    let all = open.series();
    let (_, attributes) = all.iter().find(|(one, _)| *one == series).unwrap();
    let list = attribute(attributes, "data-over");
    list.map_or(Vec::new(), |list| serde_json::from_str(&list).unwrap())
}

/// Only of one study, one point of reference and one person without a doubt.
#[test]
fn it_only_goes_over_what_is_in_the_same_place() {
    type Change = fn(&mut ImageSpec);
    let cases: [(&str, Change, bool); 7] = [
        ("good", |_| {}, true),
        (
            "another point",
            |spec| {
                spec.extra_elements.clear();
                tag_study_and_identity(spec, STUDY, "ORIGINAL\\PRIMARY", "SECRET^NAME", "ID");
                extra_text(spec, TAG_REFERENCE, "UI", "1.2.3.77.2");
            },
            false,
        ),
        (
            "no point",
            |spec| {
                spec.extra_elements.clear();
                tag_study_and_identity(spec, STUDY, "ORIGINAL\\PRIMARY", "SECRET^NAME", "ID");
            },
            false,
        ),
        (
            "another study",
            |spec| {
                spec.extra_elements.clear();
                tag_study_and_identity(spec, "1.2.3.951", "ORIGINAL\\PRIMARY", "SECRET^NAME", "ID");
                refer(spec);
            },
            false,
        ),
        (
            "another person",
            |spec| {
                spec.extra_elements.clear();
                tag_study_and_identity(spec, STUDY, "ORIGINAL\\PRIMARY", "OTHER^PERSON", "ID-2");
                refer(spec);
            },
            false,
        ),
        ("a resonance", |spec| spec.modality = "MR".to_string(), true),
        (
            "another PET",
            |spec| spec.modality = "PT".to_string(),
            false,
        ),
    ];
    for (name, change, fits) in cases {
        let dir = TempDir::new("viewer-fusion-which");
        ct().write(&dir, 1, |spec, _| {
            refer(spec);
            change(spec);
        });
        pet().write(&dir, 2, |spec, slice| {
            as_pet(spec, slice);
            extra_text(spec, TAG_SERIES_DESCRIPTION, "LO", "Whole body");
        });
        let open = Open::new(dir.path(), Language::En);
        let all = open.series();
        // The name is also in what goes over the other one.
        let is_pet = |attributes: &str| {
            attribute(attributes, "data-about").is_some_and(|about| about.contains("Whole body"))
        };
        let of = |pet: bool| all.iter().find(|(_, one)| is_pet(one) == pet).unwrap().0;
        let (under, pet) = (of(false), of(true));
        let list = offered(&open, under);
        assert_eq!(list.len(), usize::from(fits), "{name}: {list:?}");
        if fits {
            assert_eq!(list[0][0], pet.to_string());
            assert!(list[0][1].as_str().unwrap().ends_with("Whole body"));
            assert_eq!(open.get(&format!("f/{pet}/{under}/3")).status, 200);
        }
        assert!(offered(&open, pet).is_empty(), "{name}");
        // Of the same person or not, the page does not ask: the place is what the
        // program can tell by itself.
        if !fits && name != "another person" {
            assert_eq!(
                open.get(&format!("f/{pet}/{under}/3")).status,
                404,
                "{name}"
            );
        }
        for wrong in [
            format!("f/{under}/{pet}/3"),
            format!("f/{pet}/{pet}/3"),
            format!("f/{pet}/{under}/99"),
            format!("f/{pet}/{under}-all/0"),
            format!("f/9/{under}/3"),
            format!("f/{pet}/f/{pet}/{under}/3"),
            format!("f/{pet}"),
        ] {
            assert_eq!(open.get(&wrong).status, 404, "{name}: {wrong}");
        }
    }
}

#[test]
fn the_page_puts_one_over_the_other() {
    let dir = TempDir::new("viewer-fusion-page");
    for (number, name) in [(1, "Torax"), (3, "Otro")] {
        ct().write(&dir, number, |spec, _| {
            if number == 1 {
                refer(spec);
            }
            extra_text(spec, TAG_SERIES_DESCRIPTION, "LO", name);
        });
    }
    pet().write(&dir, 2, |spec, slice| {
        as_pet(spec, slice);
        extra_text(spec, TAG_SERIES_DESCRIPTION, "LO", "Cuerpo");
    });
    run_page(Open::new(dir.path(), Language::Es), "viewer_fusion.mjs");
}

/// Where a slice of the PET is missing, or it does not get, the image has no
/// colour, as where nothing is taken up: the page has to say which one it is.
#[test]
fn the_page_says_where_there_is_no_pet() {
    let dir = TempDir::new("viewer-fusion-none");
    let named = |spec: &mut ImageSpec, name: &str| {
        refer(spec);
        extra_text(spec, TAG_SERIES_DESCRIPTION, "LO", name);
    };
    let mut straight = ct();
    // One of its own, at 112.5 mm.
    straight.missing = vec![5];
    straight.write(&dir, 1, |spec, _| named(spec, "Torax"));
    let (sin, cos) = 15.0_f64.to_radians().sin_cos();
    let mut tilted = ct();
    tilted.iop = [1.0, 0.0, 0.0, 0.0, cos, -sin];
    tilted.write(&dir, 3, |spec, _| named(spec, "Inclinado"));
    // All around the CT, up to 119.7 mm, and without the slice at 108.28 mm.
    let mut pet = pet();
    pet.size = [12, 12, 11];
    pet.first = [-20.0, -20.0, 85.39];
    pet.missing = vec![7];
    pet.write(&dir, 2, as_pet);
    let open = Open::new(dir.path(), Language::Es);
    let gap = |route: &str| {
        let answer = open.get(route);
        assert_eq!(answer.status, 200, "{route}");
        let body = answer.body;
        let length = f64::from_le_bytes(body[HEAD - 8..HEAD].try_into().unwrap());
        let more: Value = serde_json::from_slice(&body[HEAD..HEAD + length as usize]).unwrap();
        more["gap"].as_bool().unwrap()
    };
    // "Inclinado" has one image more, and is the first.
    for (at, place) in places(&open, "2").iter().enumerate() {
        let is_missing = place[2] == 107.5;
        assert_eq!(gap(&format!("f/3/2/{at}")), is_missing, "{}", place[2]);
    }
    assert!(gap("f/3/2-cor/3") && gap("f/3/2-sag/3"));
    run_page(open, "viewer_no_pet.mjs");
}

/// In every language, and not the same words for the two reasons.
#[test]
fn it_is_said_in_every_language() {
    let mut pet = pet();
    pet.missing = vec![4];
    let dir = TempDir::new("viewer-fusion-words");
    ct().write(&dir, 1, |spec, _| refer(spec));
    pet.write(&dir, 2, as_pet);
    let mut all = std::collections::BTreeSet::new();
    for lang in [
        Language::En,
        Language::Es,
        Language::Fr,
        Language::De,
        Language::Pt,
        Language::It,
    ] {
        let page = Open::new(dir.path(), lang).page();
        let (_, scale) = page.split_once(" id=\"scale\"").unwrap();
        let (scale, _) = scale.split_once('>').unwrap();
        for name in ["data-gap", "data-far", "data-part"] {
            let text = attribute(scale, name).unwrap();
            let expected = if lang == Language::Fr { "TEP" } else { "PET" };
            assert!(text.contains(expected), "{name}: {text}");
            assert!(all.insert(text), "{name} is there twice");
        }
    }
}
