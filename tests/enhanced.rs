#![allow(dead_code)]

mod common;

use common::cli::was_done;
use std::path::Path;

use common::jpeg::{LosslessJpegSpec, encode_lossless_jpeg, jpeg_dicom_file};
use common::*;
use serde_json::{Value, json};
use trasluz::dicom::{TransferSyntax, parse_dicom};

const TAG_FRAME_TYPE: Tag = (0x0008, 0x9007);
const TAG_IMAGE_TYPE: Tag = (0x0008, 0x0008);
const TAG_SERIES_DESCRIPTION: Tag = (0x0008, 0x103E);
const TAG_ECHO_TIME: Tag = (0x0018, 0x0081);
const TAG_ECHO_NUMBERS: Tag = (0x0018, 0x0086);
const TAG_EFFECTIVE_ECHO_TIME: Tag = (0x0018, 0x9082);
const TAG_DIFFUSION_B_VALUE: Tag = (0x0018, 0x9087);
const TAG_DIFFUSION_GRADIENT_ORIENTATION: Tag = (0x0018, 0x9089);
const TAG_TEMPORAL_POSITION_INDEX: Tag = (0x0020, 0x9128);
const TAG_TEMPORAL_POSITION_IDENTIFIER: Tag = (0x0020, 0x0100);
const TAG_ACQUISITION_NUMBER: Tag = (0x0020, 0x0012);
const TAG_STACK_ID: Tag = (0x0020, 0x9056);
const TAG_IN_STACK_POSITION: Tag = (0x0020, 0x9057);
const TAG_DIMENSION_INDEX_VALUES: Tag = (0x0020, 0x9157);
const TAG_DIMENSION_ORGANIZATION_UID: Tag = (0x0020, 0x9164);
const TAG_DIMENSION_INDEX_POINTER: Tag = (0x0020, 0x9165);
const TAG_FUNCTIONAL_GROUP_POINTER: Tag = (0x0020, 0x9167);
const TAG_DIMENSION_DESCRIPTION_LABEL: Tag = (0x0020, 0x9421);

const TAG_SHARED_FG: Tag = (0x5200, 0x9229);
const TAG_PER_FRAME_FG: Tag = (0x5200, 0x9230);
const TAG_PIXEL_MEASURES: Tag = (0x0028, 0x9110);
const TAG_PLANE_POSITION: Tag = (0x0020, 0x9113);
const TAG_PLANE_ORIENTATION: Tag = (0x0020, 0x9116);
const TAG_PIXEL_VALUE_TRANSFORMATION: Tag = (0x0028, 0x9145);
const TAG_FRAME_VOI_LUT: Tag = (0x0028, 0x9132);
const TAG_FRAME_CONTENT: Tag = (0x0020, 0x9111);
const TAG_MR_ECHO: Tag = (0x0018, 0x9114);
const TAG_MR_DIFFUSION: Tag = (0x0018, 0x9117);
const TAG_MR_IMAGE_FRAME_TYPE: Tag = (0x0018, 0x9226);
const TAG_DIMENSION_INDEX_SEQUENCE: Tag = (0x0020, 0x9222);
const TAG_DIMENSION_ORGANIZATION_SEQUENCE: Tag = (0x0020, 0x9221);
const TAG_FRAME_REFERENCE_TIME: Tag = (0x0054, 0x1300);

const TAG_WINDOW_CENTER: Tag = (0x0028, 0x1050);
const TAG_WINDOW_WIDTH: Tag = (0x0028, 0x1051);

fn dataset_syntax(syntax: TestSyntax) -> TestSyntax {
    match syntax {
        TestSyntax::Implicit => TestSyntax::Implicit,
        _ => TestSyntax::Explicit,
    }
}

fn elem(syntax: TestSyntax, tag: Tag, vr: &str, value: &[u8]) -> Vec<u8> {
    match syntax {
        TestSyntax::Implicit => implicit_elem(tag, value),
        _ => explicit_elem(tag, vr, value),
    }
}

fn text(syntax: TestSyntax, tag: Tag, vr: &str, value: &str) -> Vec<u8> {
    elem(syntax, tag, vr, value.as_bytes())
}

fn us(syntax: TestSyntax, tag: Tag, value: u16) -> Vec<u8> {
    elem(syntax, tag, "US", &value.to_le_bytes())
}

fn ul_values(syntax: TestSyntax, tag: Tag, values: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for &value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    elem(syntax, tag, "UL", &bytes)
}

fn at_value(group: u16, element: u16) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(4);
    bytes.extend_from_slice(&group.to_le_bytes());
    bytes.extend_from_slice(&element.to_le_bytes());
    bytes
}

fn seq(syntax: TestSyntax, tag: Tag, items: &[Vec<u8>], undefined: bool) -> Vec<u8> {
    match syntax {
        TestSyntax::Implicit => sequence_implicit(tag, items, undefined),
        _ => sequence_explicit(tag, items, undefined),
    }
}

fn fg_item(_syntax: TestSyntax, parts: &[Vec<u8>]) -> Vec<u8> {
    let mut payload = Vec::new();
    for part in parts {
        payload.extend_from_slice(part);
    }
    item_defined(&payload)
}

fn one_item_seq(syntax: TestSyntax, tag: Tag, parts: &[Vec<u8>]) -> Vec<u8> {
    seq(syntax, tag, &[fg_item(syntax, parts)], false)
}

fn pixel_measures(
    syntax: TestSyntax,
    spacing: [f64; 2],
    thickness: Option<f64>,
    between: Option<f64>,
) -> Vec<u8> {
    let mut parts = vec![text(
        syntax,
        TAG_PIXEL_SPACING,
        "DS",
        &format!("{}\\{}", spacing[0], spacing[1]),
    )];
    if let Some(value) = thickness {
        parts.push(text(syntax, TAG_SLICE_THICKNESS, "DS", &value.to_string()));
    }
    if let Some(value) = between {
        parts.push(text(
            syntax,
            TAG_SPACING_BETWEEN_SLICES,
            "DS",
            &value.to_string(),
        ));
    }
    one_item_seq(syntax, TAG_PIXEL_MEASURES, &parts)
}

fn plane_position(syntax: TestSyntax, ipp: [f64; 3]) -> Vec<u8> {
    let parts = vec![text(
        syntax,
        TAG_IPP,
        "DS",
        &format!("{}\\{}\\{}", ipp[0], ipp[1], ipp[2]),
    )];
    one_item_seq(syntax, TAG_PLANE_POSITION, &parts)
}

fn plane_orientation(syntax: TestSyntax, iop: [f64; 6]) -> Vec<u8> {
    let parts = vec![text(
        syntax,
        TAG_IOP,
        "DS",
        &iop.iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
            .join("\\"),
    )];
    one_item_seq(syntax, TAG_PLANE_ORIENTATION, &parts)
}

fn pixel_value_transformation(syntax: TestSyntax, slope: f64, intercept: f64) -> Vec<u8> {
    let parts = vec![
        text(syntax, TAG_RESCALE_SLOPE, "DS", &slope.to_string()),
        text(syntax, TAG_RESCALE_INTERCEPT, "DS", &intercept.to_string()),
    ];
    one_item_seq(syntax, TAG_PIXEL_VALUE_TRANSFORMATION, &parts)
}

