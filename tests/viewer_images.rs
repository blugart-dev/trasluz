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

fn with_window(slice: usize, center: &str, width: &str) -> ImageSpec {
    let mut spec = image("1", slice);
    add_text(&mut spec, (0x0028, 0x1050), "DS", center);
    add_text(&mut spec, (0x0028, 0x1051), "DS", width);
    spec
}

/// The same window for a whole volume, and not that of the one that is shown
/// first: it may ask for something odd.
#[test]
fn a_volume_has_one_window_and_an_odd_slice_does_not_choose_it() {
    let dir = TempDir::new("viewer-windows");
    for slice in 0..9 {
        let spec = match slice {
            4 => with_window(slice, "-600", "60"),
            _ => with_window(slice, "-500", "1000"),
        };
        dir.write(&format!("IM{slice}"), &image_bytes(&spec));
    }
    let open = Open::new(dir.path(), Language::En);
    for slice in [4, 0, 8, 1] {
        let picture = open.picture(1, slice);
        assert_eq!((picture.low, picture.high), (-1000.0, 0.0), "{slice}");
        assert_eq!(picture.samples[0] as usize, slice * 100);
    }
    // Without those of the slices that can no longer be read.
    let open = Open::new(dir.path(), Language::En);
    std::fs::remove_file(dir.path().join("IM3")).unwrap();
    std::fs::write(dir.path().join("IM6"), b"nothing").unwrap();
    assert_eq!(open.picture(1, 4).low, -1000.0);
    assert_eq!(open.get("i/1/3").status, 500);
}

/// Loose images may have nothing to do with each other.
#[test]
fn loose_images_have_a_window_each() {
    let dir = TempDir::new("viewer-loose");
    for slice in 0..3 {
        let center = ["-980", "-900", "-800"][slice];
        let mut spec = with_window(slice, center, "40");
        spec.modality = "DX".to_string();
        dir.write(&format!("IM{slice}"), &without_position(&spec));
    }
    let open = Open::new(dir.path(), Language::En);
    let lows = [0, 1, 2].map(|slice| open.picture(1, slice).low);
    assert_eq!(lows, [-1000.0, -920.0, -820.0]);
}

/// A colour image of a CT is a map or a screenshot: it has no densities.
#[test]
fn only_images_with_densities_have_the_windows_of_a_ct() {
    let dir = TempDir::new("viewer-ct");
    dir.write("CT1", &image_bytes(&image("1", 0)));
    let mut spec = ColorSpec::new(8, 8, picture(8, 8, 1));
    spec.modality = "CT".to_string();
    dir.write("CT2", &spec.bytes());
    let open = Open::new(dir.path(), Language::En);
    let offered: Vec<bool> = open
        .series()
        .iter()
        .map(|(_, attributes)| attributes.contains("data-ct"))
        .collect();
    let color = [1, 2].map(|series| open.picture(series, 0).color);
    assert_eq!(offered, color.map(|color| !color));
    assert!(color.contains(&true) && color.contains(&false));
}

/// A disc with another study, whose files have the same names: its images are
/// not those of the page, even if they are of the same size.
#[test]
fn images_that_were_not_checked_are_not_shown() {
    let copy = |number: i32, path: &std::path::Path| {
        for slice in 0..3 {
            let mut spec = image("1", slice);
            spec.samples.iter_mut().for_each(|value| *value += number);
            std::fs::write(path.join(format!("IM{slice}")), image_bytes(&spec)).unwrap();
        }
    };
    let dir = TempDir::new("viewer-swapped");
    copy(0, dir.path());
    let open = Open::new(dir.path(), Language::En);
    assert_eq!(open.picture(1, 1).samples[0], 100);
    copy(1, dir.path());
    let statuses = [2, 1, 0].map(|slice| open.get(&format!("i/1/{slice}")).status);
    assert_eq!(statuses, [500, 200, 500]);
    // That one was still in memory: it is the one that was checked.
    assert_eq!(open.picture(1, 1).samples[0], 100);
    // The right disc is back.
    copy(0, dir.path());
    assert_eq!(open.picture(1, 2).samples[0], 200);

    let zip = |number: i32| {
        let folder = TempDir::new("viewer-swapped-zip");
        copy(number, folder.path());
        let files = [0, 1, 2].map(|slice| {
            let name = format!("IM{slice}");
            let bytes = std::fs::read(folder.path().join(&name)).unwrap();
            (name, bytes)
        });
        let entries = files
            .each_ref()
            .map(|(name, bytes)| (name.as_str(), &bytes[..], ZipMethod::Deflate));
        zip_bytes(&entries)
    };
    let packed = TempDir::new("viewer-swapped-packed");
    let path = packed.write("study.zip", &zip(0));
    let open = Open::new(&path, Language::En);
    packed.write("study.zip", &zip(1));
    assert_eq!(open.get("i/1/0").status, 500);
}

/// Deflated files are made whole in memory, so that the last frame does not
/// cost all of them. The page must not notice.
#[test]
fn many_frames_of_a_deflated_file_are_the_same() {
    const DEFLATED: &str = "1.2.840.10008.1.2.1.99";
    let deflated = |plain: &[u8]| {
        let start = file_meta(TS_EXPLICIT_LE).len();
        let mut file = file_meta(DEFLATED);
        file.extend(deflate_stored(&plain[start..]));
        file
    };
    let mut grey = image("1", 0);
    grey.modality = "XA".to_string();
    grey.number_of_frames = Some(7);
    grey.pixel_representation = 1;
    grey.samples = (0..7 * 48).map(|p| p * 90 % 4000 - 2000).collect();
    let mut odd = ColorSpec::new(3, 3, (0..5 * 27).collect());
    odd.frames = 5;
    let aspect = explicit_elem((0x0028, 0x0034), "IS", b"2\\1");
    odd.extra.push(aspect);
    for (name, frames, plain) in [
        ("grey", 7, without_position(&grey)),
        ("colour", 5, odd.bytes()),
        ("one", 1, image_bytes(&image("1", 0))),
    ] {
        let seen = [plain.clone(), deflated(&plain)].map(|bytes| {
            let dir = TempDir::new("viewer-deflated");
            dir.write("IM0", &bytes);
            let open = Open::new(dir.path(), Language::En);
            assert_eq!(count(&open.series()[0].1), frames, "{name}");
            // Not in order.
            [frames - 1, 0, frames / 2].map(|at| open.get(&format!("i/1/{at}")).body)
        });
        assert!(seen[0][0].len() > HEAD, "{name}");
        assert_eq!(seen[0], seen[1], "{name}");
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
