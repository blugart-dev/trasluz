mod common;

use common::*;
use voxel::dicom::{TransferSyntax, parse_dicom, parse_dicom_with_memory_limit};
use voxel::error::Error;

const TS_EXPLICIT_BIG_ENDIAN: &str = "1.2.840.10008.1.2.2";
const TS_DEFLATED_EXPLICIT_LE: &str = "1.2.840.10008.1.2.1.99";
const TS_ENCAPSULATED_UNCOMPRESSED_LE: &str = "1.2.840.10008.1.2.1.98";

fn even(mut value: Vec<u8>, pad: u8) -> Vec<u8> {
    if value.len() % 2 == 1 {
        value.push(pad);
    }
    value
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
