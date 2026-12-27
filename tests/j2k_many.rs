//! JPEG 2000 streams of a few KB that say they have millions of pieces.

#[path = "common/counting.rs"]
mod counting;

mod common;

use common::j2k::*;
use common::*;
use counting::{MB, alone, within};
use trasluz::dicom::{DicomImage, parse_dicom};
use trasluz::error::Error;

/// An image with one square tile of a side.
fn parse(side: u16, coding: &Coding, packets: &[u8]) -> Result<DicomImage, Error> {
    let mut spec = ImageSpec::new("1.2.3.901", side, side, Vec::new());
    spec.modality = "CT".to_string();
    spec.bits_allocated = 8;
    spec.bits_stored = Some(8);
    spec.high_bit = Some(7);
    let stream = one_tile_codestream(side, side, 8, coding, packets);
    parse_dicom(&j2k_dicom_file(&spec, TS_JPEG2000_LOSSLESS, &stream))
}

#[test]
fn layers_that_the_stream_cannot_hold_take_no_memory() {
    let _alone = alone();
    // 1024 precincts of 65 025 layers, in a few bytes.
    let coding = Coding {
        progression: 1,
        layers: 0xFE01,
        precinct: Some(0x22),
        ..Coding::default()
    };
    let error = within(8 * MB, "layers", || parse(128, &coding, &[0; 64]))
        .expect_err("packets that are not there");
    assert!(error.to_string().contains("packets"), "error: {error}");
}

#[test]
fn a_packet_for_each_byte_is_still_read() {
    let _alone = alone();
    for progression in 0..5 {
        let coding = Coding {
            progression,
            layers: 3,
            precinct: Some(0x55),
            ..Coding::default()
        };
        let image = parse(128, &coding, &[0; 16 * 3]).expect("empty packets");
        assert!(image.frames[0].samples.iter().all(|&sample| sample == 128));
        assert!(parse(128, &coding, &[0; 16 * 3 - 1]).is_err());
    }
}

#[test]
fn precincts_of_a_pixel_are_refused_before_they_take_memory() {
    let _alone = alone();
    let coding = Coding {
        precinct: Some(0x00),
        ..Coding::default()
    };
    let packets = vec![0; 1000 * 1000];
    let error = within(64 * MB, "precincts", || parse(1000, &coding, &packets))
        .expect_err("a precinct for each pixel");
    assert!(error.to_string().contains("precinct"), "error: {error}");
}

/// Each packet reads one bit of a tree with 262 144 code-blocks: to look at
/// each of them in each of the 65 535 layers would take hours.
#[test]
fn a_layer_looks_only_at_the_code_blocks_it_can_change() {
    let _alone = alone();
    let coding = Coding {
        layers: u16::MAX,
        ..Coding::default()
    };
    let image = parse(2048, &coding, &[0x80; 0xFFFF]).expect("no code-block is included");
    assert!(image.frames[0].samples.iter().all(|&sample| sample == 128));
}
