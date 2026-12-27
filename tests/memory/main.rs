//! Small files that expand to a lot take little memory, and those that are
//! large for a reason still open.

#[path = "../common/mod.rs"]
mod common;
#[path = "../common/counting.rs"]
mod counting;
mod files;
mod zips;

use std::path::Path;

use common::doctor::*;
use common::pack::Packer;
use common::*;
use counting::{MB, alone, within};
use trasluz::dicom::parse_dicom;
use trasluz::doctor::{DoctorOptions, DoctorReport, Language, diagnose_path, to_json};
use trasluz::volume::scan_directory;

/// What the hostile files of these tests expand to.
const HUGE: usize = 100 * MB;
/// Far more than their images need, far less than they expand to.
const ENOUGH: usize = 40 * MB;

const DEFLATED: &str = "1.2.840.10008.1.2.1.99";
const UID: &str = "1.2.3.910";
const PRIVATE: Tag = (0x0029, 0x1099);
const PER_FRAME_GROUPS: Tag = (0x5200, 0x9230);

fn header(tag: Tag, vr: &str, len: usize) -> Vec<u8> {
    let mut out = tag_bytes(tag).to_vec();
    out.extend_from_slice(vr.as_bytes());
    if matches!(vr, "OB" | "OW" | "SQ" | "UN") {
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&(len as u32).to_le_bytes());
    } else {
        out.extend_from_slice(&(len as u16).to_le_bytes());
    }
    out
}

const OPEN: usize = 0xFFFF_FFFF;

fn delimiter(tag: Tag) -> Vec<u8> {
    [&tag_bytes(tag)[..], &[0; 4]].concat()
}

fn spec(number: usize) -> ImageSpec {
    let samples = (0..256).map(|at| (at * 37 + number) as i32 % 4000);
    let mut spec = slice_spec(UID, 16, 16, samples.collect(), [0.0, 0.0, number as f64]);
    spec.instance_number = number as i32 + 1;
    add_text(&mut spec, TAG_STUDY_UID, "UI", "1.2.3.911");
    spec
}

/// The pixel data element of `spec`.
fn pixels(spec: &ImageSpec) -> Vec<u8> {
    let all = image_dataset_bytes(spec);
    all[metadata_dataset_bytes(spec).len()..].to_vec()
}

fn deflated(data: Packer) -> Vec<u8> {
    let mut out = file_meta(DEFLATED);
    out.extend(pad_even(data.finish(), 0));
    out
}

type Shape = fn(&mut Packer, usize);

fn private(out: &mut Packer, size: usize) {
    out.bytes(&header(PRIVATE, "OB", size)).fill(&[0], size);
}

fn in_a_sequence(out: &mut Packer, size: usize) {
    out.bytes(&header(PRIVATE, "SQ", OPEN));
    out.bytes(&header_item());
    private(out, size);
    out.bytes(&delimiter(TAG_ITEM_DELIM));
    out.bytes(&delimiter(TAG_SEQ_DELIM));
}

fn header_item() -> Vec<u8> {
    [tag_bytes(TAG_ITEM), 0xFFFF_FFFFu32.to_le_bytes()].concat()
}

fn in_a_frame_group(out: &mut Packer, size: usize) {
    out.bytes(&header(PER_FRAME_GROUPS, "SQ", OPEN));
    out.bytes(&header_item());
    private(out, size);
    out.bytes(&delimiter(TAG_ITEM_DELIM));
    out.bytes(&delimiter(TAG_SEQ_DELIM));
}

/// Elements of no use and without a value.
fn in_tiny_elements(out: &mut Packer, size: usize) {
    out.fill(&header(PRIVATE, "LO", 0), size / 4);
}

/// Values of two bytes that become texts of their own.
fn many_values(out: &mut Packer, size: usize) {
    let size = size / 4;
    out.bytes(&header(TAG_IMAGE_TYPE, "UN", size))
        .fill(b"A\\", size);
}

/// Elements of eight bytes, each worth a warning.
fn many_warnings(out: &mut Packer, size: usize) {
    out.fill(&header((0x0018, 0x9087), "US", 0), size / 4);
}

