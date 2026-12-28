//! The good files that are spoilt: small ones, of every kind that the program reads.

use std::path::{Path, PathBuf};

use crate::common::color::{ColorSpec, palette, picture};
use crate::common::doctor::*;
use crate::common::facts::{USUAL, dosed, region, ultrasound};
use crate::common::jpeg::*;
use crate::common::jpeg_dct::*;
use crate::common::jpeg_ls::*;
use crate::common::pack::Packer;
use crate::common::viewer::image;
use crate::common::*;

pub const DEFLATED: &str = "1.2.840.10008.1.2.1.99";
const ENCAPSULATED: &str = "1.2.840.10008.1.2.1.98";
const BIG_ENDIAN: &str = "1.2.840.10008.1.2.2";

pub struct Seed {
    pub name: String,
    pub bytes: Vec<u8>,
}

pub struct Seeds {
    /// Made here, the first ones without compressing.
    pub files: Vec<Seed>,
    /// Those of them with a codec.
    pub compressed: std::ops::Range<usize>,
    /// Of a scanner, if somebody has said where there are.
    pub public: Vec<Seed>,
}

/// A folder of public studies, for the long runs.
pub const PUBLIC: &str = "TRASLUZ_HOSTILE_DATA";

impl Seeds {
    pub fn new() -> Self {
        let mut files = plain();
        let start = files.len();
        files.extend(grey());
        files.extend(colour());
        files.extend(jpeg2000());
        let compressed = start..files.len();
        let public = std::env::var_os(PUBLIC)
            .map(|folder| from(Path::new(&folder)))
            .unwrap_or_default();
        Self {
            files,
            compressed,
            public,
        }
    }

    /// All of them, one after another.
    pub fn all(&self) -> Vec<&Seed> {
        self.files.iter().chain(&self.public).collect()
    }
}

fn seed(name: &str, bytes: Vec<u8>) -> Seed {
    Seed {
        name: name.to_string(),
        bytes,
    }
}

/// Of 6 by 8, with who, when and where.
fn usual() -> ImageSpec {
    image("1", 3)
}

fn plain() -> Vec<Seed> {
    let mut all = vec![seed("explicit", image_bytes(&usual()))];
    let mut implicit = usual();
    implicit.syntax = TestSyntax::Implicit;
    implicit.extra_elements.clear();
    all.push(seed("implicit", image_bytes(&implicit)));
    all.push(seed("big-endian", big_endian()));
    all.push(seed("frames", frames(TS_EXPLICIT_LE)));
    all.push(seed("mosaic", image_bytes(&mosaic())));

    let mut pet = usual();
    dosed(&mut pet, 3, &USUAL);
    all.push(seed("pet", image_bytes(&pet)));
    let regions = [
        region([0, 0, 3, 3], 1, 3, [0.01, 0.01]),
        region([0, 3, 7, 5], 2, 4, [0.01, 0.1]),
    ];
    all.push(seed("ultrasound", ultrasound(6, 8, &regions).bytes()));
    let colours: Vec<[u8; 3]> = (0..=255).map(|at| [at, 255 - at, at / 2]).collect();
    let mut indexed = ColorSpec::new(6, 8, (0..48).collect()).photometric("PALETTE COLOR");
    indexed.samples_per_pixel = 1;
    indexed.extra = palette(&colours);
    all.push(seed("palette", indexed.bytes()));

    all.push(seed("words", words()));
    // Without the first part, as some old programs leave them.
    let bare = image_dataset_bytes(&usual());
    all.push(seed("bare", bare));
    let deflated = [
        file_meta(DEFLATED),
        deflate_stored(&image_dataset_bytes(&usual())),
    ];
    all.push(seed("deflated-stored", deflated.concat()));
    let mut packed = Packer::new();
    packed.bytes(&image_dataset_bytes(&usual()));
    let deflated = [file_meta(DEFLATED), packed.finish()].concat();
    all.push(seed("deflated", deflated));
    let mut dicomdir = dicomdir_bytes(&[("IMAGES\\I0", "IMAGE"), ("IMAGES\\I1", "IMAGE")]);
    dicomdir.extend(explicit_elem((0x0004, 0x1600), "UL", &[0; 4]));
    all.push(seed("dicomdir", dicomdir));
    all
}

