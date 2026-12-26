//! The scripts of the page of the viewer, run by Node with a small imitation
//! of a browser. Without Node the test does nothing, except in the CI.

mod common;

use common::color::{ColorSpec, picture};
use common::doctor::*;
use common::viewer::*;
use common::*;
use trasluz::doctor::Language;

/// Bodies of different brightness, with an odd window in the middle one.
fn volume(dir: &TempDir) {
    const SLICES: usize = 30;
    for slice in 0..SLICES {
        let mut spec = image("1", slice);
        (spec.rows, spec.cols) = (12, 20);
        spec.samples = (0..240)
            .map(|p| (p * 7 + slice as i32 * 40) % 1600)
            .collect();
        let (center, width) = match slice {
            15 => ("-900", "60"),
            _ => ("-300", "1500"),
        };
        add_text(&mut spec, (0x0028, 0x1050), "DS", center);
        add_text(&mut spec, (0x0028, 0x1051), "DS", width);
        dir.write(&format!("CT{slice:02}"), &image_bytes(&spec));
    }
}

fn study() -> TempDir {
    let dir = TempDir::new("viewer-page");
    volume(&dir);
    let mut inverted = image("2", 0);
    inverted.modality = "XA".to_string();
    add_text(&mut inverted, (0x0028, 0x0004), "CS", "MONOCHROME1");
    dir.write("XA", &without_position(&inverted));
    let mut map = ColorSpec::new(10, 16, picture(10, 16, 1));
    map.modality = "CT".to_string();
    dir.write("MAP", &map.bytes());
    let mut ultrasound = cine(4);
    ultrasound.series.push('2');
    let aspect = explicit_elem((0x0028, 0x0034), "IS", b"2\\1");
    ultrasound.extra.push(aspect);
    dir.write("US", &ultrasound.bytes());
    // One is missing, and the page says so of this series only.
    for slice in [0, 1, 2, 3, 5, 6, 7] {
        let mut other = image("3", slice);
        other.modality = "MR".to_string();
        other.extra_elements.clear();
        let kind = "ORIGINAL\\PRIMARY";
        tag_study_and_identity(&mut other, "1.2.3.951", kind, "SOMEONE^ELSE", "ID2");
        dir.write(&format!("Z{slice}"), &image_bytes(&other));
    }
    dir
}

#[test]
fn the_page_does_what_it_says() {
    let dir = study();
    let open = Open::new(dir.path(), Language::Es);
    assert_eq!(open.series().len(), 5);
    if let Some(open) = run_page(open, "viewer_page.mjs") {
        open.wait();
    }
}