fn frame_voi_lut(syntax: TestSyntax, center: f64, width: f64) -> Vec<u8> {
    let parts = vec![
        text(syntax, TAG_WINDOW_CENTER, "DS", &center.to_string()),
        text(syntax, TAG_WINDOW_WIDTH, "DS", &width.to_string()),
    ];
    one_item_seq(syntax, TAG_FRAME_VOI_LUT, &parts)
}

fn frame_content(
    syntax: TestSyntax,
    dimension_values: &[u32],
    stack_id: Option<&str>,
    in_stack_position: Option<u32>,
) -> Vec<u8> {
    let mut parts = Vec::new();
    if !dimension_values.is_empty() {
        parts.push(ul_values(
            syntax,
            TAG_DIMENSION_INDEX_VALUES,
            dimension_values,
        ));
    }
    if let Some(stack_id) = stack_id {
        parts.push(text(syntax, TAG_STACK_ID, "SH", stack_id));
    }
    if let Some(position) = in_stack_position {
        parts.push(ul_values(syntax, TAG_IN_STACK_POSITION, &[position]));
    }
    one_item_seq(syntax, TAG_FRAME_CONTENT, &parts)
}

fn mr_echo(syntax: TestSyntax, effective_echo_time: f64) -> Vec<u8> {
    let parts = vec![elem(
        syntax,
        TAG_EFFECTIVE_ECHO_TIME,
        "FD",
        &effective_echo_time.to_le_bytes(),
    )];
    one_item_seq(syntax, TAG_MR_ECHO, &parts)
}

fn mr_diffusion(syntax: TestSyntax, b_value: f64) -> Vec<u8> {
    let parts = vec![elem(
        syntax,
        TAG_DIFFUSION_B_VALUE,
        "FD",
        &b_value.to_le_bytes(),
    )];
    one_item_seq(syntax, TAG_MR_DIFFUSION, &parts)
}

fn mr_image_frame_type(syntax: TestSyntax, frame_type: &[&str]) -> Vec<u8> {
    let parts = vec![text(syntax, TAG_FRAME_TYPE, "CS", &frame_type.join("\\"))];
    one_item_seq(syntax, TAG_MR_IMAGE_FRAME_TYPE, &parts)
}

fn dimension_index_sequence(
    syntax: TestSyntax,
    dimensions: &[(&str, Tag, Option<Tag>)],
) -> Vec<u8> {
    let mut items = Vec::new();
    for &(label, pointer, group_pointer) in dimensions {
        let mut parts = vec![text(syntax, TAG_DIMENSION_DESCRIPTION_LABEL, "LO", label)];
        let (pg, pe) = pointer;
        parts.push(elem(
            syntax,
            TAG_DIMENSION_INDEX_POINTER,
            "AT",
            &at_value(pg, pe),
        ));
        if let Some((gg, ge)) = group_pointer {
            parts.push(elem(
                syntax,
                TAG_FUNCTIONAL_GROUP_POINTER,
                "AT",
                &at_value(gg, ge),
            ));
        }
        items.push(fg_item(syntax, &parts));
    }
    seq(syntax, TAG_DIMENSION_INDEX_SEQUENCE, &items, false)
}

fn dimension_organization_sequence(syntax: TestSyntax) -> Vec<u8> {
    let parts = vec![text(
        syntax,
        TAG_DIMENSION_ORGANIZATION_UID,
        "UI",
        "1.2.3.4.5",
    )];
    one_item_seq(syntax, TAG_DIMENSION_ORGANIZATION_SEQUENCE, &parts)
}

struct EnhancedSpec {
    syntax: TestSyntax,
    series_uid: String,
    modality: String,
    rows: u16,
    cols: u16,
    frames: Vec<Vec<i32>>,
    shared_parts: Vec<Vec<u8>>,
    per_frame_parts: Vec<Vec<Vec<u8>>>,
    top_level_extra: Vec<Vec<u8>>,
}

impl EnhancedSpec {
    fn new(syntax: TestSyntax, modality: &str, rows: u16, cols: u16) -> Self {
        Self {
            syntax,
            series_uid: "1.2.3.enhanced.1".to_string(),
            modality: modality.to_string(),
            rows,
            cols,
            frames: Vec::new(),
            shared_parts: Vec::new(),
            per_frame_parts: Vec::new(),
            top_level_extra: Vec::new(),
        }
    }

    fn build(&self) -> Vec<u8> {
        let syntax = dataset_syntax(self.syntax);
        let frames = self.frames.len();
        let mut dataset = Vec::new();
        dataset.extend_from_slice(&text(syntax, TAG_SERIES_UID, "UI", &self.series_uid));
        dataset.extend_from_slice(&text(syntax, TAG_MODALITY, "CS", &self.modality));
        dataset.extend_from_slice(&text(
            syntax,
            TAG_SERIES_DESCRIPTION,
            "LO",
            "enhanced synthetic",
        ));
        dataset.extend_from_slice(&us(syntax, TAG_ROWS, self.rows));
        dataset.extend_from_slice(&us(syntax, TAG_COLS, self.cols));
        dataset.extend_from_slice(&us(syntax, TAG_BITS_ALLOCATED, 16));
        dataset.extend_from_slice(&us(syntax, TAG_BITS_STORED, 16));
        dataset.extend_from_slice(&us(syntax, TAG_HIGH_BIT, 15));
        dataset.extend_from_slice(&us(syntax, TAG_PIXEL_REPRESENTATION, 0));
        dataset.extend_from_slice(&us(syntax, TAG_SAMPLES_PER_PIXEL, 1));
        dataset.extend_from_slice(&text(syntax, (0x0028, 0x0004), "CS", "MONOCHROME2"));
        dataset.extend_from_slice(&text(
            syntax,
            TAG_NUMBER_OF_FRAMES,
            "IS",
            &frames.to_string(),
        ));
        for extra in &self.top_level_extra {
            dataset.extend_from_slice(extra);
        }
        if !self.shared_parts.is_empty() {
            dataset.extend_from_slice(&seq(
                syntax,
                TAG_SHARED_FG,
                &[fg_item(syntax, &self.shared_parts)],
                false,
            ));
        }
        if !self.per_frame_parts.is_empty() {
            let items: Vec<Vec<u8>> = self
                .per_frame_parts
                .iter()
                .map(|parts| fg_item(syntax, parts))
                .collect();
            dataset.extend_from_slice(&seq(syntax, TAG_PER_FRAME_FG, &items, false));
        }
        match self.syntax {
            TestSyntax::Rle => {
                let flattened: Vec<i32> = self.frames.iter().flatten().copied().collect();
                let mut rle_spec =
                    ImageSpec::new(&self.series_uid, self.rows, self.cols, flattened);
                rle_spec.number_of_frames = Some(frames as u32);
                rle_spec.syntax = TestSyntax::Rle;
                let fragments: Vec<Vec<u8>> = (0..frames)
                    .map(|index| rle_frame_for_spec(&rle_spec, index))
                    .collect();
                let mut bot = Vec::new();
                let mut offset = 0u32;
                for fragment in &fragments {
                    bot.push(offset);
                    offset += 8 + fragment.len() as u32;
                }
                dataset.extend_from_slice(&encapsulated_pixel_data(&bot, &fragments));
            }
            _ => {
                let mut pixels = Vec::new();
                for frame in &self.frames {
                    assert_eq!(frame.len(), usize::from(self.rows) * usize::from(self.cols));
                    for &sample in frame {
                        pixels.extend_from_slice(&(sample as u16).to_le_bytes());
                    }
                }
                dataset.extend_from_slice(&elem(syntax, TAG_PIXEL_DATA, "OW", &pixels));
            }
        }
        let mut out = file_meta(self.syntax.transfer_syntax_uid());
        out.extend_from_slice(&dataset);
        out
    }
}