/// Names and texts in several alphabets, in an object without pixels.
fn words() -> Vec<u8> {
    let mut out = file_meta(TS_EXPLICIT_LE);
    let mut text = |tag, vr: &str, value: &[u8]| out.extend(explicit_elem(tag, vr, value));
    text((0x0008, 0x0005), "CS", b"\\ISO 2022 IR 87\\ISO 2022 IR 149");
    text((0x0008, 0x0016), "UI", b"1.2.840.10008.5.1.4.1.1.88.11");
    text((0x0008, 0x0060), "CS", b"SR");
    text(
        (0x0010, 0x0010),
        "PN",
        b"Yamada^Tarou=\x1B$B;3ED\x1B(B^\x1B$BB@O:\x1B(B",
    );
    text(TAG_STUDY_UID, "UI", b"1.2.3.950");
    text(TAG_SERIES_UID, "UI", b"1.2.3.950.77");
    text((0x0029, 0x0010), "LO", b"SOMEBODY");
    let item = item_undefined(&explicit_elem((0x0040, 0xA160), "UT", b"what was seen"));
    let inside = sequence_explicit((0x0040, 0xA730), &[item.clone(), item], true);
    out.extend(sequence_explicit(
        (0x0040, 0xA730),
        &[item_defined(&inside)],
        false,
    ));
    out
}

/// The same few elements, each number the other way round.
fn big_endian() -> Vec<u8> {
    let mut out = file_meta(BIG_ENDIAN);
    let mut put = |tag: Tag, vr: &str, value: Vec<u8>| {
        out.extend(tag.0.to_be_bytes());
        out.extend(tag.1.to_be_bytes());
        out.extend(vr.as_bytes());
        let value = pad_even(value, b' ');
        match vr {
            "OW" => {
                out.extend([0, 0]);
                out.extend((value.len() as u32).to_be_bytes());
            }
            _ => out.extend((value.len() as u16).to_be_bytes()),
        }
        out.extend(value);
    };
    let short = |value: u16| value.to_be_bytes().to_vec();
    put(TAG_MODALITY, "CS", b"CT".to_vec());
    put(TAG_SERIES_UID, "UI", b"1.2.3.950.78".to_vec());
    put(TAG_IPP, "DS", b"0\\0\\1".to_vec());
    put(TAG_IOP, "DS", b"1\\0\\0\\0\\1\\0".to_vec());
    put(TAG_SAMPLES_PER_PIXEL, "US", short(1));
    put((0x0028, 0x0004), "CS", b"MONOCHROME2".to_vec());
    put(TAG_ROWS, "US", short(6));
    put(TAG_COLS, "US", short(8));
    put(TAG_PIXEL_SPACING, "DS", b"1\\1".to_vec());
    for (tag, value) in [
        (TAG_BITS_ALLOCATED, 16),
        (TAG_BITS_STORED, 16),
        (TAG_HIGH_BIT, 15),
        (TAG_PIXEL_REPRESENTATION, 0),
    ] {
        put(tag, "US", short(value));
    }
    let pixels = (0..48).flat_map(|at: u16| (at * 20).to_be_bytes());
    put(TAG_PIXEL_DATA, "OW", pixels.collect());
    out
}

/// Three frames in one file, each with its place.
fn frames(syntax: &str) -> Vec<u8> {
    let number = |tag, value: f64| explicit_elem(tag, "DS", ds(value).as_bytes());
    let group = |tag, inside: Vec<u8>| sequence_explicit(tag, &[item_defined(&inside)], false);
    let measures = [
        explicit_elem(TAG_PIXEL_SPACING, "DS", b"0.5\\0.8"),
        number(TAG_SLICE_THICKNESS, 2.0),
    ];
    let scale = [
        number(TAG_RESCALE_INTERCEPT, -1000.0),
        number(TAG_RESCALE_SLOPE, 1.0),
    ];
    let shared = [
        group((0x0028, 0x9110), measures.concat()),
        group(
            (0x0020, 0x9116),
            explicit_elem(TAG_IOP, "DS", b"1\\0\\0\\0\\1\\0"),
        ),
        group((0x0028, 0x9145), scale.concat()),
    ];
    let each: Vec<Vec<u8>> = (0..3)
        .map(|at| {
            let place = explicit_elem(TAG_IPP, "DS", format!("0\\0\\{}", 2 * at).as_bytes());
            let mut order = explicit_elem((0x0020, 0x9157), "UL", &[1, 0, 0, 0, at as u8, 0, 0, 0]);
            order.extend(explicit_elem((0x0020, 0x9056), "SH", b"1"));
            let inside = [
                group((0x0020, 0x9111), order),
                group((0x0020, 0x9113), place),
            ];
            item_defined(&inside.concat())
        })
        .collect();
    let mut spec = usual();
    spec.number_of_frames = Some(3);
    spec.samples = (0..144).map(|at| at * 3).collect();
    let all = image_dataset_bytes(&spec);
    let pixels = all[metadata_dataset_bytes(&spec).len()..].to_vec();
    let mut out = file_meta(syntax);
    out.extend(metadata_dataset_bytes(&spec));
    out.extend(group((0x5200, 0x9229), shared.concat()));
    out.extend(sequence_explicit((0x5200, 0x9230), &each, false));
    out.extend(pixels);
    out
}

