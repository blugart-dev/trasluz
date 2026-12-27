//! Values that are small in themselves, as those of a map of diffusion in mm²/s:
//! none of them is written as "0". The page is run by Node with a small imitation
//! of a browser: without Node this test does nothing, except in the CI.

mod common;

use common::doctor::*;
use common::facts::*;
use common::viewer::*;
use common::*;
use trasluz::doctor::Language;

const TAG_REFERENCE: Tag = (0x0020, 0x0052);

#[test]
fn a_small_value_is_not_written_as_nothing() {
    let dir = TempDir::new("viewer-small");
    let diffusion: fn(i32) -> i32 = |pixel| 600 + pixel * 37 % 48 * 16;
    let either_side: fn(i32) -> i32 = |pixel| if pixel % 2 == 0 { 10 } else { 30 };
    for (series, name, slope, intercept, stored) in [
        // In mm²/s, and in m²/s.
        ("1", "Difusion", 1e-6, 0.0, diffusion),
        ("2", "Metros", 1e-12, 0.0, diffusion),
        ("3", "Permeabilidad", 1e-4, 0.0, |pixel| 37 + pixel * 6),
        ("4", "Fraccion", 1.0 / 4095.0, 0.0, |pixel| 1700 + pixel * 9),
        // Half below zero and half above: its mean is nothing but rounding.
        ("5", "Cambio", 1e-4, -0.002, either_side),
        ("6", "Torax", 1.0, -1000.0, |pixel| 900 + pixel),
        ("7", "Cuentas", 0.0, 0.0, diffusion),
    ] {
        for slice in 0..12 {
            let mut spec = image(series, slice);
            spec.iop = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
            spec.samples = (0..48).map(stored).collect();
            extra_text(&mut spec, TAG_REFERENCE, "UI", "1.2.3.77.1");
            extra_text(&mut spec, TAG_SERIES_DESCRIPTION, "LO", name);
            match name {
                "Torax" => {}
                // A PET in a unit of its own, without SUV.
                "Cuentas" => {
                    let units = Dose {
                        units: "CNTS",
                        ..USUAL
                    };
                    dosed(&mut spec, slice, &units);
                }
                _ => spec.modality = "MR".to_string(),
            }
            (spec.slope, spec.intercept) = match name {
                "Cuentas" => (1e-6, 0.0),
                _ => (slope, intercept),
            };
            dir.write(&format!("S{series}-{slice:02}"), &image_bytes(&spec));
        }
    }
    run_page(Open::new(dir.path(), Language::Es), "viewer_small.mjs");
}