fn write_cli_specs(dir: &TempDir, specs: &[ImageSpec]) {
    for (index, spec) in specs.iter().enumerate() {
        dir.write(&format!("s_{index}.dcm"), &image_bytes(spec));
    }
}

fn cli_trasluz(args: &[String]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_trasluz"))
        .args(args)
        .args(["--lang", "en"])
        .output()
        .expect("spawn trasluz")
}

fn cli_trasluz_with_env(args: &[String], key: &str, value: &str) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_trasluz"))
        .args(args)
        .args(["--lang", "en"])
        .env(key, value)
        .output()
        .expect("spawn trasluz")
}

fn dir_arg(path: &Path) -> String {
    path.to_str().expect("utf8 path").to_string()
}

fn probe_json(dir: &TempDir, uid: &str, voxel: &str) -> Value {
    let output = cli_trasluz(&[
        "probe".to_string(),
        dir_arg(dir.path()),
        "--series".to_string(),
        uid.to_string(),
        "--voxel".to_string(),
        voxel.to_string(),
    ]);
    assert!(
        output.status.success(),
        "probe failed for {uid}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("probe JSON")
}

fn series_json(dir: &TempDir) -> Value {
    let output = cli_trasluz(&["series".to_string(), dir_arg(dir.path())]);
    assert!(
        was_done(&output),
        "series failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("series JSON")
}

#[test]
fn enhanced_ct_reads_shared_and_per_frame_functional_groups() {
    for syntax in [TestSyntax::Explicit, TestSyntax::Implicit, TestSyntax::Rle] {
        let mut spec = EnhancedSpec::new(syntax, "CT", 2, 3);
        spec.frames = vec![
            vec![1, 2, 3, 4, 5, 6],
            vec![10, 11, 12, 13, 14, 15],
            vec![20, 21, 22, 23, 24, 25],
        ];
        spec.shared_parts = vec![
            pixel_measures(syntax, [0.5, 0.8], Some(2.0), Some(2.0)),
            plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
            pixel_value_transformation(syntax, 1.0, -1000.0),
            frame_voi_lut(syntax, 40.0, 400.0),
        ];
        spec.per_frame_parts = vec![
            vec![plane_position(syntax, [10.0, 20.0, 30.0])],
            vec![
                plane_position(syntax, [10.0, 20.0, 32.0]),
                pixel_value_transformation(syntax, 2.0, 10.0),
                frame_voi_lut(syntax, 100.0, 200.0),
            ],
            vec![plane_position(syntax, [10.0, 20.0, 34.0])],
        ];
        let bytes = spec.build();
        let image =
            parse_dicom(&bytes).unwrap_or_else(|err| panic!("{syntax:?} enhanced CT parse: {err}"));
        assert_eq!(image.frames.len(), 3);
        assert_eq!(image.frame_metadata.len(), 3);
        assert_eq!(image.frame_metadata[0].image_position, [10.0, 20.0, 30.0]);
        assert_eq!(image.frame_metadata[1].image_position, [10.0, 20.0, 32.0]);
        assert_eq!(image.frame_metadata[2].image_position, [10.0, 20.0, 34.0]);
        assert_eq!(image.frame_metadata[1].pixel_spacing_mm, [0.5, 0.8]);
        assert_eq!(image.frame_metadata[1].rescale_slope, 2.0);
        assert_eq!(image.frame_metadata[1].rescale_intercept, 10.0);
        assert_eq!(image.frame_metadata[0].rescale_slope, 1.0);
        assert_eq!(image.frame_metadata[0].rescale_intercept, -1000.0);
        assert_eq!(image.frame_metadata[2].rescale_slope, 1.0);
        assert_eq!(image.frame_metadata[1].window_center, Some(100.0));
        assert_eq!(image.frame_metadata[1].window_width, Some(200.0));
        assert_eq!(image.frame_metadata[0].window_center, Some(40.0));
        assert_eq!(image.frame_metadata[2].window_width, Some(400.0));
        assert_eq!(image.frames[1].samples[0], 10);

        let dir = TempDir::new("enhanced_ct_probe");
        dir.write("enh.dcm", &bytes);
        let series = series_json(&dir);
        assert_eq!(series["series"].as_array().unwrap().len(), 1);
        assert_eq!(series["series"][0]["slices"], json!(3));
        // Frame 1 (frame index 1) voxel (x=1,y=1) is at row-major index
        // y*cols+x = 4, raw 14: 14 * per-frame slope 2 + intercept 10 = 38.
        let probe = probe_json(&dir, &spec.series_uid, "1,1,1");
        assert_eq!(probe["value"], json!(38.0));
        assert_eq!(
            probe["patient_mm"],
            json!([10.0 + 1.0 * 0.8, 20.0 + 1.0 * 0.5, 32.0])
        );
        let transfer = match syntax {
            TestSyntax::Explicit => TransferSyntax::ExplicitVrLittleEndian,
            TestSyntax::Implicit => TransferSyntax::ImplicitVrLittleEndian,
            TestSyntax::Rle => TransferSyntax::RleLossless,
        };
        assert_eq!(image.transfer_syntax, transfer);
    }
}

#[test]
fn enhanced_mr_multidimension_file_splits_into_selectable_volumes() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "MR", 1, 2);
    spec.series_uid = "1.2.3.enhanced.mr.1".to_string();
    spec.top_level_extra.push(dimension_index_sequence(
        syntax,
        &[
            ("Echo", TAG_EFFECTIVE_ECHO_TIME, Some(TAG_MR_ECHO)),
            ("BValue", TAG_DIFFUSION_B_VALUE, Some(TAG_MR_DIFFUSION)),
            ("Slice", TAG_IN_STACK_POSITION, Some(TAG_FRAME_CONTENT)),
        ],
    ));
    spec.top_level_extra
        .push(dimension_organization_sequence(syntax));
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(2.0), Some(2.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    let echoes = [10.0, 20.0];
    let b_values = [0.0, 1000.0];
    let mut frame_index = 0usize;
    for (echo_index, &echo) in echoes.iter().enumerate() {
        for (b_index, &b_value) in b_values.iter().enumerate() {
            for slice in 0..2usize {
                let volume = echo_index * 2 + b_index;
                let value = (volume * 100 + slice * 10) as i32;
                spec.frames.push(vec![value, value + 1]);
                spec.per_frame_parts.push(vec![
                    plane_position(syntax, [0.0, 0.0, slice as f64 * 2.0]),
                    frame_content(
                        syntax,
                        &[echo_index as u32, b_index as u32, slice as u32],
                        Some(&format!("e{echo_index}_b{b_index}")),
                        Some(slice as u32 + 1),
                    ),
                    mr_echo(syntax, echo),
                    mr_diffusion(syntax, b_value),
                ]);
                frame_index += 1;
            }
        }
    }
    assert_eq!(frame_index, 8);
    let bytes = spec.build();
    let image = parse_dicom(&bytes).expect("enhanced MR parse");
    assert_eq!(image.frames.len(), 8);
    assert_eq!(image.frame_metadata.len(), 8);
    assert_eq!(image.frame_metadata[0].effective_echo_time, Some(10.0));
    assert_eq!(image.frame_metadata[1].diffusion_b_value, Some(0.0));
    assert_eq!(image.frame_metadata[2].effective_echo_time, Some(10.0));
    assert_eq!(image.frame_metadata[2].diffusion_b_value, Some(1000.0));
    assert_eq!(image.frame_metadata[6].effective_echo_time, Some(20.0));

    let dir = TempDir::new("enhanced_mr_split");
    dir.write("mr.dcm", &bytes);
    let first = series_json(&dir);
    let second = series_json(&dir);
    assert_eq!(first, second, "split ids/descriptions must be stable");
    let volumes = first["series"].as_array().expect("series array");
    assert_eq!(volumes.len(), 4, "expected 4 echo/b-value volumes: {first}");
    let mut uids: Vec<String> = Vec::new();
    for volume in volumes {
        let uid = volume["uid"].as_str().expect("uid").to_string();
        assert_ne!(uid, spec.series_uid, "split volume needs a derived id");
        assert!(uid.starts_with(&spec.series_uid), "uid {uid}");
        assert!(!uids.contains(&uid));
        uids.push(uid);
        assert_eq!(volume["slices"], json!(2));
        let description = volume["description"]
            .as_str()
            .expect("description of distinguishing fields")
            .to_lowercase();
        assert!(
            description.contains("echo") && description.contains("b"),
            "description: {description}"
        );
    }
    // Each volume selects its own two slices; no volume mixes values from
    // another echo/b-value combination.
    let mut seen_pairs = std::collections::BTreeSet::new();
    for uid in &uids {
        let slice0 = probe_json(&dir, uid, "0,0,0")["value"].as_f64().unwrap() as i32;
        let slice1 = probe_json(&dir, uid, "0,0,1")["value"].as_f64().unwrap() as i32;
        assert_eq!(slice1 - slice0, 10, "volume {uid} mixed slices");
        assert_eq!(slice0 % 100, 0, "unexpected value {slice0}");
        assert!(seen_pairs.insert((slice0, slice1)));
    }
    assert_eq!(seen_pairs.len(), 4);
    // Later slices carry the same slice-local pattern; probes work for
    // both slices because every split volume retains true geometry.
    for uid in &uids {
        let output = cli_trasluz(&[
            "slice".to_string(),
            dir_arg(dir.path()),
            "--series".to_string(),
            uid.clone(),
            "--plane".to_string(),
            "axial".to_string(),
            "--index".to_string(),
            "1".to_string(),
            "--window".to_string(),
            "127.5,255".to_string(),
            "--out".to_string(),
            dir.path()
                .join(format!("{}.png", uid.replace('#', "_")))
                .to_str()
                .unwrap()
                .to_string(),
        ]);
        assert!(
            output.status.success(),
            "slice failed for {uid}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn enhanced_mr_splits_different_orientation_and_frame_type() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "MR", 1, 1);
    spec.series_uid = "1.2.3.enhanced.mr.orient".to_string();
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    let axial_iop = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let coronal_iop = [1.0, 0.0, 0.0, 0.0, 0.0, -1.0];
    for slice in 0..2usize {
        spec.frames.push(vec![10 + slice as i32]);
        spec.per_frame_parts.push(vec![
            plane_position(syntax, [0.0, 0.0, slice as f64 * 2.0]),
            plane_orientation(syntax, axial_iop),
            mr_image_frame_type(syntax, &["ORIGINAL", "PRIMARY", "M", "SE", "M", "FFE", "M"]),
        ]);
        spec.frames.push(vec![100 + slice as i32]);
        spec.per_frame_parts.push(vec![
            plane_position(syntax, [0.0, slice as f64 * 2.0, 0.0]),
            plane_orientation(syntax, coronal_iop),
            mr_image_frame_type(syntax, &["ORIGINAL", "PRIMARY", "M", "SE", "M", "FFE", "P"]),
        ]);
    }
    let bytes = spec.build();
    let dir = TempDir::new("enhanced_orientation_split");
    dir.write("orient.dcm", &bytes);
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 2, "orientation/type volumes: {series}");
    for volume in volumes {
        assert_eq!(volume["slices"], json!(2));
        let description = volume["description"].as_str().unwrap().to_lowercase();
        assert!(
            description.contains("orientation") || description.contains("frame_type"),
            "description: {description}"
        );
    }
    let uid_a = volumes
        .iter()
        .find(|volume| {
            probe_json(&dir, volume["uid"].as_str().unwrap(), "0,0,0")["value"] == json!(10.0)
        })
        .expect("axial magnitude volume")
        .clone();
    let uid_b = volumes
        .iter()
        .find(|volume| {
            probe_json(&dir, volume["uid"].as_str().unwrap(), "0,0,0")["value"] == json!(100.0)
        })
        .expect("coronal phase volume")
        .clone();
    assert_ne!(uid_a["uid"], uid_b["uid"]);
    assert_eq!(
        probe_json(&dir, uid_a["uid"].as_str().unwrap(), "0,0,1")["value"],
        json!(11.0)
    );
    assert_eq!(
        probe_json(&dir, uid_b["uid"].as_str().unwrap(), "0,0,1")["value"],
        json!(101.0)
    );
}

#[test]
fn classic_interleaved_multi_echo_volumes_are_split() {
    let dir = TempDir::new("classic_multi_echo");
    let uid = "1.2.3.classic.echo";
    for echo_index in 0..2usize {
        for slice in 0..2usize {
            let value = (echo_index * 50 + slice * 10) as i32;
            let mut spec = ImageSpec::new(uid, 1, 1, vec![value]);
            spec.ipp = [0.0, 0.0, slice as f64 * 2.0];
            spec.slice_spacing_hint = Some(2.0);
            spec.instance_number = (echo_index * 10 + slice + 1) as i32;
            spec.extra_elements = vec![
                explicit_elem(
                    TAG_ECHO_TIME,
                    "DS",
                    (10.0 * (echo_index + 1) as f64).to_string().as_bytes(),
                ),
                explicit_elem(
                    TAG_ECHO_NUMBERS,
                    "IS",
                    (echo_index + 1).to_string().as_bytes(),
                ),
            ];
            dir.write(&format!("e{echo_index}_s{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 2, "expected two echo volumes: {series}");
    for volume in volumes {
        assert_eq!(volume["slices"], json!(2));
        let description = volume["description"].as_str().unwrap().to_lowercase();
        assert!(
            description.contains("echo")
                && (description.contains("10") || description.contains("20")),
            "description: {description}"
        );
    }
    let mut values = Vec::new();
    for volume in volumes {
        let uid = volume["uid"].as_str().unwrap();
        assert_ne!(uid, "1.2.3.classic.echo");
        values.push((
            probe_json(&dir, uid, "0,0,0")["value"].as_f64().unwrap() as i32,
            probe_json(&dir, uid, "0,0,1")["value"].as_f64().unwrap() as i32,
        ));
    }
    values.sort();
    assert_eq!(values, vec![(0, 10), (50, 60)]);
    let again = series_json(&dir);
    assert_eq!(series, again, "classic split ids must be stable");
}

#[test]
fn classic_interleaved_diffusion_and_dynamic_volumes_are_split() {
    let dir = TempDir::new("classic_diffusion_dynamic");
    let uid = "1.2.3.classic.diff";
    for b_index in 0..2usize {
        for slice in 0..2usize {
            let value = (b_index * 100 + slice * 10) as i32;
            let mut spec = ImageSpec::new(uid, 1, 1, vec![value]);
            spec.ipp = [0.0, 0.0, slice as f64 * 2.0];
            spec.slice_spacing_hint = Some(2.0);
            let b_value: f64 = if b_index == 0 { 0.0 } else { 1000.0 };
            spec.extra_elements = vec![explicit_elem(
                TAG_DIFFUSION_B_VALUE,
                "FD",
                &b_value.to_le_bytes(),
            )];
            dir.write(&format!("b{b_index}_s{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 2, "expected b-value volumes: {series}");
    for volume in volumes {
        let description = volume["description"].as_str().unwrap().to_lowercase();
        assert!(description.contains("b") || description.contains("diffusion"));
        assert!(description.contains("0") || description.contains("1000"));
    }

    let dynamic_dir = TempDir::new("classic_dynamic");
    let dynamic_uid = "1.2.3.classic.dynamic";
    for phase in 0..2usize {
        for slice in 0..2usize {
            let value = (phase * 100 + slice * 10) as i32;
            let mut spec = ImageSpec::new(dynamic_uid, 1, 1, vec![value]);
            spec.ipp = [0.0, 0.0, slice as f64 * 2.0];
            spec.slice_spacing_hint = Some(2.0);
            spec.extra_elements = vec![
                explicit_elem(
                    TAG_ACQUISITION_NUMBER,
                    "IS",
                    (phase + 1).to_string().as_bytes(),
                ),
                explicit_elem(
                    TAG_TEMPORAL_POSITION_IDENTIFIER,
                    "IS",
                    (phase + 1).to_string().as_bytes(),
                ),
            ];
            dynamic_dir.write(&format!("p{phase}_s{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let series = series_json(&dynamic_dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 2, "expected dynamic phase volumes: {series}");
    for volume in volumes {
        let description = volume["description"].as_str().unwrap().to_lowercase();
        assert!(
            description.contains("phase")
                || description.contains("temporal")
                || description.contains("acquisition"),
            "description: {description}"
        );
    }
}

#[test]
fn classic_unique_positions_keep_one_volume_despite_slice_varying_attributes() {
    let dir = TempDir::new("classic_pet_unique_positions");
    let uid = "1.2.3.classic.pet.unique";
    for slice in 0..6usize {
        let mut spec = ImageSpec::new(uid, 1, 1, vec![(slice * 10) as i32]);
        spec.ipp = [0.0, 0.0, slice as f64 * 4.0];
        spec.slice_spacing_hint = Some(4.0);
        spec.extra_elements = vec![
            explicit_elem(
                TAG_ACQUISITION_NUMBER,
                "IS",
                (slice + 1).to_string().as_bytes(),
            ),
            explicit_elem(
                TAG_FRAME_REFERENCE_TIME,
                "DS",
                (slice * 100).to_string().as_bytes(),
            ),
        ];
        dir.write(&format!("pet_{slice}.dcm"), &image_bytes(&spec));
    }
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(
        volumes.len(),
        1,
        "slice-varying attributes must not split unique positions: {series}"
    );
    assert_eq!(volumes[0]["uid"], json!(uid));
    assert_eq!(volumes[0]["slices"], json!(6));
    assert!(volumes[0].get("description").is_none());
    assert_eq!(probe_json(&dir, uid, "0,0,5")["value"], json!(50.0));
}

#[test]
fn classic_tilted_unique_positions_keep_one_volume() {
    let dir = TempDir::new("classic_tilted_unique");
    let uid = "1.2.3.classic.tilt.unique";
    for slice in 0..8usize {
        let z = slice as f64 * 2.0;
        let mut spec = ImageSpec::new(uid, 1, 1, vec![slice as i32]);
        spec.ipp = [0.3 * z, 0.0, z];
        spec.slice_spacing_hint = Some(2.0);
        spec.extra_elements = vec![explicit_elem(
            TAG_ACQUISITION_NUMBER,
            "IS",
            (slice + 1).to_string().as_bytes(),
        )];
        dir.write(&format!("tilt_{slice}.dcm"), &image_bytes(&spec));
    }
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(
        volumes.len(),
        1,
        "tilted slices with unique positions must stay one volume: {series}"
    );
    assert_eq!(volumes[0]["uid"], json!(uid));
    assert_eq!(volumes[0]["slices"], json!(8));
    let warnings = volumes[0]["warnings"].as_array().expect("warnings");
    assert!(
        warnings.iter().any(|warning| warning
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("gantry tilt")),
        "expected gantry tilt warning: {series}"
    );
}

#[test]
fn classic_split_prefers_coarse_volume_attributes_over_slice_varying_ones() {
    let dir = TempDir::new("classic_coarse_split");
    let uid = "1.2.3.classic.coarse";
    let mut counter = 0usize;
    for echo_index in 0..2usize {
        for slice in 0..3usize {
            let value = (echo_index * 100 + slice * 10) as i32;
            let mut spec = ImageSpec::new(uid, 1, 1, vec![value]);
            spec.ipp = [0.0, 0.0, slice as f64 * 2.0];
            spec.slice_spacing_hint = Some(2.0);
            spec.extra_elements = vec![
                explicit_elem(
                    TAG_ECHO_TIME,
                    "DS",
                    (10.0 * (echo_index + 1) as f64).to_string().as_bytes(),
                ),
                explicit_elem(
                    TAG_ECHO_NUMBERS,
                    "IS",
                    (echo_index + 1).to_string().as_bytes(),
                ),
                explicit_elem(
                    TAG_ACQUISITION_NUMBER,
                    "IS",
                    (counter + 1).to_string().as_bytes(),
                ),
                explicit_elem(
                    TAG_FRAME_REFERENCE_TIME,
                    "DS",
                    (1000 + counter * 10).to_string().as_bytes(),
                ),
            ];
            counter += 1;
            dir.write(&format!("e{echo_index}_s{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(
        volumes.len(),
        2,
        "slice-varying attributes must not shatter echo volumes: {series}"
    );
    for volume in volumes {
        assert_eq!(volume["slices"], json!(3));
        let description = volume["description"].as_str().unwrap().to_lowercase();
        assert!(
            description.contains("echo")
                && (description.contains("10") || description.contains("20")),
            "description: {description}"
        );
    }
}

#[test]
fn enhanced_mr_effective_echo_time_fd_parses_in_supported_syntaxes() {
    for syntax in [TestSyntax::Explicit, TestSyntax::Implicit, TestSyntax::Rle] {
        let mut spec = EnhancedSpec::new(syntax, "MR", 1, 1);
        spec.frames = vec![vec![5]];
        spec.shared_parts = vec![
            pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
            plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
            pixel_value_transformation(syntax, 1.0, 0.0),
        ];
        spec.per_frame_parts = vec![vec![
            plane_position(syntax, [0.0, 0.0, 0.0]),
            mr_echo(syntax, 15.5),
        ]];
        let image = parse_dicom(&spec.build())
            .unwrap_or_else(|err| panic!("{syntax:?} enhanced MR FD: {err}"));
        assert_eq!(image.frame_metadata.len(), 1);
        assert_eq!(image.frame_metadata[0].effective_echo_time, Some(15.5));
    }
}

#[test]
fn enhanced_slice_varying_attributes_do_not_split_unique_positions() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "MR", 1, 1);
    spec.series_uid = "1.2.3.enhanced.unique".to_string();
    spec.frames = (0..3).map(|index| vec![index]).collect();
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(2.0), Some(2.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..3)
        .map(|index| {
            vec![
                plane_position(syntax, [0.0, 0.0, index as f64 * 2.0]),
                mr_echo(syntax, 10.0 + index as f64 * 5.0),
            ]
        })
        .collect();
    let dir = TempDir::new("enhanced_unique_positions");
    dir.write("mr.dcm", &spec.build());
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(
        volumes.len(),
        1,
        "slice-varying attributes must not split unique positions: {series}"
    );
    assert_eq!(volumes[0]["uid"], json!(spec.series_uid));
    assert_eq!(volumes[0]["slices"], json!(3));
    assert!(volumes[0].get("description").is_none());
}

#[test]
fn enhanced_large_multiframe_over_old_limit_is_listed_and_probed() {
    let rows = 512usize;
    let cols = 512usize;
    let frames = 65usize;
    assert!(rows * cols * frames > 16_777_216);
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "CT", rows as u16, cols as u16);
    spec.series_uid = "1.2.3.enhanced.large".to_string();
    spec.frames = (0..frames)
        .map(|index| vec![(index % 60000) as i32; rows * cols])
        .collect();
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(2.0), Some(2.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..frames)
        .map(|index| vec![plane_position(syntax, [0.0, 0.0, index as f64 * 2.0])])
        .collect();
    let dir = TempDir::new("enhanced_large_multiframe");
    dir.write("large.dcm", &spec.build());

    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(
        volumes.len(),
        1,
        "large enhanced file must be listed: {series}"
    );
    assert_eq!(volumes[0]["uid"], json!(spec.series_uid));
    assert_eq!(volumes[0]["slices"], json!(frames));
    assert!(volumes[0].get("description").is_none());

    let probe = probe_json(&dir, &spec.series_uid, "0,0,64");
    assert_eq!(probe["value"], json!(64.0));
}

#[test]
fn enhanced_decode_memory_budget_is_configurable_and_rejects_oversized_files() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "CT", 512, 512);
    spec.series_uid = "1.2.3.enhanced.budget".to_string();
    spec.frames = vec![vec![1; 512 * 512]; 3];
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..3)
        .map(|index| vec![plane_position(syntax, [0.0, 0.0, index as f64])])
        .collect();
    let dir = TempDir::new("enhanced_budget");
    dir.write("budget.dcm", &spec.build());
    let output = cli_trasluz_with_env(
        &["series".to_string(), dir_arg(dir.path())],
        "TRASLUZ_DECODE_MEMORY_MB",
        "1",
    );
    assert!(
        was_done(&output),
        "series failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("series JSON");
    assert_eq!(parsed["series"], json!([]));
    let skipped = parsed["skipped"].as_array().expect("skipped");
    assert_eq!(skipped.len(), 1);
    let reason = skipped[0]["reason"].as_str().unwrap().to_lowercase();
    assert!(
        reason.contains("memory") && reason.contains("limit"),
        "budget skip reason: {reason}"
    );
}

#[test]
fn enhanced_selected_frame_does_not_decode_corrupt_unrequested_rle_frames() {
    let syntax = TestSyntax::Rle;
    let mut spec = EnhancedSpec::new(syntax, "CT", 1, 1);
    spec.series_uid = "1.2.3.enhanced.selective".to_string();
    spec.frames = vec![vec![7], vec![8], vec![9]];
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..3)
        .map(|index| vec![plane_position(syntax, [0.0, 0.0, index as f64])])
        .collect();
    let mut bytes = spec.build();
    let pixel_tag = tag_bytes(TAG_PIXEL_DATA);
    let pixel_pos = bytes
        .windows(pixel_tag.len())
        .rposition(|window| window == pixel_tag)
        .expect("PixelData tag");
    let mut item_pos = pixel_pos + 12;
    let bot_len = u32::from_le_bytes([
        bytes[item_pos + 4],
        bytes[item_pos + 5],
        bytes[item_pos + 6],
        bytes[item_pos + 7],
    ]) as usize;
    item_pos += 8 + bot_len;
    let first_len = u32::from_le_bytes([
        bytes[item_pos + 4],
        bytes[item_pos + 5],
        bytes[item_pos + 6],
        bytes[item_pos + 7],
    ]) as usize;
    item_pos += 8 + first_len;
    // Corrupt the second frame's RLE header (declared segment count = 0).
    bytes[item_pos + 8..item_pos + 12].copy_from_slice(&0u32.to_le_bytes());

    let dir = TempDir::new("enhanced_selective_rle");
    dir.write("selective.dcm", &bytes);
    let series = series_json(&dir);
    assert_eq!(series["series"][0]["slices"], json!(3));
    let probe = probe_json(&dir, &spec.series_uid, "0,0,0");
    assert_eq!(probe["value"], json!(7.0));
}

#[test]
fn legacy_multiframe_without_positions_is_skipped_clearly() {
    let mut spec = ImageSpec::new(
        "1.2.3.legacy.multiframe",
        2,
        2,
        vec![1, 2, 3, 4, 5, 6, 7, 8],
    );
    spec.modality = "US".to_string();
    spec.number_of_frames = Some(2);
    let mut bytes = file_meta(TS_EXPLICIT_LE);
    bytes.extend_from_slice(&explicit_elem(
        TAG_SERIES_UID,
        "UI",
        b"1.2.3.legacy.multiframe",
    ));
    bytes.extend_from_slice(&explicit_elem(TAG_MODALITY, "CS", b"US"));
    bytes.extend_from_slice(&explicit_elem(TAG_ROWS, "US", &2u16.to_le_bytes()));
    bytes.extend_from_slice(&explicit_elem(TAG_COLS, "US", &2u16.to_le_bytes()));
    bytes.extend_from_slice(&explicit_elem(
        TAG_BITS_ALLOCATED,
        "US",
        &16u16.to_le_bytes(),
    ));
    bytes.extend_from_slice(&explicit_elem(
        TAG_PIXEL_REPRESENTATION,
        "US",
        &0u16.to_le_bytes(),
    ));
    bytes.extend_from_slice(&explicit_elem(
        TAG_SAMPLES_PER_PIXEL,
        "US",
        &1u16.to_le_bytes(),
    ));
    bytes.extend_from_slice(&explicit_elem(TAG_NUMBER_OF_FRAMES, "IS", b"2"));
    bytes.extend_from_slice(&explicit_elem(TAG_PIXEL_DATA, "OW", &[0; 16]));
    let err = parse_dicom(&bytes).expect_err("legacy multiframe without positions must be skipped");
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("multi-frame") || message.contains("multiframe"),
        "message: {message}"
    );
    assert!(
        message.contains("position") || message.contains("ultrasound") || message.contains("xa"),
        "message: {message}"
    );
    assert!(
        message.contains("not supported") || message.contains("unsupported"),
        "message: {message}"
    );
    let dir = TempDir::new("legacy_multiframe_skipped");
    dir.write("legacy.dcm", &bytes);
    let series = series_json(&dir);
    assert_eq!(series["series"], json!([]));
    let skipped = series["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 1);
    let reason = skipped[0]["reason"].as_str().unwrap().to_lowercase();
    assert!(
        reason.contains("multi-frame") && reason.contains("position"),
        "skip reason: {reason}"
    );
}

#[test]
fn enhanced_all_supported_transfer_syntaxes_parse_frames() {
    let rows = 2usize;
    let cols = 2usize;
    let frames_samples = vec![vec![1, 2, 3, 4], vec![5, 6, 7, 8]];
    for syntax in [TestSyntax::Explicit, TestSyntax::Implicit, TestSyntax::Rle] {
        let mut spec = EnhancedSpec::new(syntax, "CT", rows as u16, cols as u16);
        spec.frames = frames_samples.clone();
        spec.shared_parts = vec![
            pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
            plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
            pixel_value_transformation(syntax, 1.0, 0.0),
        ];
        spec.per_frame_parts = vec![
            vec![plane_position(syntax, [0.0, 0.0, 0.0])],
            vec![plane_position(syntax, [0.0, 0.0, 1.0])],
        ];
        let image = parse_dicom(&spec.build()).unwrap_or_else(|err| panic!("{syntax:?}: {err}"));
        assert_eq!(image.frames.len(), 2);
        assert_eq!(image.frames[0].samples, vec![1, 2, 3, 4]);
        assert_eq!(image.frames[1].samples, vec![5, 6, 7, 8]);
        assert_eq!(image.frame_metadata[1].image_position, [0.0, 0.0, 1.0]);
    }
    // JPEG Lossless Process 14 and SV1.
    for (ts_uid, expected_ts) in [
        (TS_JPEG_LOSSLESS_P14, TransferSyntax::JpegLosslessProcess14),
        (TS_JPEG_LOSSLESS_SV1, TransferSyntax::JpegLosslessSv1),
    ] {
        let syntax = TestSyntax::Explicit;
        let mut spec = ImageSpec::new("1.2.3.enhanced.jpeg", rows as u16, cols as u16, vec![]);
        spec.syntax = syntax;
        spec.number_of_frames = Some(2);
        spec.extra_elements = vec![
            seq(
                syntax,
                TAG_SHARED_FG,
                &[fg_item(
                    syntax,
                    &[
                        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
                        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
                        pixel_value_transformation(syntax, 1.0, 0.0),
                    ],
                )],
                false,
            ),
            seq(
                syntax,
                TAG_PER_FRAME_FG,
                &[
                    fg_item(syntax, &[plane_position(syntax, [0.0, 0.0, 0.0])]),
                    fg_item(syntax, &[plane_position(syntax, [0.0, 0.0, 1.0])]),
                ],
                false,
            ),
        ];
        let frames_u16 = [vec![1u16, 2, 3, 4], vec![5u16, 6, 7, 8]];
        let fragments: Vec<Vec<u8>> = frames_u16
            .iter()
            .map(|samples| {
                encode_lossless_jpeg(&LosslessJpegSpec {
                    width: cols,
                    height: rows,
                    precision: 12,
                    predictor: 1,
                    point_transform: 0,
                    restart_interval: 0,
                    samples,
                })
            })
            .collect();
        let mut bot = Vec::new();
        let mut offset = 0u32;
        for fragment in &fragments {
            bot.push(offset);
            offset += 8 + fragment.len() as u32;
        }
        let bytes = jpeg_dicom_file(&spec, ts_uid, &bot, &fragments);
        let image =
            parse_dicom(&bytes).unwrap_or_else(|err| panic!("{ts_uid} enhanced JPEG: {err}"));
        assert_eq!(image.transfer_syntax, expected_ts);
        assert_eq!(image.frames.len(), 2);
        assert_eq!(image.frames[0].samples, vec![1, 2, 3, 4]);
        assert_eq!(image.frames[1].samples, vec![5, 6, 7, 8]);
        assert_eq!(image.frame_metadata[1].image_position, [0.0, 0.0, 1.0]);
    }
}

#[test]
fn hostile_functional_group_sequences_fail_cleanly() {
    let syntax = TestSyntax::Explicit;
    // NumberOfFrames / PerFrameFunctionalGroups item count mismatch.
    let mut spec = EnhancedSpec::new(syntax, "CT", 1, 1);
    spec.frames = vec![vec![1]];
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
    ];
    spec.per_frame_parts = vec![vec![plane_position(syntax, [0.0, 0.0, 0.0])]];
    let mut mismatch = spec.build();
    // Replace NumberOfFrames "1" with "2" in the explicit dataset.
    let needle = explicit_elem(TAG_NUMBER_OF_FRAMES, "IS", b"1");
    let replacement = explicit_elem(TAG_NUMBER_OF_FRAMES, "IS", b"2");
    let pos = mismatch
        .windows(needle.len())
        .position(|window| window == needle)
        .expect("NumberOfFrames element");
    mismatch.splice(pos..pos + needle.len(), replacement);
    let err = parse_dicom(&mismatch).expect_err("mismatched frame/item count must fail");
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("frame") && message.contains("item"),
        "message: {message}"
    );

    // Deeply nested sequences inside a functional group item must be rejected
    // at the depth bound, never panic or recurse without limit.
    let mut nested = explicit_elem((0x0008, 0x0008), "CS", b"X");
    for _ in 0..80 {
        nested = seq(
            syntax,
            (0x0008, 0x1140),
            &[fg_item(syntax, &[nested])],
            false,
        );
    }
    let mut deep = EnhancedSpec::new(syntax, "CT", 1, 1);
    deep.frames = vec![vec![1]];
    deep.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        nested,
    ];
    deep.per_frame_parts = vec![vec![plane_position(syntax, [0.0, 0.0, 0.0])]];
    assert!(parse_dicom(&deep.build()).is_err());

    // Every prefix of a valid enhanced file must either parse or error
    // cleanly (no panic, no out-of-bounds).
    let mut valid = EnhancedSpec::new(syntax, "CT", 1, 1);
    valid.frames = vec![vec![7]];
    valid.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
    ];
    valid.per_frame_parts = vec![vec![plane_position(syntax, [0.0, 0.0, 0.0])]];
    let valid_bytes = valid.build();
    for cut in 0..valid_bytes.len() {
        let result = std::panic::catch_unwind(|| parse_dicom(&valid_bytes[..cut]));
        assert!(result.is_ok(), "panic on enhanced prefix {cut}");
    }
    parse_dicom(&valid_bytes).expect("full enhanced file parses");
}

#[test]
fn enhanced_metadata_only_many_frames_stays_bounded() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "CT", 1, 1);
    spec.frames = (0..256).map(|index| vec![index]).collect();
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..256)
        .map(|index| vec![plane_position(syntax, [0.0, 0.0, index as f64])])
        .collect();
    let dir = TempDir::new("enhanced_many_frames");
    dir.write("many.dcm", &spec.build());
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 1);
    assert_eq!(volumes[0]["slices"], json!(256));
}

#[test]
fn dimension_description_label_uses_ps36_tag_0020_9421() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "MR", 1, 1);
    spec.series_uid = "1.2.3.7001.dimlabel".to_string();
    spec.top_level_extra.push(dimension_index_sequence(
        syntax,
        &[("PhaseName", TAG_ACQUISITION_NUMBER, None)],
    ));
    spec.top_level_extra
        .push(dimension_organization_sequence(syntax));
    spec.frames = vec![vec![10], vec![20]];
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = vec![
        vec![
            plane_position(syntax, [0.0, 0.0, 0.0]),
            frame_content(syntax, &[1], None, None),
        ],
        vec![
            plane_position(syntax, [0.0, 0.0, 0.0]),
            frame_content(syntax, &[2], None, None),
        ],
    ];
    let dir = TempDir::new("dimension_label_tag");
    dir.write("dimlabel.dcm", &spec.build());
    let series = series_json(&dir);
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(
        volumes.len(),
        2,
        "duplicate positions split by dimension: {series}"
    );
    for volume in volumes {
        let description = volume["description"]
            .as_str()
            .expect("description")
            .to_lowercase();
        assert!(
            description.contains("phasename"),
            "DimensionDescriptionLabel (0020,9421) must be read: {description}"
        );
    }
}

#[test]
fn many_dimensions_split_cost_is_bounded() {
    let syntax = TestSyntax::Explicit;
    let dimensions: Vec<(String, Tag, Option<Tag>)> = (0..128)
        .map(|index| (format!("dim{index}"), TAG_ACQUISITION_NUMBER, None))
        .collect();
    let dimension_refs: Vec<(&str, Tag, Option<Tag>)> = dimensions
        .iter()
        .map(|(label, tag, group)| (label.as_str(), *tag, *group))
        .collect();
    let mut spec = EnhancedSpec::new(syntax, "MR", 1, 1);
    spec.series_uid = "1.2.3.7001.manydim".to_string();
    spec.top_level_extra
        .push(dimension_index_sequence(syntax, &dimension_refs));
    spec.top_level_extra
        .push(dimension_organization_sequence(syntax));
    spec.frames = (0..800).map(|index| vec![index % 200]).collect();
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..800)
        .map(|frame| {
            let values: Vec<u32> = (0..128).map(|_| frame as u32).collect();
            vec![
                plane_position(syntax, [0.0, 0.0, (frame % 8) as f64]),
                frame_content(syntax, &values, None, None),
            ]
        })
        .collect();
    let dir = TempDir::new("many_dimensions_bound");
    dir.write("manydim.dcm", &spec.build());
    let start = std::time::Instant::now();
    let series = series_json(&dir);
    let elapsed = start.elapsed();
    assert!(
        elapsed.as_secs_f64() < 8.0,
        "splitting 800 frames x 128 dimensions took {:.2}s",
        elapsed.as_secs_f64()
    );
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 800);
}