/// Four slices in a sheet, as those of Siemens.
fn mosaic() -> ImageSpec {
    let mut spec = slice_spec(
        "1.2.3.950.79",
        8,
        8,
        (0..64).map(|at| at * 9).collect(),
        [10.0, 20.0, 30.0],
    );
    spec.slice_thickness = Some(2.0);
    spec.slice_spacing_hint = Some(2.0);
    extra_text(&mut spec, TAG_IMAGE_TYPE, "CS", "ORIGINAL\\PRIMARY\\MOSAIC");
    let said = csa2_header(&[
        ("NumberOfImagesInMosaic", "IS", b"4"),
        ("SliceNormalVector", "FD", b"0.0"),
        ("B_value", "IS", b"1000"),
    ]);
    let header = explicit_elem((0x0029, 0x1010), "OB", &said);
    spec.extra_elements.push(header);
    spec
}

/// Of 16 by 24, with this many bits.
fn grey_spec(bits: u16) -> (ImageSpec, Vec<u16>) {
    let most = (1_u32 << bits) - 1;
    let samples: Vec<u16> = (0..16 * 24)
        .map(|at: u32| ((at * 37 + at * at / 5) % (most + 1)) as u16)
        .collect();
    let mut spec = image("2", 1);
    (spec.rows, spec.cols) = (16, 24);
    spec.samples = samples.iter().map(|&one| i32::from(one)).collect();
    spec.bits_allocated = if bits > 8 { 16 } else { 8 };
    spec.bits_stored = Some(bits);
    spec.high_bit = Some(bits - 1);
    (spec, samples)
}

