mod common;

use common::*;
use serde_json::{Value, json};
use voxel::dicom::{PhotometricInterpretation, parse_dicom};
use voxel::render::{Plane, Window, render_slice};
use voxel::volume::assemble_series;

const TAG_PHOTOMETRIC: Tag = (0x0028, 0x0004);
const TAG_PLANAR: Tag = (0x0028, 0x0006);
const TAG_PALETTE_RED_DESC: Tag = (0x0028, 0x1101);
const TAG_PALETTE_GREEN_DESC: Tag = (0x0028, 0x1102);
const TAG_PALETTE_BLUE_DESC: Tag = (0x0028, 0x1103);
const TAG_PALETTE_RED_DATA: Tag = (0x0028, 0x1201);
const TAG_PALETTE_GREEN_DATA: Tag = (0x0028, 0x1202);
const TAG_PALETTE_BLUE_DATA: Tag = (0x0028, 0x1203);

fn with_geometry(elements: &mut Vec<u8>) {
    elements.extend_from_slice(&explicit_elem(TAG_PIXEL_SPACING, "DS", b"1\\1"));
    elements.extend_from_slice(&explicit_elem(TAG_IPP, "DS", b"0\\0\\0"));
    elements.extend_from_slice(&explicit_elem(TAG_IOP, "DS", b"1\\0\\0\\0\\1\\0"));
}

fn text(out: &mut Vec<u8>, tag: Tag, vr: &str, value: &str) {
    out.extend_from_slice(&explicit_elem(tag, vr, value.as_bytes()));
}

fn us(out: &mut Vec<u8>, tag: Tag, value: u16) {
    out.extend_from_slice(&explicit_elem(tag, "US", &value.to_le_bytes()));
}

#[allow(clippy::too_many_arguments)]
fn color_file(
    uid: &str,
    rows: u16,
    cols: u16,
    frames: u32,
    photometric: &str,
    planar: Option<u16>,
    samples_per_pixel: u16,
    bits_allocated: u16,
    pixel: &[u8],
    geometry: bool,
) -> Vec<u8> {
    let mut dataset = Vec::new();
    text(&mut dataset, TAG_SERIES_UID, "UI", uid);
    text(&mut dataset, TAG_MODALITY, "CS", "US");
    text(&mut dataset, TAG_PHOTOMETRIC, "CS", photometric);
    us(&mut dataset, TAG_SAMPLES_PER_PIXEL, samples_per_pixel);
    if let Some(planar) = planar {
        us(&mut dataset, TAG_PLANAR, planar);
    }
    us(&mut dataset, TAG_ROWS, rows);
    us(&mut dataset, TAG_COLS, cols);
    us(&mut dataset, TAG_BITS_ALLOCATED, bits_allocated);
    us(&mut dataset, TAG_PIXEL_REPRESENTATION, 0);
    if frames > 1 {
        text(
            &mut dataset,
            TAG_NUMBER_OF_FRAMES,
            "IS",
            &frames.to_string(),
        );
    }
    if geometry {
        with_geometry(&mut dataset);
    }
    let vr = if bits_allocated == 8 { "OB" } else { "OW" };
    dataset.extend_from_slice(&explicit_elem(TAG_PIXEL_DATA, vr, pixel));
    let mut file = file_meta(TS_EXPLICIT_LE);
    file.extend_from_slice(&dataset);
    file
}

#[test]
fn rgb_planar_configuration_0_and_1_decode_to_interleaved_rgb() {
    let uid = "1.2.3.700.1";
    let interleaved = vec![10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120];
    let file = color_file(uid, 2, 2, 1, "RGB", Some(0), 3, 8, &interleaved, false);
    let image = parse_dicom(&file).expect("parse RGB planar 0");
    assert_eq!(
        image.photometric_interpretation,
        PhotometricInterpretation::Rgb
    );
    assert!(!image.has_geometry);
    assert_eq!(
        image.frames[0].samples,
        interleaved
            .iter()
            .map(|&v| i32::from(v))
            .collect::<Vec<_>>()
    );
    assert!(
        image
            .warnings
            .iter()
            .any(|w| w.contains("burned-in") && w.contains("text"))
    );
    assert!(
        image
            .warnings
            .iter()
            .any(|w| w.contains("no DICOM geometry"))
    );

    let planar1 = vec![10, 40, 70, 100, 20, 50, 80, 110, 30, 60, 90, 120];
    let file = color_file(uid, 2, 2, 1, "RGB", Some(1), 3, 8, &planar1, true);
    let image = parse_dicom(&file).expect("parse RGB planar 1");
    assert!(image.has_geometry);
    assert_eq!(
        image.frames[0].samples,
        interleaved
            .iter()
            .map(|&v| i32::from(v))
            .collect::<Vec<_>>()
    );
    assert!(
        !image
            .warnings
            .iter()
            .any(|w| w.contains("no DICOM geometry"))
    );
}

