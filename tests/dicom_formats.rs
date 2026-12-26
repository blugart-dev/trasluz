mod common;

use common::doctor::deflate_stored;
use common::*;
use trasluz::dicom::{TransferSyntax, parse_dicom, parse_dicom_with_memory_limit};
use trasluz::error::Error;

const TS_EXPLICIT_BIG_ENDIAN: &str = "1.2.840.10008.1.2.2";
const TS_DEFLATED_EXPLICIT_LE: &str = "1.2.840.10008.1.2.1.99";
const TS_ENCAPSULATED_UNCOMPRESSED_LE: &str = "1.2.840.10008.1.2.1.98";

fn even(mut value: Vec<u8>, pad: u8) -> Vec<u8> {
    if value.len() % 2 == 1 {
        value.push(pad);
    }
    value
}

struct DeflateBits {
    out: Vec<u8>,
    current: u8,
    bits: u8,
}

impl DeflateBits {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            current: 0,
            bits: 0,
        }
    }

    fn bit(&mut self, value: u8) {
        self.current |= (value & 1) << self.bits;
        self.bits += 1;
        if self.bits == 8 {
            self.out.push(self.current);
            self.current = 0;
            self.bits = 0;
        }
    }

    fn msb(&mut self, value: u32, count: u8) {
        for shift in (0..count).rev() {
            self.bit(((value >> shift) & 1) as u8);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits != 0 {
            self.out.push(self.current);
        }
        self.out
    }
}

/// A fixed-Huffman raw DEFLATE stream producing `repeats * 258` zero bytes
/// from a tiny literal followed by overlapping back-references.
fn deflate_zero_bomb(repeats: usize) -> Vec<u8> {
    let mut writer = DeflateBits::new();
    writer.bit(1); // BFINAL
    writer.bit(1); // BTYPE = fixed Huffman (low bit)
    writer.bit(0);
    writer.msb(0x30, 8); // literal 0
    for _ in 0..repeats {
        writer.msb(0xC5, 8); // length symbol 285 = 258 bytes
        writer.msb(0, 5); // distance symbol 0 = distance 1
    }
    writer.msb(0, 7); // end of block (symbol 256)
    writer.finish()
}

fn be_elem(tag: Tag, vr: &str, value: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&tag.0.to_be_bytes());
    out.extend_from_slice(&tag.1.to_be_bytes());
    out.extend_from_slice(vr.as_bytes());
    if matches!(vr, "OB" | "OW" | "SQ" | "UN" | "OF" | "UT") {
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&(value.len() as u32).to_be_bytes());
    } else {
        out.extend_from_slice(&(value.len() as u16).to_be_bytes());
    }
    out.extend_from_slice(value);
    out
}

fn be_text(tag: Tag, vr: &str, text: &str) -> Vec<u8> {
    let pad = if vr == "UI" { 0 } else { b' ' };
    be_elem(tag, vr, &even(text.as_bytes().to_vec(), pad))
}

fn be_us(tag: Tag, value: u16) -> Vec<u8> {
    be_elem(tag, "US", &value.to_be_bytes())
}

fn big_endian_bytes() -> Vec<u8> {
    let mut out = file_meta(TS_EXPLICIT_BIG_ENDIAN);
    out.extend_from_slice(&be_text(TAG_SERIES_UID, "UI", "1.2.3.500"));
    out.extend_from_slice(&be_text(TAG_MODALITY, "CS", "CT"));
    out.extend_from_slice(&be_us(TAG_ROWS, 2));
    out.extend_from_slice(&be_us(TAG_COLS, 2));
    out.extend_from_slice(&be_us(TAG_BITS_ALLOCATED, 16));
    out.extend_from_slice(&be_us(TAG_PIXEL_REPRESENTATION, 0));
    out.extend_from_slice(&be_us(TAG_SAMPLES_PER_PIXEL, 1));
    out.extend_from_slice(&be_text(TAG_PIXEL_SPACING, "DS", "1\\1"));
    out.extend_from_slice(&be_text(TAG_IPP, "DS", "0\\0\\0"));
    out.extend_from_slice(&be_text(TAG_IOP, "DS", "1\\0\\0\\0\\1\\0"));
    let samples = [1u16, 2, 300, 40_000];
    let mut pixel = Vec::new();
    for sample in samples {
        pixel.extend_from_slice(&sample.to_be_bytes());
    }
    out.extend_from_slice(&be_elem(TAG_PIXEL_DATA, "OW", &pixel));
    out
}