/// Sequences that are looked at, over and over and without items.
fn empty_groups(out: &mut Packer, size: usize) {
    let empty = [
        header(PER_FRAME_GROUPS, "SQ", OPEN),
        delimiter(TAG_SEQ_DELIM),
    ]
    .concat();
    out.fill(&empty, size / 20 * 20);
}

/// The same with one of which only its presence matters.
fn empty_tables(out: &mut Packer, size: usize) {
    out.fill(&header((0x0028, 0x3000), "SQ", 0), size / 12 * 12);
}

fn empty_groups_in_a_frame(out: &mut Packer, size: usize) {
    let position = header((0x0020, 0x9113), "SQ", 0);
    let item = [
        header_item(),
        position.repeat(2000),
        delimiter(TAG_ITEM_DELIM),
    ]
    .concat();
    out.bytes(&header(PER_FRAME_GROUPS, "SQ", OPEN));
    out.fill(&item, size / item.len() * item.len());
    out.bytes(&delimiter(TAG_SEQ_DELIM));
}

fn needed_text(out: &mut Packer, size: usize) {
    out.bytes(&header(TAG_SERIES_DESCRIPTION, "UN", size))
        .fill(b" ", size);
}

/// Each with the shape of what is too large, and whether the image opens.
const SHAPES: [(&str, Shape, bool); 10] = [
    ("private element", private, true),
    ("inside a sequence", in_a_sequence, true),
    ("inside a frame group", in_a_frame_group, true),
    ("tiny elements", in_tiny_elements, true),
    ("many values", many_values, false),
    ("many warnings", many_warnings, false),
    ("needed text", needed_text, false),
    ("empty groups", empty_groups, false),
    ("empty tables", empty_tables, false),
    ("empty groups in a frame", empty_groups_in_a_frame, false),
];

fn check(path: &Path) -> DoctorReport {
    diagnose_path(path, &DoctorOptions::new(Language::En, false)).expect("a report")
}

fn hostile(number: usize, shape: Shape) -> Packer {
    let mut data = Packer::new();
    data.bytes(&metadata_dataset_bytes(&spec(number)));
    shape(&mut data, HUGE);
    data.bytes(&pixels(&spec(number)));
    data
}

/// 64 frames of 1024 x 1024 in colour.
fn large_cine() -> Packer {
    let mut out = Packer::new();
    out.bytes(&explicit_elem(TAG_STUDY_UID, "UI", b"1.2.3.911"));
    out.bytes(&explicit_elem(TAG_SERIES_UID, "UI", UID.as_bytes()));
    out.bytes(&explicit_elem(TAG_MODALITY, "CS", b"US"));
    for (tag, value) in [
        (TAG_ROWS, 1024u16),
        (TAG_COLS, 1024),
        (TAG_SAMPLES_PER_PIXEL, 3),
        (TAG_BITS_ALLOCATED, 8),
    ] {
        out.bytes(&explicit_elem(tag, "US", &value.to_le_bytes()));
    }
    out.bytes(&explicit_elem((0x0028, 0x0004), "CS", b"RGB"));
    out.bytes(&explicit_elem(TAG_NUMBER_OF_FRAMES, "IS", b"64"));
    let size = 64 * 1024 * 1024 * 3;
    out.bytes(&header(TAG_PIXEL_DATA, "OW", size))
        .fill(&[1, 2, 3, 4], size);
    out
}

fn packed(name: &str, data: Packer) -> PackedEntry {
    PackedEntry {
        name: name.to_string(),
        method: 8,
        crc: data.crc32(),
        len: data.len,
        payload: data.finish(),
    }
}

fn write_zip(dir: &TempDir, entries: &[PackedEntry]) -> std::path::PathBuf {
    let path = dir.path().join("study.zip");
    std::fs::write(&path, zip_packed(entries)).unwrap();
    path
}

