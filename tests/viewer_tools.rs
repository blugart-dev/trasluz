//! The tools of the page for who works with images, run by Node with a small
//! imitation of a browser. Without Node the test does nothing, except in the CI.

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
    let dir = TempDir::new("viewer-tools");
    for slice in 0..12 {
        let mut spec = image("1", slice);
        (spec.rows, spec.cols) = (12, 20);
        spec.samples = (0..240)
            .map(|p| (p * 7 + slice as i32 * 40) % 1600)
            .collect();
        extra_text(&mut spec, (0x0028, 0x1050), "DS", "-300");
        extra_text(&mut spec, (0x0028, 0x1051), "DS", "1500");
        extra_text(&mut spec, (0x0008, 0x0020), "DA", "20240229");
        described(&mut spec, "Torax 1.0");
        dir.write(&format!("CT{slice:02}"), &image_bytes(&spec));

        for (series, name, weight) in [("2", "Cuerpo", "70"), ("3", "Sin dosis", "")] {
            let mut spec = image(series, slice);
            // Up to an uptake of 9.
            spec.samples = (0..48)
                .map(|p| (p * 353 + slice as i32 * 700) % 2500)
                .collect();
            dosed(&mut spec, slice, &Dose { weight, ..USUAL });
            described(&mut spec, name);
            dir.write(&format!("PT{series}{slice:02}"), &image_bytes(&spec));
        }
    }
    let mut ultrasound = ultrasound(
        100,
        120,
        &[
            region([10, 20, 109, 79], 1, 3, [0.02, 0.01]),
            region([10, 80, 109, 99], 3, 4, [1.0, 1.0]),
            region([20, 21, 31, 27], 1, 3, [0.05, 0.05]),
        ],
    );
    ultrasound.series.push('4');
    ultrasound.frames = 5;
    let pixels = (0..5 * 36_000).map(|at| (at / 36_000 * 40) as u8 + 20);
    ultrasound.stored = Stored::Native(pixels.collect());
    let text = explicit_elem(TAG_SERIES_DESCRIPTION, "LO", b"Eco con escala");
    ultrasound.extra.insert(0, text);
    dir.write("US1", &ultrasound.bytes());
    let mut plain = cine(9);
    plain.series.push('5');
    dir.write("US2", &plain.bytes());
    dir
}

#[test]
fn a_professional_finds_what_is_needed() {
    let dir = study();
    run_page(Open::new(dir.path(), Language::Es), "viewer_tools.mjs");
}