#[test]
fn shared_large_stack_id_is_not_copied_per_frame() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "CT", 1, 1);
    spec.series_uid = "1.2.3.7001.sharedstack".to_string();
    spec.frames = vec![vec![1]; 20_000];
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
        text(syntax, TAG_STACK_ID, "SH", &"S".repeat(60_000)),
    ];
    spec.per_frame_parts = (0..20_000)
        .map(|frame| vec![plane_position(syntax, [0.0, 0.0, frame as f64])])
        .collect();
    let dir = TempDir::new("shared_large_stack");
    let bytes = spec.build();
    assert!(
        bytes.len() < 2_000_000,
        "hostile file size: {}",
        bytes.len()
    );
    dir.write("shared.dcm", &bytes);
    let start = std::time::Instant::now();
    let series = series_json(&dir);
    let elapsed = start.elapsed();
    assert!(
        elapsed.as_secs_f64() < 15.0,
        "series with shared 60 kB StackID took {:.2}s",
        elapsed.as_secs_f64()
    );
    let volumes = series["series"].as_array().expect("series");
    assert_eq!(volumes.len(), 1, "shared StackID volume: {series}");
    assert_eq!(volumes[0]["slices"], json!(20_000));
}

#[test]
fn metadata_memory_budget_accounts_for_string_payloads() {
    let syntax = TestSyntax::Explicit;
    let mut spec = EnhancedSpec::new(syntax, "CT", 1, 1);
    spec.series_uid = "1.2.3.7001.stringbudget".to_string();
    spec.frames = vec![vec![1]; 128];
    spec.shared_parts = vec![
        pixel_measures(syntax, [1.0, 1.0], Some(1.0), Some(1.0)),
        plane_orientation(syntax, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        pixel_value_transformation(syntax, 1.0, 0.0),
    ];
    spec.per_frame_parts = (0..128)
        .map(|frame| {
            let stack_id = format!("{:0>40000}", frame);
            vec![
                plane_position(syntax, [0.0, 0.0, frame as f64]),
                frame_content(syntax, &[], Some(&stack_id), None),
            ]
        })
        .collect();
    let dir = TempDir::new("string_budget");
    dir.write("strings.dcm", &spec.build());
    let output = cli_trasluz_with_env(
        &["series".to_string(), dir_arg(dir.path())],
        "TRASLUZ_DECODE_MEMORY_MB",
        "4",
    );
    assert!(
        was_done(&output),
        "series failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("series JSON");
    assert_eq!(
        parsed["series"],
        json!([]),
        "metadata string payloads over budget must be rejected, not silently retained"
    );
    let skipped = parsed["skipped"].as_array().expect("skipped");
    let reason = skipped
        .iter()
        .filter_map(|entry| entry["reason"].as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let reason = reason.to_lowercase();
    assert!(
        reason.contains("memory") && reason.contains("limit"),
        "budget skip reason: {reason}"
    );
}