/// Everything that the parser looks at, among things that it does not, in
/// every way of writing a sequence.
fn rich_dataset(undefined: bool) -> Vec<u8> {
    let item = |parts: &[Vec<u8>]| {
        if undefined {
            item_undefined(&parts.concat())
        } else {
            item_defined(&parts.concat())
        }
    };
    let text = |tag, vr, text: &str| explicit_elem(tag, vr, text.as_bytes());
    let sequence = |tag, items: &[Vec<u8>]| sequence_explicit(tag, items, undefined);
    let unknown = |tag: Tag, body: &[u8]| {
        // Sequences of unknown VR hold implicit VR.
        [
            header(tag, "UN", OPEN),
            body.to_vec(),
            delimiter(TAG_SEQ_DELIM),
        ]
        .concat()
    };
    let private = sequence(
        PRIVATE,
        &[
            item(&[text((0x0008, 0x0060), "CS", "XX"), vec![]]),
            item(&[]),
        ],
    );
    let group = |position: &str, content: u32| {
        item(&[
            private.clone(),
            // Not a double: a warning.
            text((0x0018, 0x9087), "DS", "3"),
            sequence(
                (0x0020, 0x9113),
                &[item(&[
                    text((0x0020, 0x0032), "DS", position),
                    text((0x0010, 0x0010), "PN", "NOT^WANTED"),
                ])],
            ),
            sequence(
                (0x0020, 0x9111),
                &[item(&[
                    explicit_elem((0x0020, 0x9157), "UL", &content.to_le_bytes()),
                    text((0x0020, 0x9056), "SH", "1"),
                    private.clone(),
                ])],
            ),
        ])
    };
    let position = unknown(
        (0x0020, 0x9116),
        &item_undefined(&implicit_elem((0x0020, 0x0037), b"1\\0\\0\\0\\1\\0")),
    );
    [
        text((0x0008, 0x0005), "CS", "ISO_IR 192"),
        text((0x0008, 0x0008), "CS", "ORIGINAL\\PRIMARY\\M"),
        text((0x0008, 0x0016), "UI", "1.2.840.10008.5.1.4.1.1.4.1"),
        text((0x0008, 0x0060), "CS", "MR"),
        text((0x0008, 0x103E), "LO", "Descripción"),
        private.clone(),
        text((0x0010, 0x0010), "PN", "Muñoz^Ana"),
        unknown((0x0011, 0x1001), &item_undefined(&[])),
        text((0x0020, 0x000D), "UI", "1.2.3.911"),
        text((0x0020, 0x000E), "UI", UID),
        text((0x0020, 0x0013), "IS", "not a number"),
        sequence(
            (0x0020, 0x9221),
            &[item(&[text((0x0020, 0x9164), "UI", "1.2.3.4.5")])],
        ),
        sequence(
            (0x0020, 0x9222),
            &[item(&[
                explicit_elem((0x0020, 0x9165), "AT", &[0x20, 0, 0x32, 0]),
                private.clone(),
                text((0x0020, 0x9421), "LO", "Position"),
            ])],
        ),
        explicit_elem((0x0028, 0x0002), "US", &[1, 0]),
        text((0x0028, 0x0004), "CS", "MONOCHROME2"),
        text((0x0028, 0x0008), "IS", "2"),
        explicit_elem((0x0028, 0x0010), "US", &[4, 0]),
        explicit_elem((0x0028, 0x0011), "US", &[3, 0]),
        explicit_elem((0x0028, 0x0100), "US", &[16, 0]),
        explicit_elem((0x0028, 0x0101), "US", &[12, 0]),
        explicit_elem((0x0028, 0x0102), "US", &[11, 0]),
        explicit_elem((0x0028, 0x0103), "US", &[0, 0]),
        sequence(
            (0x5200, 0x9229),
            &[item(&[
                position,
                sequence(
                    (0x0028, 0x9110),
                    &[item(&[text((0x0028, 0x0030), "DS", "0.5\\0.5")])],
                ),
            ])],
        ),
        sequence(
            (0x5200, 0x9230),
            &[group("0\\0\\0", 1), group("0\\0\\2", 2)],
        ),
        explicit_elem(
            TAG_PIXEL_DATA,
            "OW",
            &(0..24u16)
                .flat_map(|at| (at * 111).to_le_bytes())
                .collect::<Vec<_>>(),
        ),
        text((0xFFFC, 0xFFFC), "OB", "padding"),
    ]
    .concat()
}

/// What a file holds in place of the filling, and around it.
struct Padded {
    before: Vec<u8>,
    filling: usize,
    after: Vec<u8>,
}
