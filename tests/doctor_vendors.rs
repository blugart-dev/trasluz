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

/// A parametric map holds its pixels as decimals, in an element of their own.
/// Trasluz does not read them, but there is nothing wrong with the file.
#[test]
fn an_image_of_decimal_numbers_is_not_corrupt() {
    for (element, vr, bytes) in [(0x0008, "OF", 4), (0x0009, "OD", 8)] {
        let mut spec = ct_slice(0, 1);
        spec.modality = "MR".to_string();
        let class = "1.2.840.10008.5.1.4.1.1.30";
        extra_text(&mut spec, (0x0008, 0x0016), "UI", class);
        let pixels = explicit_elem((0x7FE0, element), vr, &vec![0x3F; 24 * 20 * bytes]);
        let whole = image_bytes_with_tag_replacements(&spec, &[(TAG_PIXEL_DATA, pixels)]);
        let start = file_meta(TestSyntax::Explicit.transfer_syntax_uid()).len();
        let mut deflated = file_meta("1.2.840.10008.1.2.1.99");
        deflated.extend(deflate_stored(&whole[start..]));
        for file in [&whole, &deflated] {
            let dir = TempDir::new("vendors-decimals");
            dir.write("IM0", file);
            let json = doctor(dir.path());
            assert_eq!(problems(&json), ["notice unsupported_image"], "{vr}");
            assert_eq!(json["verdict_code"], "unchecked");
            let listed = series_json(dir.path());
            let reason = listed["skipped"][0]["reason"].as_str().unwrap();
            assert!(reason.contains("unsupported"), "{reason}");
            assert!(reason.contains("floating-point"), "{reason}");
        }
        // A part of it that is not there is still a loss.
        let dir = TempDir::new("vendors-decimals-cut");
        dir.write("IM0", &whole[..whole.len() - 100]);
        assert_eq!(problems(&doctor(dir.path())), ["defect truncated_files"]);
    }
}

/// A reconstructed SPECT says where it is inside the sequence of its detector, and
/// other makers in private elements. It is Trasluz that does not find it there.
#[test]
fn a_position_kept_in_another_place_is_not_said_to_be_missing() {
    let samples = (0..12 * 16 * 16).map(|at| 100 + at % 700).collect();
    let mut spec = ImageSpec::new("1.2.3.992.1", 16, 16, samples);
    spec.modality = "NM".to_string();
    spec.number_of_frames = Some(12);
    let kind = "ORIGINAL\\PRIMARY\\RECON TOMO\\EMISSION";
    tag_study_and_identity(&mut spec, STUDY, kind, "A^B", "ID-A");
    let place = [
        explicit_elem(TAG_IPP, "DS", b"-303.6\\-462.8\\1549.5"),
        explicit_elem(TAG_IOP, "DS", b"1\\0\\0\\0\\1\\0"),
    ];
    let detector = sequence_explicit((0x0054, 0x0022), &[item_defined(&place.concat())], false);
    spec.extra_elements.push(detector);
    let nothing = [TAG_IPP, TAG_IOP].map(|tag| (tag, Vec::new()));
    let dir = TempDir::new("vendors-spect");
    dir.write("IM0", &image_bytes_with_tag_replacements(&spec, &nothing));
    for lang in ["en", "es", "fr", "de", "pt", "it"] {
        let json = doctor_with(dir.path(), &["--lang", lang]);
        assert_eq!(problems(&json), ["notice no_geometry"]);
        let message = json["studies"][0]["series"][0]["issues"][0]["message"].to_string();
        assert!(message.contains("Trasluz"), "{message}");
    }
}

/// A radiograph is whole without a place in the patient.
#[test]
fn a_flat_image_is_left_out_of_the_series_without_an_error_of_parsing() {
    for missing in [TAG_IPP, TAG_IOP, TAG_PIXEL_SPACING] {
        let mut spec = ct_slice(0, 1);
        spec.modality = "DX".to_string();
        let dir = TempDir::new("vendors-flat");
        let bytes = image_bytes_with_tag_replacements(&spec, &[(missing, Vec::new())]);
        dir.write("IM0", &bytes);
        assert_healthy(&doctor(dir.path()));
        let listed = series_json(dir.path());
        let reason = listed["skipped"][0]["reason"].as_str().unwrap();
        assert!(!reason.contains("parse error"), "{reason}");
        assert!(
            reason.contains("without a place in the patient"),
            "{reason}"
        );
    }
}

/// Some programs compress the pixels, say so in the header, and leave the rest
/// written without the kind of each value, which the standard does not allow.
#[test]
fn a_data_set_written_in_another_way_than_it_says_is_not_corrupt() {
    let mut spec = ct_slice(0, 1);
    spec.syntax = TestSyntax::Implicit;
    spec.extra_elements = vec![implicit_elem((0x0020, 0x000D), STUDY.as_bytes())];
    let implicit = |tag: Tag| [&tag_bytes(tag)[..], &[0xFF; 4]].concat();
    let compressed = encapsulated_pixel_data(&[], &[rle_frame_for_spec(&spec, 0)]);
    // With a kind, the header of an element takes 4 bytes more.
    let pixels = [implicit(TAG_PIXEL_DATA), compressed[12..].to_vec()].concat();
    let rle = [metadata_dataset_bytes(&spec), pixels].concat();
    for (syntax, data_set) in [
        (TestSyntax::Rle, rle),
        (TestSyntax::Explicit, image_dataset_bytes(&spec)),
    ] {
        let header = file_meta(syntax.transfer_syntax_uid());
        // As in any real file, the first element is of group 0008.
        let first = implicit_elem((0x0008, 0x0008), b"ORIGINAL\\PRIMARY");
        let bytes = [header, first, data_set].concat();
        let dir = TempDir::new("vendors-implicit");
        dir.write("IM0", &bytes);
        let json = doctor(dir.path());
        assert_eq!(problems(&json), ["notice nonstandard_files"]);
        assert_eq!(json["summary"]["open_image_count"], 1);
        let series = &json["studies"][0]["series"][0];
        assert!(series["thumbnail_data_uri"].is_string());
        // The rest of the program refuses it, as before.
        let listed = series_json(dir.path());
        assert_eq!(listed["series"], serde_json::json!([]));
        // With a part of it lost, it is damaged as any other.
        dir.write("IM0", &bytes[..bytes.len() - 100]);
        assert_eq!(problems(&doctor(dir.path())), ["defect corrupt_files"]);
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
