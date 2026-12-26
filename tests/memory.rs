//! Small files that expand to a lot take little memory, and those that are
//! large for a reason still open.

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use common::doctor::*;
use common::pack::Packer;
use common::*;
use trasluz::dicom::parse_dicom;
use trasluz::doctor::{DoctorOptions, DoctorReport, Language, diagnose_path, to_json};
use trasluz::volume::scan_directory;

/// Counts the bytes in use, and the most there were at once.
struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

fn taken(bytes: usize) {
    let now = NOW.fetch_add(bytes, Ordering::Relaxed) + bytes;
    MOST.fetch_max(now, Ordering::Relaxed);
}

// SAFETY: everything is left to the system; this only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        taken(layout.size());
        // SAFETY: the caller keeps the same promises.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        // SAFETY: the caller keeps the same promises.
        unsafe { System.dealloc(place, layout) };
        NOW.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, place: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // As if both were there for a moment, which they often are.
        taken(size);
        // SAFETY: the caller keeps the same promises.
        let moved = unsafe { System.realloc(place, layout, size) };
        NOW.fetch_sub(layout.size(), Ordering::Relaxed);
        moved
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// One test at a time, or they would count each other.
fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

const MB: usize = 1 << 20;
/// What the hostile files of these tests expand to.
const HUGE: usize = 100 * MB;
/// Far more than their images need, far less than they expand to.
const ENOUGH: usize = 40 * MB;

#[track_caller]
fn within<T>(limit: usize, what: &str, work: impl FnOnce() -> T) -> T {
    let before = NOW.load(Ordering::Relaxed);
    MOST.store(before, Ordering::Relaxed);
    let result = work();
    let most = MOST.load(Ordering::Relaxed) - before;
    assert!(
        most <= limit,
        "{what}: {} MB, over {} MB",
        most / MB,
        limit / MB
    );
    result
}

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

#[test]
fn a_deflated_file_takes_what_its_image_needs() {
    let _alone = alone();
    for (name, shape, opens) in SHAPES {
        let dir = TempDir::new("memory-shape");
        let file = deflated(hostile(0, shape));
        assert!(file.len() < 2 * MB);
        dir.write("IM0", &file);

        let scan = within(ENOUGH, name, || scan_directory(dir.path()).unwrap());
        assert_eq!(scan.volumes.len(), usize::from(opens), "{name}");
        if opens {
            let raw: Vec<i32> = (0..256)
                .map(|at| scan.volumes[0].data[0].raw_value(at).unwrap())
                .collect();
            assert_eq!(raw, spec(0).samples, "{name}");
        } else {
            let reason = &scan.skipped[0].reason;
            assert!(reason.contains("a limit of Trasluz"), "{name}: {reason}");
        }

        let report = within(ENOUGH, name, || check(dir.path()));
        assert_eq!(report.summary.open_image_count, usize::from(opens));
    }
}

#[test]
fn several_at_once_take_little_more_than_one() {
    let _alone = alone();
    let dir = TempDir::new("memory-parallel");
    for number in 0..8 {
        dir.write(&format!("IM{number}"), &deflated(hostile(number, private)));
    }
    let scan = within(ENOUGH, "scan", || scan_directory(dir.path()).unwrap());
    assert_eq!(scan.volumes.len(), 1);
    assert_eq!(scan.volumes[0].slices, 8);
    let report = within(ENOUGH, "doctor", || check(dir.path()));
    assert_eq!(report.summary.open_image_count, 8);
}