#[test]
fn ybr_full_and_ybr_full_422_convert_to_rgb() {
    let ybr = vec![128, 128, 128, 255, 128, 128];
    let file = color_file(
        "1.2.3.700.2",
        1,
        2,
        1,
        "YBR_FULL",
        Some(0),
        3,
        8,
        &ybr,
        false,
    );
    let image = parse_dicom(&file).expect("parse YBR_FULL");
    assert_eq!(
        image.photometric_interpretation,
        PhotometricInterpretation::YbrFull
    );
    assert_eq!(image.frames[0].samples, vec![128, 128, 128, 255, 255, 255]);

    let ybr422 = vec![100, 200, 128, 128, 50, 150, 128, 128];
    let file = color_file(
        "1.2.3.700.3",
        1,
        4,
        1,
        "YBR_FULL_422",
        Some(0),
        3,
        8,
        &ybr422,
        false,
    );
    let image = parse_dicom(&file).expect("parse YBR_FULL_422");
    assert_eq!(
        image.frames[0].samples,
        vec![100, 100, 100, 200, 200, 200, 50, 50, 50, 150, 150, 150]
    );
}

#[test]
fn palette_color_maps_indices_through_rgb_luts() {
    let mut dataset = Vec::new();
    text(&mut dataset, TAG_SERIES_UID, "UI", "1.2.3.700.4");
    text(&mut dataset, TAG_MODALITY, "CS", "OT");
    text(&mut dataset, TAG_PHOTOMETRIC, "CS", "PALETTE COLOR");
    us(&mut dataset, TAG_SAMPLES_PER_PIXEL, 1);
    us(&mut dataset, TAG_ROWS, 1);
    us(&mut dataset, TAG_COLS, 2);
    us(&mut dataset, TAG_BITS_ALLOCATED, 8);
    us(&mut dataset, TAG_PIXEL_REPRESENTATION, 0);
    let descriptor = |count: u16, first: u16, bits: u16| {
        let mut value = Vec::new();
        value.extend_from_slice(&count.to_le_bytes());
        value.extend_from_slice(&first.to_le_bytes());
        value.extend_from_slice(&bits.to_le_bytes());
        value
    };
    dataset.extend_from_slice(&explicit_elem(
        TAG_PALETTE_RED_DESC,
        "US",
        &descriptor(2, 0, 8),
    ));
    dataset.extend_from_slice(&explicit_elem(
        TAG_PALETTE_GREEN_DESC,
        "US",
        &descriptor(2, 0, 8),
    ));
    dataset.extend_from_slice(&explicit_elem(
        TAG_PALETTE_BLUE_DESC,
        "US",
        &descriptor(2, 0, 8),
    ));
    let words = |values: [u16; 2]| -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    };
    dataset.extend_from_slice(&explicit_elem(
        TAG_PALETTE_RED_DATA,
        "OW",
        &words([0, 0xFF00]),
    ));
    dataset.extend_from_slice(&explicit_elem(
        TAG_PALETTE_GREEN_DATA,
        "OW",
        &words([0x8000, 0]),
    ));
    dataset.extend_from_slice(&explicit_elem(
        TAG_PALETTE_BLUE_DATA,
        "OW",
        &words([0xFF00, 0xFF00]),
    ));
    dataset.extend_from_slice(&explicit_elem(TAG_PIXEL_DATA, "OB", &[0, 1]));
    let mut file = file_meta(TS_EXPLICIT_LE);
    file.extend_from_slice(&dataset);
    let image = parse_dicom(&file).expect("parse palette color");
    assert_eq!(
        image.photometric_interpretation,
        PhotometricInterpretation::PaletteColor
    );
    assert_eq!(image.frames[0].samples, vec![0, 128, 255, 255, 0, 255]);
}

