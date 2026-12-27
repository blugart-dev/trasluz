#![allow(dead_code)]

#[path = "../common/mod.rs"]
mod common;
mod files;
mod splitting;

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