#[test]
fn pixels_that_the_image_has_no_place_for_are_not_kept() {
    let _alone = alone();
    let dir = TempDir::new("memory-surplus");
    let mut data = Packer::new();
    data.bytes(&metadata_dataset_bytes(&spec(0)));
    data.bytes(&header(TAG_PIXEL_DATA, "OW", HUGE))
        .fill(&[1], HUGE);
    dir.write("IM0", &deflated(data));
    let scan = within(ENOUGH, "scan", || scan_directory(dir.path()).unwrap());
    let reason = &scan.skipped[0].reason;
    assert!(
        reason.contains("does not match expected 512 bytes"),
        "{reason}"
    );
    let report = within(ENOUGH, "doctor", || check(dir.path()));
    assert_eq!(report.summary.open_image_count, 0);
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

#[test]
fn a_long_cine_is_read_frame_by_frame() {
    let _alone = alone();
    let dir = TempDir::new("memory-cine");
    dir.write("IM0", &deflated(large_cine()));
    let args = |args: &[&str]| args.iter().map(Into::into).collect::<Vec<_>>();
    let path = dir.path().to_str().unwrap();
    within(ENOUGH, "series", || {
        trasluz::cli::run(&args(&["series", path])).unwrap()
    });
    within(ENOUGH, "probe", || {
        trasluz::cli::run(&args(&[
            "probe", path, "--series", UID, "--voxel", "5,0,63",
        ]))
        .unwrap()
    });
    let out = dir.path().join("out.png");
    let mip = [
        &["mip", path, "--series", UID, "--plane", "axial"][..],
        &["--window", "127,255", "--out", out.to_str().unwrap()],
        &["--lang", "en"],
    ];
    let error = within(ENOUGH, "mip", || trasluz::cli::run(&args(&mip.concat())));
    let error = error.unwrap_err().to_string();
    assert!(error.contains("no MIP of a colour series"), "{error}");
    let report = within(2 * ENOUGH, "doctor", || check(dir.path()));
    assert_eq!(report.summary.open_image_count, 64);
}

/// A folder of files that say that they have a lot of frames.
#[test]
fn what_is_kept_of_each_frame_is_limited() {
    let _alone = alone();
    let dir = TempDir::new("memory-frames");
    for number in 0..12 {
        let mut data = Packer::new();
        data.bytes(&explicit_elem(
            TAG_SERIES_UID,
            "UI",
            format!("{UID}.{number}").as_bytes(),
        ));
        data.bytes(&explicit_elem(TAG_MODALITY, "CS", b"US"));
        for (tag, value) in [
            (TAG_ROWS, 1u16),
            (TAG_COLS, 1),
            (TAG_SAMPLES_PER_PIXEL, 3),
            (TAG_BITS_ALLOCATED, 8),
        ] {
            data.bytes(&explicit_elem(tag, "US", &value.to_le_bytes()));
        }
        data.bytes(&explicit_elem((0x0028, 0x0004), "CS", b"RGB"));
        data.bytes(&explicit_elem(TAG_NUMBER_OF_FRAMES, "IS", b"65534"));
        data.bytes(&header(PER_FRAME_GROUPS, "SQ", OPEN));
        let item = [tag_bytes(TAG_ITEM), [0; 4]].concat();
        data.fill(&item, 65_534 * 8);
        data.bytes(&delimiter(TAG_SEQ_DELIM));
        data.bytes(&header(TAG_PIXEL_DATA, "OW", 65_534 * 3));
        data.fill(&[1], 65_534 * 3);
        dir.write(&format!("IM{number}"), &deflated(data));
    }
    let args = ["series", dir.path().to_str().unwrap()].map(Into::into);
    within(300 * MB, "series", || trasluz::cli::run(&args).unwrap());
    within(300 * MB, "doctor", || check(dir.path()));
}

/// Small files whose texts are as long as they may be.
#[test]
fn the_texts_of_many_files_are_limited() {
    let _alone = alone();
    let write = |name: &str, broken: bool| {
        let dir = TempDir::new(name);
        for number in 0..250 {
            let mut data = Packer::new();
            data.bytes(&metadata_dataset_bytes(&spec(number)));
            for tag in [
                TAG_SERIES_DESCRIPTION,
                TAG_STUDY_UID,
                TAG_PATIENT_ID,
                TAG_IMAGE_TYPE,
                (0x0008, 0x0050),
                (0x0008, 0x1030),
                (0x0018, 0x0015),
                (0x0010, 0x0030),
            ] {
                data.bytes(&header(tag, "UN", 65_536));
                data.bytes(format!("{number:06}").as_bytes());
                data.fill(b"B", 65_530);
            }
            if broken {
                // The spacing, not a number: the error repeats it.
                data.bytes(&header((0x0028, 0x0030), "UN", 65_536));
                data.fill(b"X", 65_536);
            }
            data.bytes(&pixels(&spec(number)));
            dir.write(&format!("IM{number:03}"), &deflated(data));
        }
        dir
    };
    let fine = write("memory-texts", false);
    let broken = write("memory-broken-texts", true);
    let args = |dir: &TempDir| ["series", dir.path().to_str().unwrap()].map(Into::into);
    within(120 * MB, "series", || {
        trasluz::cli::run(&args(&fine)).unwrap()
    });
    let report = within(200 * MB, "doctor", || check(fine.path()));
    assert!(report.summary.open_image_count > 50);
    within(ENOUGH, "series, broken", || {
        trasluz::cli::run(&args(&broken)).unwrap()
    });
    let report = within(ENOUGH, "doctor, broken", || check(broken.path()));
    assert_eq!(report.summary.open_image_count, 0);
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

#[test]
fn a_file_in_a_zip_takes_what_its_image_needs() {
    let _alone = alone();
    for (name, shape, opens) in SHAPES {
        let dir = TempDir::new("memory-zip");
        let mut data = Packer::for_zip();
        data.bytes(&file_meta(TS_EXPLICIT_LE));
        data.bytes(&metadata_dataset_bytes(&spec(0)));
        shape(&mut data, HUGE);
        data.bytes(&pixels(&spec(0)));
        let zip = write_zip(&dir, &[packed("IM0", data)]);
        let report = within(ENOUGH, name, || check(&zip));
        let open = report.summary.open_image_count;
        assert_eq!(open, usize::from(opens), "{name}");
    }
}

#[test]
fn the_index_of_a_zip_takes_little() {
    let _alone = alone();
    let dir = TempDir::new("memory-index");
    let index = dicomdir_bytes(&[("IM0", "IMAGE")]);
    let at = index
        .windows(4)
        .position(|bytes| bytes == tag_bytes(TAG_DIRECTORY_RECORD_SEQUENCE))
        .unwrap();
    let mut data = Packer::for_zip();
    data.bytes(&index[..at]);
    private(&mut data, HUGE);
    data.bytes(&index[at..]);
    let mut image = Packer::for_zip();
    image.bytes(&image_bytes(&spec(0)));
    let zip = write_zip(&dir, &[packed("DICOMDIR", data), packed("IM0", image)]);
    let report = within(ENOUGH, "index", || check(&zip));
    let json = serde_json::from_str(&to_json(&report).unwrap()).unwrap();
    assert_eq!(problems(&json), Vec::<String>::new());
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

#[test]
fn a_deflated_file_reads_like_a_plain_one() {
    let _alone = alone();
    for undefined in [false, true] {
        let dataset = rich_dataset(undefined);
        let plain = [file_meta(TS_EXPLICIT_LE), dataset.clone()].concat();
        let plain = parse_dicom(&plain).expect("plain");
        assert_eq!(plain.warnings.len(), 2, "{:?}", plain.warnings);
        assert_eq!(plain.frames.len(), 2);
        let mut data = Packer::new();
        data.bytes(&dataset);
        for file in [
            deflated(data),
            [file_meta(DEFLATED), deflate_stored(&dataset)].concat(),
        ] {
            let read = format!("{:?}", parse_dicom(&file).expect("deflated"));
            let read = read.replace("DeflatedExplicitVr", "ExplicitVr");
            assert_eq!(read, format!("{plain:?}"));
        }
    }
}

/// Real content, that deflate cannot make small.
#[test]
fn a_large_deflated_study_loads_whole() {
    let _alone = alone();
    let noise = |seed: usize| -> Vec<i32> {
        (0..256 * 256)
            .map(|at: usize| ((at.wrapping_mul(2_654_435_761) >> 7) ^ (seed * 977)) as i32 & 0xFFF)
            .collect()
    };
    let [plain, packed] = ["plain", "deflated"].map(|name| {
        let dir = TempDir::new(&format!("memory-{name}"));
        for number in 0..24 {
            let mut spec = slice_spec(UID, 256, 256, noise(number), [0.0, 0.0, number as f64]);
            spec.instance_number = number as i32 + 1;
            let file = if name == "plain" {
                image_bytes(&spec)
            } else {
                let data = deflate_stored(&image_dataset_bytes(&spec));
                [file_meta(DEFLATED), pad_even(data, 0)].concat()
            };
            dir.write(&format!("IM{number:02}"), &file);
        }
        dir
    });
    let volumes = [&plain, &packed].map(|dir| scan_directory(dir.path()).unwrap().volumes);
    assert_eq!(volumes[0][0].slices, 24);
    for (plain, packed) in volumes[0][0].data.iter().zip(&volumes[1][0].data) {
        for at in 0..256 * 256 {
            assert_eq!(plain.raw_value(at), packed.raw_value(at));
        }
    }
    let healthy = |dir: &TempDir| {
        let report = check(dir.path());
        (report.verdict_code, report.summary.open_image_count)
    };
    assert_eq!(healthy(&plain), healthy(&packed));
}

/// What a file holds in place of the filling, and around it.
struct Padded {
    before: Vec<u8>,
    filling: usize,
    after: Vec<u8>,
}

/// A file read in part says the same as when it is read whole.
#[test]
fn a_zip_gives_the_same_verdict_as_a_folder() {
    let _alone = alone();
    // More than what is always read in one piece.
    let filling = 20 * MB;
    let samples: Vec<i32> = (0..256 * 256)
        .map(|at: usize| (at.wrapping_mul(2_654_435_761) >> 9) as i32 & 0xFFF | 1)
        .collect();
    let mut spec = slice_spec(UID, 256, 256, samples, [0.0; 3]);
    add_text(&mut spec, TAG_STUDY_UID, "UI", "1.2.3.911");
    add_text(&mut spec, TAG_PATIENT_NAME, "PN", "TEST^ONE");
    let explicit = |spec: &ImageSpec| Padded {
        before: [
            file_meta(spec.syntax.transfer_syntax_uid()),
            metadata_dataset_bytes(spec),
            header(PRIVATE, "OB", filling),
        ]
        .concat(),
        filling,
        after: pixels(spec),
    };
    let mut implicit = spec.clone();
    implicit.syntax = TestSyntax::Implicit;
    implicit.extra_elements = vec![
        implicit_elem(TAG_STUDY_UID, b"1.2.3.911"),
        implicit_elem(TAG_PATIENT_NAME, b"TEST^ONE"),
    ];
    let implicit_bytes = Padded {
        before: [
            file_meta(TS_IMPLICIT_LE),
            metadata_dataset_bytes(&implicit),
            tag_bytes(PRIVATE).to_vec(),
            (filling as u32).to_le_bytes().to_vec(),
        ]
        .concat(),
        filling,
        after: pixels(&implicit),
    };
    let mut rle = spec.clone();
    rle.syntax = TestSyntax::Rle;

    // A sector lost in the middle of the pixels.
    let lose = |mut file: Padded| {
        let start = file.before.len() + file.filling;
        let sector = (start + 60_000).next_multiple_of(2048) - start;
        file.after[sector..sector + 2048].fill(0);
        file
    };
    let cut = |mut file: Padded| {
        file.after.truncate(50_000);
        file
    };
    let headerless = |mut file: Padded| {
        let start = file_meta(TS_EXPLICIT_LE).len();
        let group = explicit_elem((0x0008, 0x0005), "CS", b"ISO_IR 100");
        file.before.splice(..start, group);
        file
    };
    let wrong_size = |mut file: Padded| {
        file.after.extend([7; 2000]);
        let size = (file.after.len() - 12) as u32;
        file.after[8..12].copy_from_slice(&size.to_le_bytes());
        file
    };
    let wrong_tag = |mut file: Padded| {
        file.after.splice(..0, *b"\x30\x00\x10\x00zz\x00\x00");
        file
    };
    // A sequence that says to be longer than the file.
    let wrong_length = |mut file: Padded| {
        let at = file_meta(TS_EXPLICIT_LE).len();
        let item = item_defined(&explicit_elem((0x0009, 0x1002), "LO", b"nothing "));
        let sequence = [header((0x0009, 0x1001), "SQ", 0x3033_322E), item].concat();
        file.before.splice(at..at, sequence);
        file
    };
    let wrong_item = |mut file: Padded| {
        let at = file_meta(TS_EXPLICIT_LE).len();
        let item = [tag_bytes(TAG_ITEM), 0xFFFF_FFFEu32.to_le_bytes()].concat();
        let sequence = [header((0x0009, 0x1001), "SQ", OPEN), item].concat();
        file.before.splice(at..at, sequence);
        file
    };
    let short = |mut file: Padded| {
        file.after.clear();
        file.filling -= 1000;
        file
    };
    let cases = [
        ("explicit", explicit(&spec)),
        ("implicit", implicit_bytes),
        ("rle", explicit(&rle)),
        ("lost sector", lose(explicit(&spec))),
        ("lost sector in rle", lose(explicit(&rle))),
        ("cut", cut(explicit(&spec))),
        ("cut rle", cut(explicit(&rle))),
        ("cut in the filling", short(explicit(&spec))),
        ("no header", headerless(explicit(&spec))),
        ("wrong size", wrong_size(explicit(&spec))),
        ("wrong tag", wrong_tag(explicit(&spec))),
        ("wrong length", wrong_length(explicit(&spec))),
        ("wrong item", wrong_item(explicit(&spec))),
    ];
    let mut verdicts = Vec::new();
    for (name, file) in cases {
        let mut data = Packer::for_zip();
        data.bytes(&file.before);
        data.fill(&[0], file.filling);
        data.bytes(&file.after);
        let dir = TempDir::new("memory-same");
        let zip = write_zip(&dir, &[packed("IM0", data)]);
        let folder = dir.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        let whole = [file.before, vec![0; file.filling], file.after].concat();
        std::fs::write(folder.join("IM0"), whole).unwrap();

        let from_zip = within(16 * MB, name, || check(&zip));
        let [zip, folder] = [from_zip, check(&folder)].map(|report| {
            let json: serde_json::Value = serde_json::from_str(&to_json(&report).unwrap()).unwrap();
            (
                json["verdict_code"].to_string(),
                problems(&json),
                json["studies"][0]["series"][0]["thumbnail_data_uri"].to_string(),
                json["studies"].as_array().map(Vec::len),
            )
        });
        assert_eq!(zip, folder, "{name}");
        verdicts.push((name, zip.1.join(", ")));
    }
    let of = |name| &verdicts.iter().find(|(case, _)| *case == name).unwrap().1;
    assert_eq!(of("explicit"), "");
    for damaged in ["lost sector", "cut", "cut in the filling", "wrong tag"] {
        assert!(of(damaged).contains("defect"), "{verdicts:?}");
    }
}

/// The size that a file says is not reserved: it may not have it.
#[test]
fn pixels_that_a_zip_does_not_have_are_not_reserved() {
    let _alone = alone();
    let dir = TempDir::new("memory-reserve");
    let mut data = Packer::for_zip();
    data.bytes(&file_meta(TS_EXPLICIT_LE));
    data.bytes(&explicit_elem(TAG_SERIES_UID, "UI", UID.as_bytes()));
    data.bytes(&explicit_elem(TAG_MODALITY, "CS", b"US"));
    data.bytes(&explicit_elem(TAG_NUMBER_OF_FRAMES, "IS", b"30"));
    for (tag, value) in [
        (TAG_ROWS, 8192u16),
        (TAG_COLS, 8192),
        (TAG_BITS_ALLOCATED, 16),
    ] {
        data.bytes(&explicit_elem(tag, "US", &value.to_le_bytes()));
    }
    data.bytes(&header(TAG_PIXEL_DATA, "OW", 30 * 8192 * 8192 * 2));
    data.fill(&[0], 20 * MB);
    let zip = write_zip(&dir, &[packed("IM0", data)]);
    let report = within(2 * ENOUGH, "reserve", || check(&zip));
    assert_eq!(report.summary.open_image_count, 0);
    let json = serde_json::from_str(&to_json(&report).unwrap()).unwrap();
    assert_eq!(problems(&json), ["defect truncated_files"]);
}

/// It is damaged, not too large for this program.
#[test]
fn a_file_in_a_zip_larger_than_it_says_is_damaged() {
    let _alone = alone();
    let dir = TempDir::new("memory-lie");
    let mut data = Packer::for_zip();
    data.bytes(&file_meta(TS_EXPLICIT_LE));
    data.bytes(&metadata_dataset_bytes(&spec(0)));
    private(&mut data, HUGE);
    data.bytes(&pixels(&spec(0)));
    let mut entry = packed("IM0", data);
    entry.len /= 2;
    let zip = write_zip(&dir, &[entry]);
    let report = within(ENOUGH, "lie", || check(&zip));
    let json = serde_json::from_str(&to_json(&report).unwrap()).unwrap();
    assert_eq!(problems(&json), ["defect corrupt_files"]);
}

/// Deflated twice: there is no reason to do so.
#[test]
fn a_deflated_file_that_a_zip_makes_much_smaller_is_refused() {
    let _alone = alone();
    let dir = TempDir::new("memory-twice");
    let mut data = Packer::for_zip();
    data.bytes(&file_meta(DEFLATED));
    data.fill(&[0], HUGE);
    let zip = write_zip(&dir, &[packed("IM0", data)]);
    let report = within(ENOUGH, "twice", || check(&zip));
    assert_eq!(report.summary.open_image_count, 0);
}
