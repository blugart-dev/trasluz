//! Colour series through the CLI and the MCP server: any frame of a cine, in
//! the order of the exam, whatever else the series holds.

mod common;

use common::color::{ColorSpec, Stored, picture};
use common::*;
use serde_json::{Value, json};
use trasluz::dicom::parse_dicom;
use trasluz::error::Error;

const UID: &str = "1.2.3.800.1";

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("tests/fixtures/color/{name}")).expect("read a fixture")
}

/// A cine with these streams of `tests/fixtures/color`, and its pixels.
fn cine(names: &[&str]) -> (ColorSpec, Vec<Vec<u8>>) {
    let index = String::from_utf8(fixture("index.txt")).expect("text");
    let line = index
        .lines()
        .find(|line| line.split(' ').next() == Some(names[0]))
        .expect("a vector with this name");
    let fields: Vec<&str> = line.split(' ').collect();
    let read = |kind: &str| {
        names
            .iter()
            .map(|name| fixture(&format!("{name}.{kind}")))
            .collect()
    };
    let (rows, cols) = (fields[2].parse(), fields[3].parse());
    let spec = ColorSpec::encapsulated(
        rows.expect("rows"),
        cols.expect("columns"),
        fields[1],
        read("bin"),
    );
    (spec.photometric(fields[4]), read("raw"))
}

