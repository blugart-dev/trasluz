//! Saving what is seen: what the picture has, where, and what it never says. The
//! page is run by Node with a small imitation of a browser, which keeps what is
//! drawn: without Node this test does nothing, except in the CI.

mod common;

use common::color::{ColorSpec, picture};
use common::doctor::*;
use common::facts::*;
use common::viewer::*;
use common::*;
use trasluz::doctor::Language;

/// "Torax", ten slices without the seventh one, a PET of the same place, and an
/// image in colour.
#[test]
fn a_view_is_saved_without_saying_whose_it_is() {
    let dir = TempDir::new("viewer-saving");
    let place = |spec: &mut ImageSpec, name: &str| {
        extra_text(spec, (0x0020, 0x0052), "UI", "1.2.3.77.1");
        extra_text(spec, TAG_SERIES_DESCRIPTION, "LO", name);
        extra_text(spec, (0x0008, 0x0020), "DA", "20240305");
    };
    for slice in (0..12).filter(|slice| *slice != 7) {
        let mut spec = image("1", slice);
        spec.iop = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        place(&mut spec, "Torax");
        dir.write(&format!("A{slice:02}"), &image_bytes(&spec));
    }
    for slice in 0..12 {
        let mut spec = image("2", slice);
        spec.iop = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        dosed(&mut spec, slice, &USUAL);
        place(&mut spec, "Cuerpo");
        dir.write(&format!("B{slice:02}"), &image_bytes(&spec));
    }
    let colour = ColorSpec::new(6, 8, picture(6, 8, 1));
    dir.write("C", &colour.bytes());
    run_page(Open::new(dir.path(), Language::Es), "viewer_saving.mjs");
}