#[allow(clippy::too_many_arguments)]
fn big_endian_8bit_bytes(
    rows: u16,
    cols: u16,
    frames: u16,
    samples_per_pixel: u16,
    planar: u16,
    photometric: &str,
    vr: &str,
    logical_bytes: &[u8],
) -> Vec<u8> {
    let mut out = file_meta(TS_EXPLICIT_BIG_ENDIAN);
    out.extend_from_slice(&be_text(TAG_SERIES_UID, "UI", "1.2.3.505"));
    out.extend_from_slice(&be_text(TAG_MODALITY, "CS", "CT"));
    out.extend_from_slice(&be_us(TAG_ROWS, rows));
    out.extend_from_slice(&be_us(TAG_COLS, cols));
    out.extend_from_slice(&be_us(TAG_BITS_ALLOCATED, 8));
    out.extend_from_slice(&be_us(TAG_BITS_STORED, 8));
    out.extend_from_slice(&be_us(TAG_HIGH_BIT, 7));
    out.extend_from_slice(&be_us(TAG_PIXEL_REPRESENTATION, 0));
    out.extend_from_slice(&be_us(TAG_SAMPLES_PER_PIXEL, samples_per_pixel));
    out.extend_from_slice(&be_elem((0x0028, 0x0004), "CS", photometric.as_bytes()));
    if samples_per_pixel == 3 {
        out.extend_from_slice(&be_us((0x0028, 0x0006), planar));
    }
    if frames > 1 {
        out.extend_from_slice(&be_text((0x0028, 0x0008), "IS", &frames.to_string()));
    }
    out.extend_from_slice(&be_text(TAG_PIXEL_SPACING, "DS", "1\\1"));
    out.extend_from_slice(&be_text(TAG_IPP, "DS", "0\\0\\0"));
    out.extend_from_slice(&be_text(TAG_IOP, "DS", "1\\0\\0\\0\\1\\0"));
    let disk_bytes = if vr == "OW" {
        let mut logical = logical_bytes.to_vec();
        if logical.len() % 2 == 1 {
            logical.push(0);
        }
        let mut swapped = Vec::with_capacity(logical.len());
        for pair in logical.as_chunks::<2>().0 {
            swapped.push(pair[1]);
            swapped.push(pair[0]);
        }
        swapped
    } else {
        even(logical_bytes.to_vec(), 0)
    };
    out.extend_from_slice(&be_elem(TAG_PIXEL_DATA, vr, &disk_bytes));
    out
}

#[test]
fn explicit_vr_big_endian_8bit_ow_is_byte_swapped_but_ob_is_not() {
    // Mono, odd dimensions, multi-frame.
    let frames = 3u16;
    let rows = 5u16;
    let cols = 7u16;
    let samples: Vec<u8> = (0..usize::from(rows) * usize::from(cols) * usize::from(frames))
        .map(|index| ((index * 37 + 11) & 0xFF) as u8)
        .collect();
    for vr in ["OW", "OB"] {
        let file = big_endian_8bit_bytes(rows, cols, frames, 1, 0, "MONOCHROME2", vr, &samples);
        let image = parse_dicom(&file).unwrap_or_else(|err| panic!("{vr}: {err}"));
        let expected: Vec<i32> = samples.iter().map(|&value| i32::from(value)).collect();
        let actual: Vec<i32> = image
            .frames
            .iter()
            .flat_map(|frame| frame.samples.iter().copied())
            .collect();
        assert_eq!(actual, expected, "mono multi-frame {vr}");
    }

    // RGB planar 0 and 1, odd dimensions.
    let rows = 5u16;
    let cols = 7u16;
    let pixels = usize::from(rows) * usize::from(cols);
    let interleaved: Vec<u8> = (0..pixels * 3)
        .map(|index| ((index * 19 + 5) & 0xFF) as u8)
        .collect();
    let planar1: Vec<u8> = {
        let mut out = Vec::with_capacity(interleaved.len());
        for channel in 0..3 {
            for pixel in 0..pixels {
                out.push(interleaved[pixel * 3 + channel]);
            }
        }
        out
    };
    let expected: Vec<i32> = interleaved.iter().map(|&value| i32::from(value)).collect();
    for (planar, logical) in [(0u16, interleaved.as_slice()), (1u16, planar1.as_slice())] {
        for vr in ["OW", "OB"] {
            let file = big_endian_8bit_bytes(rows, cols, 1, 3, planar, "RGB", vr, logical);
            let image =
                parse_dicom(&file).unwrap_or_else(|err| panic!("rgb planar {planar} {vr}: {err}"));
            assert_eq!(
                image.frames[0].samples, expected,
                "rgb planar {planar} {vr}"
            );
        }
    }
}

#[test]
fn explicit_vr_big_endian_parses_metadata_and_pixels() {
    let image = parse_dicom(&big_endian_bytes()).expect("parse big endian");
    assert_eq!(image.transfer_syntax, TransferSyntax::ExplicitVrBigEndian);
    assert_eq!(image.series_uid, "1.2.3.500");
    assert_eq!(image.rows, 2);
    assert_eq!(image.cols, 2);
    assert_eq!(image.frames[0].samples, vec![1, 2, 300, 40_000]);
}

#[test]
fn raw_deflated_dataset_with_stored_block_parses() {
    let spec = ImageSpec::new("1.2.3.501", 2, 2, vec![1, 2, 300, 40_000]);
    let dataset = image_dataset_bytes(&spec);
    let mut compressed = Vec::new();
    compressed.push(0x01); // BFINAL=1, BTYPE=00 (stored), padding bits zero
    compressed.extend_from_slice(&(dataset.len() as u16).to_le_bytes());
    compressed.extend_from_slice(&(!(dataset.len() as u16)).to_le_bytes());
    compressed.extend_from_slice(&dataset);
    let mut file = file_meta(TS_DEFLATED_EXPLICIT_LE);
    file.extend_from_slice(&even(compressed, 0));
    let image = parse_dicom(&file).expect("parse deflated stored block");
    assert_eq!(
        image.transfer_syntax,
        TransferSyntax::DeflatedExplicitVrLittleEndian
    );
    assert_eq!(image.frames[0].samples, vec![1, 2, 300, 40_000]);
}