#[test]
fn multi_frame_color_without_geometry_parses_all_frames() {
    let frame0 = [1u8, 2, 3, 4, 5, 6];
    let frame1 = [7u8, 8, 9, 10, 11, 12];
    let pixel: Vec<u8> = frame0.iter().chain(&frame1).copied().collect();
    let file = color_file("1.2.3.700.5", 1, 2, 2, "RGB", Some(0), 3, 8, &pixel, false);
    let image = parse_dicom(&file).expect("parse multi-frame color");
    assert_eq!(image.number_of_frames, 2);
    assert_eq!(image.frames[0].samples, vec![1, 2, 3, 4, 5, 6]);
    assert_eq!(image.frames[1].samples, vec![7, 8, 9, 10, 11, 12]);
}

fn decode_png_rgb(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("PNG header");
    let size = reader.output_buffer_size().expect("PNG buffer");
    let mut buffer = vec![0u8; size];
    let info = reader.next_frame(&mut buffer).expect("PNG frame");
    assert_eq!(info.color_type, png::ColorType::Rgb);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

fn multi_frame_rgb_file() -> Vec<u8> {
    let frame0 = [255u8, 0, 0, 0, 255, 0];
    let frame1 = [0u8, 0, 255, 255, 255, 0];
    let pixel: Vec<u8> = frame0.iter().chain(&frame1).copied().collect();
    color_file("1.2.3.700.10", 1, 2, 2, "RGB", Some(0), 3, 8, &pixel, false)
}

#[test]
fn color_series_renders_color_png_probes_channels_and_refuses_mip() {
    let dir = TempDir::new("color_cli");
    dir.write("color.dcm", &multi_frame_rgb_file());
    let series = cli::series_json(dir.path());
    let listed = &series["series"][0];
    assert_eq!(listed["uid"], json!("1.2.3.700.10"));
    assert_eq!(listed["slices"], json!(2));
    assert_eq!(listed["color"], json!(true));
    assert_eq!(listed["photometric_interpretation"], json!("RGB"));
    assert_eq!(listed["measurable"], json!(false));
    let warnings = listed["warnings"].as_array().expect("warnings");
    assert!(
        warnings
            .iter()
            .any(|warning| warning.as_str().unwrap().contains("burned-in"))
    );

    let out = dir.path().join("slice.png");
    let mip_out = dir.path().join("mip.png");
    let output = cli::voxel(&[
        "slice".to_string(),
        cli::dir_arg(dir.path()),
        "--series".to_string(),
        "1.2.3.700.10".to_string(),
        "--plane".to_string(),
        "axial".to_string(),
        "--index".to_string(),
        "1".to_string(),
        "--window".to_string(),
        "0,1".to_string(),
        "--out".to_string(),
        cli::dir_arg(&out),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (width, height, pixels) = decode_png_rgb(&std::fs::read(&out).unwrap());
    assert_eq!((width, height), (2, 1));
    assert_eq!(pixels, vec![0, 0, 255, 255, 255, 0]);

    let probe = cli::voxel(&[
        "probe".to_string(),
        cli::dir_arg(dir.path()),
        "--series".to_string(),
        "1.2.3.700.10".to_string(),
        "--voxel".to_string(),
        "1,0,1".to_string(),
    ]);
    assert!(
        probe.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&probe.stderr)
    );
    let probe: Value = serde_json::from_slice(&probe.stdout).expect("probe JSON");
    assert_eq!(probe["channels"], json!([255, 255, 0]));
    assert_eq!(probe["value"], json!([255, 255, 0]));
    assert_eq!(probe["geometry_available"], json!(false));
    assert!(probe.get("patient_mm").is_none());

    let mip = cli::voxel(&[
        "mip".to_string(),
        cli::dir_arg(dir.path()),
        "--series".to_string(),
        "1.2.3.700.10".to_string(),
        "--plane".to_string(),
        "axial".to_string(),
        "--window".to_string(),
        "0,1".to_string(),
        "--out".to_string(),
        cli::dir_arg(&mip_out),
    ]);
    assert!(!mip.status.success());
    assert!(!mip_out.exists());
    let error = String::from_utf8_lossy(&mip.stderr).to_lowercase();
    assert!(
        error.contains("color") || error.contains("colour"),
        "stderr: {error}"
    );
    assert!(error.contains("grayscale") || error.contains("grey"));
}

#[test]
fn color_volume_library_probe_and_render_work_without_geometry() {
    let images = vec![parse_dicom(&multi_frame_rgb_file()).expect("parse color")];
    let volume = assemble_series(&images).expect("assemble color series");
    assert!(volume.color);
    assert!(!volume.has_geometry);
    let probe = volume.probe(0, 0, 1).expect("probe color");
    assert_eq!(probe.channels, Some([0, 0, 255]));
    assert!(volume.value_at(0, 0, 0).is_err());
    let image = render_slice(
        &volume,
        Plane::Axial,
        0,
        Window {
            center: 0.0,
            width: 1.0,
        },
    )
    .expect("render color slice");
    assert_eq!(image.width, 2);
    assert_eq!(image.height, 1);
    assert_eq!(image.pixels, vec![255, 0, 0, 0, 255, 0]);
    assert!(image.is_color());
}

#[test]
fn color_series_and_slices_work_through_mcp_with_grey_only_refusals() {
    let root = TempDir::new("color_mcp");
    root.write("study/color.dcm", &multi_frame_rgb_file());
    let mut session = mcp::Session::start(root.path());
    session.initialize();
    let list = session.call_tool("list_series", json!({"directory": "study"}));
    let listing = mcp::content_json(&list);
    let series = &listing["series"][0];
    assert_eq!(series["color"], json!(true));
    assert_eq!(series["photometric_interpretation"], json!("RGB"));
    assert_eq!(series["measurable"], json!(false));
    let uid = series["uid"].as_str().unwrap().to_string();

    let rendered = session.call_tool(
        "render_slice",
        json!({"directory": "study", "series_uid": uid, "plane": "axial", "index": 1}),
    );
    assert!(
        rendered.get("isError").is_none(),
        "render_slice failed: {rendered:?}"
    );
    let content = rendered["content"].as_array().unwrap();
    let image = content.iter().find(|item| item["type"] == "image").unwrap();
    let png = mcp::decode_base64(image["data"].as_str().unwrap());
    let (width, height, pixels) = decode_png_rgb(&png);
    assert_eq!((width, height), (2, 1));
    assert_eq!(pixels, vec![0, 0, 255, 255, 255, 0]);
    let metadata = mcp::content_json(&rendered);
    assert_eq!(metadata["color"], json!(true));
    assert_eq!(metadata["measurable"], json!(false));
    assert_eq!(metadata["geometry_available"], json!(false));

    let probe = session.call_tool(
        "probe_voxel",
        json!({"directory": "study", "series_uid": uid, "x": 0, "y": 0, "z": 0}),
    );
    assert!(probe.get("isError").is_none(), "probe failed: {probe:?}");
    let probe = mcp::content_json(&probe);
    assert_eq!(probe["channels"], json!([255, 0, 0]));

    for (tool, args) in [
        (
            "render_mip",
            json!({"directory": "study", "series_uid": uid, "plane": "axial"}),
        ),
        (
            "region_statistics",
            json!({"directory": "study", "series_uid": uid, "slice": 0, "shape": "rectangle", "x": 0, "y": 0, "width": 1, "height": 1}),
        ),
        (
            "volume_extrema",
            json!({"directory": "study", "series_uid": uid}),
        ),
        (
            "line_profile",
            json!({"directory": "study", "series_uid": uid, "start": {"x": 0, "y": 0, "z": 0}, "end": {"x": 1, "y": 0, "z": 0}}),
        ),
    ] {
        let result = session.call_tool(tool, args);
        mcp::assert_tool_error_with(&result, tool);
        let text = mcp::content_text(&result).to_lowercase();
        assert!(
            text.contains("color") || text.contains("colour"),
            "{tool}: {text}"
        );
    }
    session.finish();
}
