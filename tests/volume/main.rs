#[path = "../common/mod.rs"]
mod common;
mod series;
mod tilted;

use common::*;
use trasluz::dicom::{DicomImage, parse_dicom};
use trasluz::error::Error;
use trasluz::volume::{
    ProbeResult, Volume, assemble_series, group_by_series, load_images_from_dir, load_volumes,
    scan_directory,
};

fn base_spec(
    series: &str,
    rows: u16,
    cols: u16,
    samples: Vec<i32>,
    spacing: [f64; 2],
    ipp: [f64; 3],
) -> ImageSpec {
    let mut spec = ImageSpec::new(series, rows, cols, samples);
    spec.spacing = spacing;
    spec.ipp = ipp;
    spec
}

fn parse_specs(specs: &[ImageSpec]) -> Vec<DicomImage> {
    specs
        .iter()
        .map(|spec| parse_dicom(&image_bytes(spec)).expect("parse synthetic slice"))
        .collect()
}

fn assemble_specs(specs: &[ImageSpec]) -> Result<Volume, Error> {
    let images = parse_specs(specs);
    assemble_series(&images)
}

fn assert_approx(actual: f64, expected: f64, tolerance: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{label}: expected {expected}, got {actual}"
    );
}

const SERIES_A: &str = "1.2.826.0.1.3680043.8.498.200.1";
const SERIES_B: &str = "1.2.826.0.1.3680043.8.498.200.2";