#[test]
fn deflated_output_is_bounded_by_memory_budget() {
    // A stored block declaring 1 MiB of zeros compresses to about 1 MiB;
    // use a tiny budget to check the inflater stops before producing it all.
    let len = 4096usize;
    let mut compressed = Vec::new();
    compressed.push(0x01);
    compressed.extend_from_slice(&(len as u16).to_le_bytes());
    compressed.extend_from_slice(&(!(len as u16)).to_le_bytes());
    compressed.extend_from_slice(&vec![0u8; len]);
    let mut file = file_meta(TS_DEFLATED_EXPLICIT_LE);
    file.extend_from_slice(&compressed);
    let err = parse_dicom_with_memory_limit(&file, 1024).expect_err("must bound output");
    assert!(matches!(err, Error::Parse(_)));
    assert!(err.to_string().to_lowercase().contains("memory"));
}

#[test]
fn deflated_inflation_stops_early_on_unusable_dataset_header() {
    // The inflated dataset begins with an invalid explicit-VR header. Even
    // though the stream is tiny compressed, decompressing all of it would
    // produce hundreds of MiB; the parser must reject the header early.
    let repeats = 300_000usize; // 77,400,000 inflated zero bytes
    let compressed = deflate_zero_bomb(repeats);
    let mut file = file_meta(TS_DEFLATED_EXPLICIT_LE);
    file.extend_from_slice(&even(compressed, 0));
    let started = std::time::Instant::now();
    let err = parse_dicom_with_memory_limit(&file, 128 * 1024 * 1024)
        .expect_err("invalid deflated header must be rejected");
    let elapsed = started.elapsed();
    assert!(matches!(err, Error::Parse(_)), "{err:?}");
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("header") && message.contains("stopped early"),
        "error should identify the early header rejection: {message}"
    );
    assert!(
        elapsed < std::time::Duration::from_secs(2),
        "inflater did not stop early: {elapsed:?}"
    );
}

#[test]
fn encapsulated_uncompressed_single_and_multiframe_parse() {
    let spec = ImageSpec::new("1.2.3.502", 2, 2, vec![1, 2, 3, 4]);
    let dataset = metadata_dataset_bytes(&spec);
    let pixel: Vec<u8> = [1u16, 2, 3, 4]
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let mut file = file_meta(TS_ENCAPSULATED_UNCOMPRESSED_LE);
    file.extend_from_slice(&dataset);
    file.extend_from_slice(&encapsulated_pixel_data(&[0], std::slice::from_ref(&pixel)));
    let image = parse_dicom(&file).expect("parse encapsulated uncompressed");
    assert_eq!(
        image.transfer_syntax,
        TransferSyntax::EncapsulatedUncompressedExplicitVrLittleEndian
    );
    assert_eq!(image.frames[0].samples, vec![1, 2, 3, 4]);

    let mut multi = ImageSpec::new("1.2.3.503", 1, 2, vec![5, 6, 7, 8]);
    multi.number_of_frames = Some(2);
    let multi_dataset = metadata_dataset_bytes(&multi);
    let frame0: Vec<u8> = [5u16, 6].iter().flat_map(|v| v.to_le_bytes()).collect();
    let frame1: Vec<u8> = [7u16, 8].iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut file = file_meta(TS_ENCAPSULATED_UNCOMPRESSED_LE);
    file.extend_from_slice(&multi_dataset);
    file.extend_from_slice(&encapsulated_pixel_data(
        &[0, (8 + frame0.len()) as u32],
        &[frame0, frame1],
    ));
    let image = parse_dicom(&file).expect("parse multi-frame encapsulated uncompressed");
    assert_eq!(image.frames.len(), 2);
    assert_eq!(image.frames[0].samples, vec![5, 6]);
    assert_eq!(image.frames[1].samples, vec![7, 8]);
}

#[test]
fn a_deflated_series_after_a_sequence_without_length_is_found() {
    let dir = TempDir::new("deflated-sequence");
    let spec = slice_spec("1.2.3.503", 2, 2, vec![1, 2, 300, 40_000], [0.0; 3]);
    let sequence = sequence_explicit((0x0008, 0x1140), &[item_undefined(&[])], true);
    let dataset = [sequence, image_dataset_bytes(&spec)].concat();
    let compressed = even(deflate_stored(&dataset), 0);
    let file = [file_meta(TS_DEFLATED_EXPLICIT_LE), compressed].concat();
    dir.write("IM0", &file);
    let path = dir.path().to_str().unwrap();
    let args = ["probe", path, "--series", "1.2.3.503", "--voxel", "0,1,0"];
    trasluz::cli::run(&args.map(Into::into)).expect("the series");
}
