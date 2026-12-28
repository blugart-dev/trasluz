//! Healthy files of other makers that the check called damaged, or said
//! something untrue of. Each one is a synthetic file with what those had.

mod common;

use common::cli::series_json;
use common::doctor::*;
use common::*;

const ROWS: usize = 60;
const COLS: usize = 1280;
const FRAMES: usize = 5;
const STUDY: &str = "1.2.3.990";

/// The projections of a tomosynthesis: a breast from the left, and nothing but
/// zeros from its edge to the end of each row. The edge comes and goes from one to
/// the next. The pixels start at a multiple of 512 bytes, and so does every row.
fn projections() -> Vec<u8> {
    let edge = |frame: usize, row: usize| 844 + 9 * row + 260 * (1 - frame % 2);
    let samples = (0..FRAMES * ROWS * COLS)
        .map(|at| {
            let (frame, row, col) = (at / COLS / ROWS, at / COLS % ROWS, at % COLS);
            let inside = col < edge(frame, row);
            i32::from(inside) * (300 + ((at * 31 + row * 17) % 400) as i32)
        })
        .collect();
    let mut spec = ImageSpec::new("1.2.3.990.1", ROWS as u16, COLS as u16, samples);
    spec.modality = "MG".to_string();
    spec.number_of_frames = Some(FRAMES as u32);
    tag_study_and_identity(&mut spec, STUDY, "ORIGINAL\\PRIMARY", "A^B", "ID-A");
    let nothing = [TAG_IPP, TAG_IOP, TAG_PIXEL_SPACING].map(|tag| (tag, Vec::new()));
    let start = |bytes: &[u8]| bytes.len() - FRAMES * ROWS * COLS * 2;
    let bare = start(&image_bytes_with_tag_replacements(&spec, &nothing));
    // A comment, whose header takes 8 bytes, moves the pixels to where they have to be.
    let filler = (bare + 8).next_multiple_of(512) - bare - 8;
    extra_text(&mut spec, (0x0020, 0x4000), "LT", &"x".repeat(filler));
    let bytes = image_bytes_with_tag_replacements(&spec, &nothing);
    assert_eq!(start(&bytes) % 512, 0);
    bytes
}

/// Where every row ends at a sector, that zeros end there says nothing. In some
/// row the edge of the breast is at one too, and there is breast in the frames of
/// before and after.
#[test]
fn a_black_background_up_to_the_end_of_the_rows_is_not_lost_data() {
    let dir = TempDir::new("vendors-projections");
    dir.write("IM0", &projections());
    assert_healthy(&doctor(dir.path()));
}

#[test]
fn a_lost_sector_is_noticed_where_rows_end_at_sectors() {
    let bytes = projections();
    let row =
        |frame: usize, row: usize| bytes.len() - (FRAMES * ROWS - frame * ROWS - row) * COLS * 2;
    // Within a row, and two whole rows.
    for (start, len) in [(row(2, 30) + 512, 512), (row(2, 30), 4 * COLS)] {
        let mut hurt = bytes.clone();
        hurt[start..start + len].fill(0);
        let dir = TempDir::new("vendors-projections-hurt");
        dir.write("IM0", &hurt);
        let json = doctor(dir.path());
        assert_eq!(problems(&json), ["defect lost_data"], "{len}");
        assert_eq!(json["studies"][0]["series"][0]["issues"][0]["count"], 1);
    }
}

/// Slice `z` of a CT, as the image `number` of its series.
fn ct_slice(z: usize, number: usize) -> ImageSpec {
    let samples = (0..24 * 20)
        .map(|at| ((at * 37 + z * 101) % 900 + 100) as i32)
        .collect();
    let place = [-10.0, -12.0, 2.0 * z as f64];
    let mut spec = slice_spec("1.2.3.991.1", 24, 20, samples, place);
    spec.instance_number = number as i32;
    spec.intercept = -1024.0;
    tag_study_and_identity(&mut spec, STUDY, "ORIGINAL\\PRIMARY", "A^B", "ID-A");
    let uid = format!("1.2.3.991.2.{number}");
    extra_text(&mut spec, (0x0008, 0x0018), "UI", &uid);
    extra_text(&mut spec, (0x0008, 0x0032), "TM", "113000");
    spec
}

/// A CT of 40 slices where some are twice, the second time as another image: with
/// its own number and identifier, and written a moment later.
fn with_repeated(repeated: &[usize]) -> TempDir {
    let dir = TempDir::new("vendors-repeated");
    let mut number = 0;
    for z in 0..40 {
        for _ in 0..1 + usize::from(repeated.contains(&z)) {
            number += 1;
            let mut spec = ct_slice(z, number);
            let time = format!("1130{:02}.{}", number / 10, number % 10);
            extra_text(&mut spec, (0x0008, 0x0033), "TM", &time);
            dir.write(&format!("IM{number:03}"), &image_bytes(&spec));
        }
    }
    dir
}

#[test]
fn a_slice_sent_again_with_another_number_is_not_another_series() {
    let all: Vec<usize> = (0..40).collect();
    for repeated in [&[7][..], &[10, 20], &[3, 4, 11, 20, 21, 39], &all] {
        let dir = with_repeated(repeated);
        let json = doctor(dir.path());
        assert_eq!(problems(&json), ["info duplicate_slices"], "{repeated:?}");
        let series = json["studies"][0]["series"].as_array().unwrap();
        assert_eq!(series.len(), 1);
        assert_eq!(series[0]["duplicate_slices"], repeated.len());
        assert_eq!(series[0]["readable_image_count"], 40);
        let listed = series_json(dir.path());
        assert_eq!(listed["series"].as_array().unwrap().len(), 1, "{listed}");
        assert_eq!(listed["series"][0]["slices"], 40);
    }
}

/// Where other images differ, those that are equal are of other moments too.
#[test]
fn equal_slices_of_two_moments_stay_in_both() {
    let dir = TempDir::new("vendors-two-moments");
    for number in 1..=80 {
        let (moment, z) = ((number - 1) / 40, (number - 1) % 40);
        let mut spec = ct_slice(z, number);
        if z < 3 {
            spec.samples.fill(0);
        } else {
            spec.samples[5] += moment as i32;
        }
        dir.write(&format!("IM{number:03}"), &image_bytes(&spec));
    }
    let listed = series_json(dir.path());
    let series = listed["series"].as_array().unwrap();
    let slices: Vec<_> = series.iter().map(|one| &one["slices"]).collect();
    assert_eq!(slices, [40, 40]);
}
