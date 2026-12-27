//! The volumes of a PET, drawn over the CT that it goes over: that they are the same
//! ones as in the PET alone. The page is run by Node, as in `viewer_volumes.rs`.

mod common;

use common::doctor::*;
use common::facts::*;
use common::viewer::*;
use common::*;
use trasluz::doctor::Language;

const TAG_REFERENCE: Tag = (0x0020, 0x0052);
/// Of the PET, between columns, rows and slices, and its first point.
const PET_MM: [f64; 3] = [3.9, 4.1, 3.27];
const PET_FIRST: [f64; 3] = [-40.0, -35.0, 100.0];
const PET_SIZE: [usize; 3] = [22, 20, 16];
/// And of the CT, that ends before by some sides and goes out by others.
const CT_MM: [f64; 3] = [1.7, 1.9, 2.5];
const CT_FIRST: [f64; 3] = [-32.3, -41.7, 104.1];
const CT_SIZE: [usize; 3] = [44, 40, 14];

/// A spot at a side of the middle, and a little of everything.
fn uptake([col, row, slice]: [usize; 3]) -> i32 {
    let at = [col, row, slice];
    let square: f64 = (0..3)
        .map(|axis| ((at[axis] as f64 - [12.4, 8.2, 8.3][axis]) * PET_MM[axis]).powi(2))
        .sum();
    let noise = (col * 7919 + row * 104_729 + slice * 1_299_709 + 17) % 97;
    ((9000.0 * (-square / 150.0).exp() + noise as f64) * 30.0 / (2.0 + slice as f64)) as i32
}

struct Block {
    size: [usize; 3],
    mm: [f64; 3],
    first: [f64; 3],
}

fn write(
    dir: &TempDir,
    series: usize,
    name: &str,
    block: &Block,
    change: impl Fn(&mut ImageSpec, usize),
) {
    let [cols, rows, slices] = block.size;
    for slice in 0..slices {
        let mut spec = image(&series.to_string(), slice);
        (spec.rows, spec.cols) = (rows as u16, cols as u16);
        spec.spacing = [block.mm[1], block.mm[0]];
        spec.samples = (0..rows * cols)
            .map(|at| uptake([at % cols, at / cols, slice]))
            .collect();
        spec.ipp = block.first;
        spec.ipp[2] += block.mm[2] * slice as f64;
        extra_text(&mut spec, TAG_REFERENCE, "UI", "1.2.3.77.1");
        extra_text(&mut spec, TAG_SERIES_DESCRIPTION, "LO", name);
        change(&mut spec, slice);
        dir.write(&format!("S{series}-{slice:02}"), &image_bytes(&spec));
    }
}

#[test]
fn a_ball_over_the_ct_is_that_of_the_pet() {
    let dir = TempDir::new("viewer-volume-fusion");
    let pet = Block {
        size: PET_SIZE,
        mm: PET_MM,
        first: PET_FIRST,
    };
    let ct = Block {
        size: CT_SIZE,
        mm: CT_MM,
        first: CT_FIRST,
    };
    write(&dir, 1, "Torax", &ct, |_, _| {});
    write(&dir, 2, "Cuerpo", &pet, |spec, slice| {
        dosed(spec, slice, &USUAL);
    });
    // With the scanner of the CT tilted.
    let (sin, cos) = 15.0_f64.to_radians().sin_cos();
    write(&dir, 3, "Inclinado", &ct, |spec, _| {
        spec.iop = [1.0, 0.0, 0.0, 0.0, cos, -sin];
    });
    // Without its weight there is no SUV.
    let weightless = Dose {
        weight: "",
        ..USUAL
    };
    write(&dir, 4, "Sin peso", &pet, |spec, slice| {
        dosed(spec, slice, &weightless);
    });
    run_page(
        Open::new(dir.path(), Language::Es),
        "viewer_volume_fusion.mjs",
    );
}