fn grey() -> Vec<Seed> {
    let mut all = Vec::new();
    for bits in [8, 16] {
        let (mut spec, _) = grey_spec(bits);
        spec.syntax = TestSyntax::Rle;
        all.push(seed(&format!("rle-{bits}"), image_bytes(&spec)));
    }
    let mut cine = usual();
    cine.syntax = TestSyntax::Rle;
    cine.number_of_frames = Some(4);
    cine.samples = (0..192).collect();
    all.push(seed("rle-frames", image_bytes(&cine)));

    let (width, height) = (24, 16);
    let mut add = |name: String, bits: u16, syntax: &str, stream: Vec<u8>| {
        let (spec, _) = grey_spec(bits);
        let bytes = jpeg_dicom_file(&spec, syntax, &[0], &[pad_even(stream, 0)]);
        all.push(seed(&name, bytes));
    };
    for predictor in [1, 4, 7] {
        let (_, samples) = grey_spec(12);
        let stream = encode_lossless_jpeg(&LosslessJpegSpec {
            width,
            height,
            precision: 12,
            predictor,
            point_transform: 0,
            restart_interval: if predictor == 4 { 48 } else { 0 },
            samples: &samples,
        });
        let syntax = [TS_JPEG_LOSSLESS_P14, TS_JPEG_LOSSLESS_SV1][usize::from(predictor == 1)];
        add(format!("lossless-{predictor}"), 12, syntax, stream);
    }
    for (precision, syntax) in [(8, TS_JPEG_BASELINE), (12, TS_JPEG_EXTENDED)] {
        let (_, samples) = grey_spec(precision.into());
        let stream = encode_dct_jpeg(&DctJpegSpec {
            width,
            height,
            precision,
            restart_interval: if precision == 8 { 2 } else { 0 },
            samples: &samples,
            quant: &varied_quant_table(),
        });
        add(
            format!("dct-{precision}"),
            precision.into(),
            syntax,
            stream.stream,
        );
    }
    for (precision, near) in [(8, 0), (12, 0), (16, 3)] {
        let (_, samples) = grey_spec(precision.into());
        let stream = encode_jpegls_jpeg(&JlsJpegSpec {
            width,
            height,
            precision,
            near,
            samples: &samples,
        });
        let syntax = [TS_JPEG_LS_LOSSLESS, TS_JPEG_LS_NEAR][usize::from(near > 0)];
        add(
            format!("ls-{precision}-{near}"),
            precision.into(),
            syntax,
            stream,
        );
    }
    let (_, samples) = grey_spec(16);
    let raw = samples.iter().flat_map(|one| one.to_le_bytes()).collect();
    add("encapsulated".to_string(), 16, ENCAPSULATED, raw);
    all
}

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read(path.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn colour() -> Vec<Seed> {
    let index = String::from_utf8(fixture("color/index.txt")).expect("text");
    let one = |line: &str| {
        let [name, syntax, rows, cols, photometric] =
            line.split_whitespace().collect::<Vec<_>>()[..]
        else {
            panic!("{line}");
        };
        let stream = fixture(&format!("color/{name}.bin"));
        let [rows, cols] = [rows, cols].map(|side| side.parse().expect("a side"));
        let spec = ColorSpec::encapsulated(rows, cols, syntax, vec![stream]);
        seed(name, spec.photometric(photometric).bytes())
    };
    let mut all: Vec<Seed> = index.lines().map(one).collect();
    let planes = |pixels: Vec<u8>| -> Vec<Vec<u8>> {
        let plane = |side| -> Vec<u8> { pixels.iter().skip(side).step_by(3).copied().collect() };
        (0..3).map(|side| packbits_encode(&plane(side))).collect()
    };
    let cine = (0..3).map(|at| rle_frame_with_encoded_segments(&planes(picture(9, 11, at))));
    let spec = ColorSpec::encapsulated(9, 11, TS_RLE_LOSSLESS, cine.collect());
    all.push(seed("rle-colour", spec.bytes()));
    all
}

/// Those of `tests/fixtures/j2k`, whose size is in the stream.
fn jpeg2000() -> Vec<Seed> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/j2k");
    let entries = std::fs::read_dir(folder).expect("the fixtures");
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".j2k") || name.ends_with(".jp2"))
        // It takes a hundred times longer than the rest.
        .filter(|name| !name.starts_with("13_"))
        .collect();
    names.sort();
    let one = |name: String| {
        let stream = fixture(&format!("j2k/{name}"));
        let size = stream
            .windows(4)
            .position(|four| four == b"\xFF\x4F\xFF\x51");
        let size = size.expect("a size") + 8;
        let long = |at: usize| {
            let four = stream[size + at..size + at + 4].try_into().expect("four");
            u32::from_be_bytes(four)
        };
        let [cols, rows] = [long(0) - long(8), long(4) - long(12)].map(|side| side as u16);
        let (parts, bits) = (stream[size + 33], stream[size + 34]);
        let (signed, bits) = (bits >> 7, u16::from(bits & 0x7F) + 1);
        let bytes = match parts {
            1 => {
                let mut spec = image("4", 1);
                (spec.rows, spec.cols) = (rows, cols);
                spec.bits_allocated = if bits > 8 { 16 } else { 8 };
                spec.bits_stored = Some(bits);
                spec.high_bit = Some(bits - 1);
                spec.pixel_representation = signed.into();
                jpeg_dicom_file(&spec, TS_JPEG2000_LOSSY, &[], &[pad_even(stream, 0)])
            }
            _ => {
                let sides = [rows, cols].map(usize::from);
                let mut spec =
                    ColorSpec::encapsulated(sides[0], sides[1], TS_JPEG2000_LOSSY, vec![stream]);
                spec.bits = if bits > 8 { 16 } else { 8 };
                spec.bits_stored = bits;
                spec.bytes()
            }
        };
        seed(&name, bytes)
    };
    names.into_iter().map(one).collect()
}

/// Two files of each folder, if they are not too large to work with them many times.
fn from(folder: &Path) -> Vec<Seed> {
    const MOST: u64 = 1 << 20;
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        folders.extend(paths.iter().filter(|path| path.is_dir()).cloned());
        let fits = |path: &&PathBuf| {
            path.metadata()
                .is_ok_and(|one| one.is_file() && one.len() <= MOST)
        };
        let files: Vec<&PathBuf> = paths.iter().filter(fits).collect();
        let chosen = [files.first(), files.get(files.len() / 2)];
        for path in chosen.into_iter().flatten() {
            let bytes = std::fs::read(path).unwrap_or_default();
            if bytes.get(128..132) == Some(b"DICM") {
                found.push(seed(&path.display().to_string(), bytes));
            }
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found.dedup_by(|a, b| a.name == b.name);
    found
}
