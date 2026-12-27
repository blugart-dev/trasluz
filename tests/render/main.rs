#[path = "../common/mod.rs"]
mod common;
mod directions;
mod pictures;
mod sheared;

use std::io::Cursor;

use common::*;
use trasluz::dicom::{DicomImage, parse_dicom};
use trasluz::error::Error;
use trasluz::render::{
    Plane, RenderedImage, Window, encode_png, render_mip, render_slice, write_png,
};
use trasluz::volume::{Volume, assemble_series};

const SERIES: &str = "1.2.826.0.1.3680043.8.498.300.1";

fn spec(rows: u16, cols: u16, samples: Vec<i32>, spacing: [f64; 2], ipp: [f64; 3]) -> ImageSpec {
    let mut s = ImageSpec::new(SERIES, rows, cols, samples);
    s.spacing = spacing;
    s.ipp = ipp;
    s
}

fn volume_from(specs: &[ImageSpec]) -> Volume {
    let images: Vec<DicomImage> = specs
        .iter()
        .map(|s| parse_dicom(&image_bytes(s)).expect("parse synthetic slice"))
        .collect();
    assemble_series(&images).expect("assemble synthetic volume")
}

fn identity_window() -> Window {
    Window::parse("127.5,255").expect("identity window")
}

fn decode_png(bytes: &[u8]) -> (u32, u32, png::ColorType, png::BitDepth, Vec<u8>) {
    let decoder = png::Decoder::new(Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("PNG header");
    let buffer_size = reader.output_buffer_size().expect("PNG buffer size");
    let mut buffer = vec![0u8; buffer_size];
    let info = reader.next_frame(&mut buffer).expect("PNG frame");
    buffer.truncate(info.buffer_size());
    (
        info.width,
        info.height,
        info.color_type,
        info.bit_depth,
        buffer,
    )
}

fn plane_index_limit(plane: Plane, volume: &Volume) -> usize {
    match plane {
        Plane::Axial => volume.slices,
        Plane::Coronal | Plane::Sagittal => volume.slices.max(volume.rows).max(volume.cols),
    }
}

fn assert_all_planes_equal(a: &Volume, b: &Volume, label: &str) {
    let w = identity_window();
    for plane in [Plane::Axial, Plane::Coronal, Plane::Sagittal] {
        let limit = plane_index_limit(plane, a).min(plane_index_limit(plane, b));
        for index in 0..limit {
            let left = render_slice(a, plane, index, w);
            let right = render_slice(b, plane, index, w);
            match (left, right) {
                (Ok(left), Ok(right)) => {
                    assert_eq!(left, right, "{label}: {plane} slice {index}");
                }
                (Err(_), Err(_)) => {}
                (left, right) => panic!(
                    "{label}: {plane} slice {index} differs in success: left={left:?} right={right:?}"
                ),
            }
        }
        let left = render_mip(a, plane, w);
        let right = render_mip(b, plane, w);
        match (left, right) {
            (Ok(left), Ok(right)) => assert_eq!(left, right, "{label}: {plane} MIP"),
            (Err(_), Err(_)) => {}
            (left, right) => {
                panic!("{label}: {plane} MIP differs in success: left={left:?} right={right:?}")
            }
        }
    }
}

fn tilted_axial_volume(iop: [f64; 6]) -> Volume {
    let s0 = {
        let mut s = spec(
            2,
            3,
            vec![10, 20, 30, 40, 50, 60],
            [1.0, 1.0],
            [0.0, 0.0, 0.0],
        );
        s.iop = iop;
        s
    };
    let s1 = {
        let mut s = spec(
            2,
            3,
            vec![110, 120, 130, 140, 150, 160],
            [1.0, 1.0],
            [0.0, 0.0, 1.0],
        );
        s.iop = iop;
        s
    };
    volume_from(&[s0, s1])
}
