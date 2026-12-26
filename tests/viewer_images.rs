//! What the page gets of each image: its shape, its window and that it is the
//! one that was checked.

mod common;

use common::color::{ColorSpec, picture};
use common::doctor::*;
use common::viewer::*;
use common::*;
use trasluz::doctor::Language;

/// A radiograph that does not say where it is, with one more element.
fn radiograph(tag: Tag, vr: &str, text: &str) -> Vec<u8> {
    let mut spec = image("1", 0);
    spec.modality = "XA".to_string();
    add_text(&mut spec, tag, vr, text);
    without_position(&spec)
}

fn ultrasound(tag: Tag, vr: &str, text: &str) -> Vec<u8> {
    let mut spec = cine(2);
    spec.extra.push(explicit_elem(tag, vr, text.as_bytes()));
    spec.bytes()
}

/// Pixels that are not square keep their shape, even in images that do not
/// say where they are. That is not a scale to measure with.
#[test]
fn pixels_that_are_not_square_keep_their_shape() {
    const ASPECT: Tag = (0x0028, 0x0034);
    const DETECTOR: Tag = (0x0018, 0x1164);
    let mut spec = image("1", 0);
    (spec.modality, spec.spacing) = ("XA".to_string(), [0.4, 0.2]);
    let removed = [TAG_IPP, TAG_IOP].map(|tag| (tag, Vec::new()));
    let with_spacing = image_bytes_with_tag_replacements(&spec, &removed);
    for (name, shape, bytes) in [
        ("colour", 2.0, ultrasound(ASPECT, "IS", "2\\1")),
        ("colour, spaces", 0.75, ultrasound(ASPECT, "IS", " 3\\4 ")),
        ("grey", 2.0, radiograph(ASPECT, "IS", "2\\1")),
        ("detector", 3.0, radiograph(DETECTOR, "DS", "0.3\\0.1")),
        ("spacing", 2.0, with_spacing),
        // Nonsense is as if it were not there.
        ("zero", 1.0, radiograph(ASPECT, "IS", "0\\1")),
        ("negative", 1.0, radiograph(ASPECT, "IS", "-2\\-1")),
        ("absurd", 1.0, radiograph(ASPECT, "IS", "100000\\1")),
        ("one number", 1.0, radiograph(ASPECT, "IS", "2")),
        ("text", 1.0, radiograph(ASPECT, "IS", "wide")),
        ("infinite", 1.0, radiograph(DETECTOR, "DS", "inf\\1")),
        ("nothing", 1.0, radiograph(ASPECT, "IS", "")),
    ] {
        let dir = TempDir::new("viewer-shape");
        dir.write("IM0", &bytes);
        let open = Open::new(dir.path(), Language::En);
        let picture = open.picture(1, 0);
        let found = picture.row_mm / picture.col_mm;
        assert!((found - shape).abs() < 1e-9, "{name}: {found}");
        assert!(!picture.measurable, "{name}");
    }
}

/// The previews of the report have it too.
#[test]
fn previews_keep_the_shape_of_the_pixels() {
    let dir = TempDir::new("doctor-shape");
    let mut spec = ColorSpec::new(40, 40, picture(40, 40, 1));
    let aspect = explicit_elem((0x0028, 0x0034), "IS", b"2\\1");
    spec.extra.push(aspect);
    dir.write("US1", &spec.bytes());
    let json = doctor(dir.path());
    let uri = json["studies"][0]["series"][0]["thumbnail_data_uri"].clone();
    let png = uri.as_str().unwrap().split_once(',').unwrap().1;
    let (width, height, _) = mcp::decode_png_rgb(&mcp::decode_base64(png));
    assert_eq!(height, 2 * width);
}