fn run(args: &[&str]) -> Result<Vec<u8>, String> {
    let args: Vec<String> = args.iter().map(ToString::to_string).collect();
    let output = cli::trasluz(&args);
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

/// Width, height and pixels of a slice drawn by the CLI.
fn drawn(dir: &TempDir, uid: &str, index: usize) -> Result<(u32, u32, Vec<u8>), String> {
    let out = TempDir::new("color-series-out");
    let file = cli::dir_arg(&out.path().join("slice.png"));
    let (study, index) = (cli::dir_arg(dir.path()), index.to_string());
    run(&[
        "slice", &study, "--series", uid, "--plane", "axial", "--index", &index, "--window", "0,1",
        "--out", &file,
    ])?;
    Ok(mcp::decode_png_rgb(
        &std::fs::read(file).expect("the picture"),
    ))
}

fn probe(dir: &TempDir, uid: &str, slice: usize) -> Value {
    let (study, voxel) = (cli::dir_arg(dir.path()), format!("0,0,{slice}"));
    let out = run(&["probe", &study, "--series", uid, "--voxel", &voxel]).expect("probe");
    serde_json::from_slice(&out).expect("JSON")
}

/// The first pixel of every slice.
fn colors(dir: &TempDir, uid: &str, slices: usize) -> Vec<Value> {
    (0..slices)
        .map(|slice| probe(dir, uid, slice)["channels"].clone())
        .collect()
}

/// A picture of a single colour.
fn flat(rows: usize, cols: usize, rgb: [u8; 3], number: i32) -> ColorSpec {
    let mut spec = ColorSpec::new(rows, cols, rgb.repeat(rows * cols));
    spec.number = number;
    spec
}

/// The same picture, at a place of the body.
fn placed(mut spec: ColorSpec, position: &str) -> ColorSpec {
    spec.extra = vec![
        explicit_elem(TAG_IPP, "DS", position.as_bytes()),
        explicit_elem(TAG_IOP, "DS", b"1\\0\\0\\0\\1\\0"),
        explicit_elem(TAG_PIXEL_SPACING, "DS", b"2\\1"),
    ];
    spec
}

fn listed(dir: &TempDir) -> Vec<Value> {
    let listing = cli::series_json(dir.path());
    listing["series"].as_array().expect("series").clone()
}

fn warns(series: &Value, words: &str) -> bool {
    series["warnings"].to_string().contains(words)
}

#[test]
fn any_frame_of_a_compressed_cine_is_rendered() {
    for names in [
        ["dct_420_rgb", "dct_restarts", "dct_444_ybr_full_422"],
        ["lossless_6", "lossless_scans", "lossless_1"],
        ["jls_ilv2_near0", "jls_ilv0_near0", "jls_ilv1_near0_flat"],
    ] {
        let (spec, pixels) = cine(&names);
        let dir = TempDir::new("color-series-cine");
        dir.write("CINE", &spec.bytes());
        let mut session = mcp::Session::start(dir.path());
        session.initialize();
        let args = |index: usize| json!({"directory": ".", "series_uid": UID, "plane": "axial", "index": index});
        for frame in [2, 0, 1] {
            let expected = (
                u32::from(spec.cols),
                u32::from(spec.rows),
                pixels[frame].clone(),
            );
            let result = session.call_tool("render_slice", args(frame));
            mcp::assert_ok(&result, names[frame]);
            let (_, png) = mcp::content_png(&result);
            assert!(
                mcp::decode_png_rgb(&png) == expected,
                "MCP {}",
                names[frame]
            );
            let cli = drawn(&dir, UID, frame).expect("it is drawn");
            assert!(cli == expected, "CLI {}", names[frame]);
        }
        mcp::assert_tool_error(&session.call_tool("render_slice", args(3)));
        session.finish();
    }
}

#[test]
fn colour_images_follow_their_instance_number() {
    let dir = TempDir::new("color-series-order");
    // The names say another order, as they do on ultrasound discs.
    for (name, number) in [("A", 10), ("B", 2), ("C", 1)] {
        dir.write(name, &flat(4, 6, [number as u8, 0, 0], number).bytes());
    }
    assert_eq!(
        colors(&dir, UID, 3),
        [json!([1, 0, 0]), json!([2, 0, 0]), json!([10, 0, 0])]
    );
}

#[test]
fn colour_images_of_several_sizes_are_separate_groups() {
    let dir = TempDir::new("color-series-sizes");
    dir.write("A", &flat(4, 6, [30, 0, 0], 3).bytes());
    dir.write("B", &flat(8, 6, [20, 0, 0], 2).bytes());
    dir.write("C", &flat(4, 6, [10, 0, 0], 1).bytes());
    let series = listed(&dir);
    assert_eq!(series.len(), 2, "{series:?}");
    let expected = [
        (4, "6x4", vec![json!([10, 0, 0]), json!([30, 0, 0])]),
        (8, "6x8", vec![json!([20, 0, 0])]),
    ];
    for (one, (rows, size, pixels)) in series.iter().zip(expected) {
        assert_eq!(one["rows"], json!(rows));
        assert_eq!(one["slices"], json!(pixels.len()));
        let description = one["description"].as_str().expect("description");
        assert!(description.contains(size), "{description}");
        let uid = one["uid"].as_str().expect("uid");
        assert!(uid.starts_with(UID) && uid != UID, "{uid}");
        assert_eq!(colors(&dir, uid, pixels.len()), pixels);
    }
    // The UID of the files no longer names one group.
    let error = drawn(&dir, UID, 0).expect_err("which one?");
    assert!(error.contains("split into several"), "{error}");
    assert_eq!(error.matches(&format!("{UID}#")).count(), 2, "{error}");
}

#[test]
fn a_colour_picture_does_not_hide_the_grey_slices_of_its_series() {
    let dir = TempDir::new("color-series-mixed");
    for at in 0..3 {
        let position = [0.0, 0.0, f64::from(at) * 2.0];
        let spec = mcp::explicit_spec(UID, 4, 6, vec![at; 24], [1.0, 1.0], position);
        dir.write(&format!("G{at}"), &image_bytes(&spec));
    }
    let mut dose = flat(5, 5, [9, 8, 7], 1);
    dose.modality = "CT".to_string();
    dir.write("A", &dose.bytes());
    let series = listed(&dir);
    assert_eq!(series.len(), 2, "{series:?}");
    let (color, grey): (Vec<&Value>, Vec<&Value>) =
        series.iter().partition(|one| one["color"] == json!(true));
    assert_eq!(grey[0]["slices"], json!(3));
    assert_eq!(grey[0]["spacing_mm"], json!([2.0, 1.0, 1.0]));
    assert_ne!(grey[0]["uid"], color[0]["uid"]);
    let uid = color[0]["uid"].as_str().expect("uid");
    assert_eq!(colors(&dir, uid, 1), [json!([9, 8, 7])]);
    let uid = grey[0]["uid"].as_str().expect("uid");
    assert_eq!(probe(&dir, uid, 2)["value"], json!(2.0));
}

#[test]
fn a_damaged_picture_does_not_hide_the_others_but_is_told() {
    let dir = TempDir::new("color-series-damaged");
    let (mut spec, pixels) = cine(&["dct_420_rgb", "dct_restarts"]);
    dir.write("study/A", &spec.bytes());
    let Stored::Fragments(bot, fragments) = &mut spec.stored else {
        unreachable!()
    };
    bot.clear();
    fragments[1].truncate(60);
    dir.write("study/B", &spec.bytes());
    let mut session = mcp::Session::start(dir.path());
    session.initialize();
    let list = session.call_tool("list_series", json!({"directory": "study"}));
    let listing = mcp::content_json(&list);
    let series = &listing["series"][0];
    assert_eq!(series["slices"], json!(2), "{listing}");
    assert!(warns(series, "1 file"), "{series}");
    let result = session.call_tool(
        "render_slice",
        json!({"directory": "study", "series_uid": UID, "plane": "axial", "index": 1}),
    );
    mcp::assert_ok(&result, "the good cine");
    let (told, png) = mcp::content_png(&result);
    assert!(mcp::decode_png_rgb(&png).2 == pixels[1]);
    assert!(warns(&told, "1 file"), "{told}");
    session.finish();
}

#[test]
fn colour_slices_with_positions_follow_them() {
    let dir = TempDir::new("color-series-positions");
    for (name, number, z) in [("A", 1, 30), ("B", 2, 10), ("C", 3, 20)] {
        let spec = placed(flat(4, 6, [z, 0, 0], number), &format!("0\\0\\{z}"));
        dir.write(name, &spec.bytes());
    }
    assert_eq!(
        colors(&dir, UID, 3),
        [json!([10, 0, 0]), json!([20, 0, 0]), json!([30, 0, 0])]
    );
    assert_eq!(listed(&dir)[0]["spacing_mm"], json!([10.0, 2.0, 1.0]));
    assert_eq!(probe(&dir, UID, 2)["patient_mm"], json!([0.0, 0.0, 30.0]));
}

#[test]
fn colour_frames_at_one_position_have_no_made_up_depth() {
    let dir = TempDir::new("color-series-one-position");
    let pixels = [picture(4, 6, 1), picture(4, 6, 2)].concat();
    let mut spec = placed(ColorSpec::new(4, 6, pixels), "5\\6\\7");
    spec.frames = 2;
    dir.write("CINE", &spec.bytes());
    let told = probe(&dir, UID, 1);
    assert_eq!(told["geometry_available"], json!(false), "{told}");
    assert!(told.get("patient_mm").is_none(), "{told}");
    // Its pixels are still twice as tall as wide.
    let (width, height, _) = drawn(&dir, UID, 1).expect("it is drawn");
    assert_eq!((width, height), (6, 8));
}

#[test]
fn deep_colour_is_scaled_and_not_saturated() {
    let samples: Vec<u16> = fixture("j2k_rgb12.raw")
        .chunks(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let stream = fixture("j2k_rgb12.j2k");
    let mut spec = ColorSpec::encapsulated(23, 37, TS_JPEG2000_LOSSLESS, vec![stream]);
    (spec.bits, spec.bits_stored) = (16, 12);
    // Files are read as they are; pictures have 8 bits.
    let image = parse_dicom(&spec.bytes()).expect("it opens");
    let expected: Vec<i32> = samples.iter().map(|&value| i32::from(value)).collect();
    assert!(image.frames[0].samples == expected);
    let dir = TempDir::new("color-series-deep");
    dir.write("A", &spec.bytes());
    let shown: Vec<u8> = samples
        .iter()
        .map(|&value| (f64::from(value) * 255.0 / 4095.0).round() as u8)
        .collect();
    let (_, _, pixels) = drawn(&dir, UID, 0).expect("it is drawn");
    assert!(pixels == shown);
    let series = listed(&dir);
    assert!(warns(&series[0], "12 bits"), "{series:?}");
    let json = common::doctor::doctor(dir.path());
    let uri = json["studies"][0]["series"][0]["thumbnail_data_uri"].clone();
    let png = uri
        .as_str()
        .and_then(|uri| uri.split_once(','))
        .expect("a thumbnail")
        .1;
    assert_eq!(
        mcp::decode_png_rgb(&mcp::decode_base64(png)),
        (37, 23, shown)
    );

    // Colours with a sign mean nothing.
    let unsigned = explicit_elem(TAG_PIXEL_REPRESENTATION, "US", &[0, 0]);
    let mut bytes = spec.bytes();
    let at = bytes
        .windows(unsigned.len())
        .position(|window| window == unsigned)
        .expect("the element");
    bytes[at + unsigned.len() - 2] = 1;
    let error = parse_dicom(&bytes).expect_err("signed colour");
    assert!(matches!(error, Error::Unsupported(_)), "{error}");
}
