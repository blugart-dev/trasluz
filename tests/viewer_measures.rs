//! Several measurements of an image, areas, and the place of a slice, run by
//! Node with a small imitation of a browser. Without Node the test does nothing,
//! except in the CI.

mod common;

use common::color::Stored;
use common::doctor::*;
use common::facts::*;
use common::viewer::*;
use common::*;
use trasluz::doctor::Language;

fn described(spec: &mut ImageSpec, text: &str) {
    extra_text(spec, TAG_SERIES_DESCRIPTION, "LO", text);
}

fn study() -> TempDir {
    let dir = TempDir::new("viewer-measures");
    for slice in 0..12 {
        let mut spec = image("1", slice);
        (spec.rows, spec.cols) = (40, 50);
        spec.spacing = [0.8, 0.5];
        spec.samples = (0..2000)
            .map(|at| (at % 50 * 37 + at / 50 * 91 + slice as i32 * 13) % 1500)
            .collect();
        spec.ipp[2] = slice as f64 * 2.5 - 7.5;
        spec.slice_thickness = Some(2.5);
        described(&mut spec, "Torax");
        dir.write(&format!("CT{slice:02}"), &image_bytes(&spec));

        let mut spec = image("2", slice);
        spec.samples = (0..48)
            .map(|p| (p * 353 + slice as i32 * 700) % 2500)
            .collect();
        dosed(&mut spec, slice, &USUAL);
        described(&mut spec, "Cuerpo");
        dir.write(&format!("PT{slice:02}"), &image_bytes(&spec));
    }
    let mut parts = ultrasound(
        100,
        120,
        &[
            region([10, 20, 109, 79], 1, 3, [0.02, 0.01]),
            region([10, 80, 109, 99], 3, 4, [1.0, 1.0]),
            region([20, 21, 31, 27], 1, 3, [0.05, 0.05]),
        ],
    );
    parts.series.push('4');
    let mut film = cine(9);
    film.series.push('5');
    // Larger than what any screen shows.
    let mut large = ultrasound(8, 5000, &[region([0, 0, 4999, 7], 1, 3, [0.02, 0.01])]);
    large.series.push('6');
    for (name, spec, text) in [
        ("US1", &mut parts, "Eco con escala"),
        ("US2", &mut film, "Pelicula"),
        ("US3", &mut large, "Grande"),
    ] {
        let text = explicit_elem(TAG_SERIES_DESCRIPTION, "LO", &pad_even(text.into(), b' '));
        spec.extra.insert(0, text);
        // Those of one image would go together in the list.
        if spec.frames == 1 {
            let Stored::Native(pixels) = &mut spec.stored else {
                unreachable!()
            };
            pixels.extend(pixels.clone());
            spec.frames = 2;
        }
        dir.write(name, &spec.bytes());
    }
    let mut radiograph = image("7", 0);
    radiograph.modality = "DX".to_string();
    radiograph.intercept = 0.0;
    radiograph.samples = (0..48).map(|p| (p * 353) % 2500).collect();
    described(&mut radiograph, "Radiografia");
    dir.write("DX", &without_position(&radiograph));
    dir
}

#[test]
fn an_image_is_measured_in_several_ways() {
    let dir = study();
    run_page(Open::new(dir.path(), Language::Es), "viewer_measures.mjs");
}

/// What the page is told of a slice of a series with these directions.
fn first(label: &str, change: impl Fn(&mut ImageSpec, usize)) -> Picture {
    let dir = TempDir::new(label);
    for slice in 0..4 {
        let mut spec = image("1", slice);
        change(&mut spec, slice);
        dir.write(&format!("IM{slice}"), &image_bytes(&spec));
    }
    Open::new(dir.path(), Language::En).picture(1, 0)
}

/// How far the slice is from the origin of the scanner, across it, and towards
/// where. Worked out by hand.
#[test]
fn the_place_of_a_slice_is_right_in_any_orientation() {
    const ANATOMICAL_ORIENTATION: Tag = (0x0010, 0x2210);
    // Thirty degrees.
    let (sin, cos) = (0.5, 0.75_f64.sqrt());
    let lying = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let from_the_side = [0.0, 1.0, 0.0, 0.0, 0.0, -1.0];
    let from_the_front = [1.0, 0.0, 0.0, 0.0, 0.0, -1.0];
    let leaning = [1.0, 0.0, 0.0, 0.0, cos, -sin];
    for (name, iop, ipp, letters, mm) in [
        ("lying", lying, [-90.0, -80.0, 123.5], "H", 123.5),
        ("lower", lying, [-90.0, -80.0, -40.25], "F", 40.25),
        ("the left", from_the_side, [33.0, -80.0, 100.0], "L", 33.0),
        ("the right", from_the_side, [-33.0, -80.0, 100.0], "R", 33.0),
        ("the back", from_the_front, [-90.0, 12.0, 100.0], "P", 12.0),
        (
            "the front",
            from_the_front,
            [-90.0, -12.0, 100.0],
            "A",
            12.0,
        ),
        // Across it is [0, sin, cos]: 20 * 0.5 + 100 * 0.8660254.
        ("leaning", leaning, [5.0, 20.0, 100.0], "HP", 96.602_54),
        ("the middle", lying, [-90.0, -80.0, 0.0], "", 0.0),
    ] {
        let normal = [
            iop[1] * iop[5] - iop[2] * iop[4],
            iop[2] * iop[3] - iop[0] * iop[5],
            iop[0] * iop[4] - iop[1] * iop[3],
        ];
        // Whichever is the first of the series.
        let picture = first("measures-place", |spec, slice| {
            spec.iop = iop;
            let far = slice as f64 * 500.0;
            spec.ipp = std::array::from_fn(|axis| ipp[axis] + normal[axis] * far);
        });
        let last = first("measures-place", |spec, slice| {
            spec.iop = iop;
            let far = slice as f64 * -500.0;
            spec.ipp = std::array::from_fn(|axis| ipp[axis] + normal[axis] * far);
        });
        let places = [picture.position, last.position];
        let near = places
            .into_iter()
            .flatten()
            .find(|(said, far)| said.as_deref() == Some(letters) && (far - mm).abs() < 1e-3);
        assert!(near.is_some(), "{name}: not {letters} {mm}");
    }

    // Front and back are others in an animal: only the number, with its sign.
    let dog = first("measures-animal", |spec, slice| {
        extra_text(spec, ANATOMICAL_ORIENTATION, "CS", "QUADRUPED");
        spec.ipp[2] = slice as f64 - 20.0;
    });
    assert_eq!(dog.position, Some((None, -20.0)));
}

#[test]
fn the_thickness_is_that_of_the_file_if_it_says_one() {
    for (said, expected) in [(Some(1.25), Some(1.25)), (Some(0.0), None), (None, None)] {
        let picture = first("measures-thick", |spec, _| spec.slice_thickness = said);
        assert_eq!(picture.thickness, expected, "{said:?}");
        assert!(picture.areas);
    }
    // Without a place in the body, it is not a slice.
    let dir = study();
    let open = Open::new(dir.path(), Language::En);
    for (series, attributes) in open.series() {
        let picture = open.picture(series, 0);
        let is_flat = ["Eco", "Pelicula", "Grande", "Radiografia"]
            .iter()
            .any(|name| attributes.contains(name));
        assert_eq!(picture.position.is_none(), is_flat, "{attributes}");
        assert!(!is_flat || picture.thickness.is_none(), "{attributes}");
        assert_eq!(picture.areas, !attributes.contains("Grande"));
    }
}
