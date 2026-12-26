mod common;

use std::process::Command;
use std::time::{Duration, Instant};

use common::jpeg::{LosslessJpegSpec, encode_lossless_jpeg, jpeg_dicom_file};
use common::*;
use trasluz::dicom::parse_dicom;
use trasluz::render::{Plane, Window, render_mip};
use trasluz::volume::assemble_series;

fn run_timed(binary: &str, args: &[String]) -> (Duration, std::process::Output) {
    let start = Instant::now();
    let output = Command::new(binary)
        .args(args)
        .output()
        .expect("spawn trasluz release binary");
    let elapsed = start.elapsed();
    (elapsed, output)
}

#[test]
#[ignore = "performance measurement; run with cargo test --release --offline --test perf -- --ignored --nocapture"]
fn measure_512x512x300_release() {
    let dir = TempDir::new("perf_512x512x300");
    let width = 512usize;
    let height = 512usize;
    let slices = 300usize;
    let precision = 12u8;
    let uid = "1.2.826.0.1.3680043.8.498.900.1";
    let generation_start = Instant::now();

    for slice_index in 0..slices {
        let mut samples = Vec::with_capacity(width * height);
        let slice_offset = (slice_index * 17) % 4096;
        for y in 0..height {
            for x in 0..width {
                // Smooth low-frequency pattern plus a little texture; keeps
                // lossless differences small while varying across slices.
                let value =
                    (slice_offset + ((x * 3 + y * 2) % 512) + ((x * y) % 31) + (y % 7) * 13) % 4096;
                samples.push(value as u16);
            }
        }
        let stream = encode_lossless_jpeg(&LosslessJpegSpec {
            width,
            height,
            precision,
            predictor: 7,
            point_transform: 0,
            restart_interval: 0,
            samples: &samples,
        });
        let mut spec = ImageSpec::new(uid, height as u16, width as u16, Vec::new());
        spec.modality = "CT".to_string();
        spec.bits_allocated = 16;
        spec.bits_stored = Some(u16::from(precision));
        spec.high_bit = Some(u16::from(precision) - 1);
        spec.ipp = [0.0, 0.0, slice_index as f64];
        let bytes = jpeg_dicom_file(&spec, TS_JPEG_LOSSLESS_P14, &[], &[stream]);
        std::fs::write(
            dir.path().join(format!("slice_{slice_index:03}.dcm")),
            bytes,
        )
        .expect("write synthetic performance slice");
    }
    let generation = generation_start.elapsed();
    eprintln!(
        "generated {slices} slices of {width}x{height} in {:.3}s",
        generation.as_secs_f64()
    );

    let binary = env!("CARGO_BIN_EXE_trasluz");
    let dir_arg = dir.path().to_str().expect("UTF-8 temp path").to_string();
    let output_png = dir
        .path()
        .with_extension(format!("perf-{}.png", std::process::id()));
    let _ = std::fs::remove_file(&output_png);
    let png_arg = output_png.to_str().expect("UTF-8 path").to_string();

    let (series_time, series_output) = run_timed(binary, &["series".to_string(), dir_arg.clone()]);
    assert!(
        series_output.status.success(),
        "series failed: {}",
        String::from_utf8_lossy(&series_output.stderr)
    );
    let series_json: serde_json::Value =
        serde_json::from_slice(&series_output.stdout).expect("series JSON");
    assert_eq!(series_json["series"][0]["slices"], slices);

    let (slice_time, slice_output) = run_timed(
        binary,
        &[
            "slice".to_string(),
            dir_arg.clone(),
            "--series".to_string(),
            uid.to_string(),
            "--plane".to_string(),
            "axial".to_string(),
            "--index".to_string(),
            "150".to_string(),
            "--window".to_string(),
            "2048,4096".to_string(),
            "--out".to_string(),
            png_arg.clone(),
        ],
    );
    assert!(
        slice_output.status.success(),
        "slice failed: {}",
        String::from_utf8_lossy(&slice_output.stderr)
    );

    let (mip_time, mip_output) = run_timed(
        binary,
        &[
            "mip".to_string(),
            dir_arg,
            "--series".to_string(),
            uid.to_string(),
            "--plane".to_string(),
            "axial".to_string(),
            "--window".to_string(),
            "2048,4096".to_string(),
            "--out".to_string(),
            png_arg,
        ],
    );
    assert!(
        mip_output.status.success(),
        "mip failed: {}",
        String::from_utf8_lossy(&mip_output.stderr)
    );
    let _ = std::fs::remove_file(&output_png);

    eprintln!("series: {:.3}s", series_time.as_secs_f64());
    eprintln!("slice:  {:.3}s", slice_time.as_secs_f64());
    eprintln!("mip:    {:.3}s", mip_time.as_secs_f64());
}

#[test]
#[ignore = "performance profiling; run with cargo test --release --offline --test perf -- --ignored --nocapture"]
fn profile_512x512x133_ct_coronal_sagittal() {
    let dir = TempDir::new("profile_512x512x133");
    let width = 512usize;
    let height = 512usize;
    let slices = 133usize;
    let precision = 12u8;
    let uid = "1.2.826.0.1.3680043.8.498.900.2";
    let pixel_spacing = 0.8f64;
    let slice_spacing = 1.5f64;
    let generation_start = Instant::now();
    let mut paths = Vec::with_capacity(slices);

    for slice_index in 0..slices {
        let mut samples = Vec::with_capacity(width * height);
        let slice_offset = (slice_index * 23) % 4096;
        for y in 0..height {
            for x in 0..width {
                let value = (slice_offset
                    + ((x * 3 + y * 2) % 512)
                    + ((x * y) % 31)
                    + (y % 7) * 13
                    + (x % 5) * 3)
                    % 4096;
                samples.push(value as u16);
            }
        }
        let stream = encode_lossless_jpeg(&LosslessJpegSpec {
            width,
            height,
            precision,
            predictor: 7,
            point_transform: 0,
            restart_interval: 0,
            samples: &samples,
        });
        let mut spec = ImageSpec::new(uid, height as u16, width as u16, Vec::new());
        spec.modality = "CT".to_string();
        spec.bits_allocated = 16;
        spec.bits_stored = Some(u16::from(precision));
        spec.high_bit = Some(u16::from(precision) - 1);
        spec.spacing = [pixel_spacing, pixel_spacing];
        spec.ipp = [0.0, 0.0, slice_index as f64 * slice_spacing];
        spec.slice_spacing_hint = Some(slice_spacing);
        let bytes = jpeg_dicom_file(&spec, TS_JPEG_LOSSLESS_P14, &[], &[stream]);
        let path = dir.path().join(format!("slice_{slice_index:03}.dcm"));
        std::fs::write(&path, bytes).expect("write synthetic profile slice");
        paths.push(path);
    }
    eprintln!(
        "generated {slices} slices of {width}x{height} in {:.3}s",
        generation_start.elapsed().as_secs_f64()
    );

    let binary = env!("CARGO_BIN_EXE_trasluz");
    let dir_arg = dir.path().to_str().expect("UTF-8 temp path").to_string();
    let output_png = dir
        .path()
        .with_extension(format!("profile-{}.png", std::process::id()));
    let png_arg = output_png.to_str().expect("UTF-8 path").to_string();

    for plane in ["coronal", "sagittal"] {
        let (elapsed, output) = run_timed(
            binary,
            &[
                "mip".to_string(),
                dir_arg.clone(),
                "--series".to_string(),
                uid.to_string(),
                "--plane".to_string(),
                plane.to_string(),
                "--window".to_string(),
                "2048,4096".to_string(),
                "--out".to_string(),
                png_arg.clone(),
            ],
        );
        assert!(
            output.status.success(),
            "mip {plane} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        eprintln!("cli mip {plane}: {:.3}s", elapsed.as_secs_f64());
    }

    let (series_time, series_output) = run_timed(binary, &["series".to_string(), dir_arg.clone()]);
    assert!(
        series_output.status.success(),
        "series failed: {}",
        String::from_utf8_lossy(&series_output.stderr)
    );
    eprintln!(
        "cli series (metadata scan + assembly): {:.3}s",
        series_time.as_secs_f64()
    );

    let mut read_total = Duration::ZERO;
    let mut parse_total = Duration::ZERO;
    let mut bytes_list = Vec::with_capacity(paths.len());
    for path in &paths {
        let start = Instant::now();
        let bytes = std::fs::read(path).expect("read synthetic slice");
        read_total += start.elapsed();
        bytes_list.push(bytes);
    }
    let mut images = Vec::with_capacity(bytes_list.len());
    for bytes in &bytes_list {
        let start = Instant::now();
        images.push(parse_dicom(bytes).expect("parse synthetic slice"));
        parse_total += start.elapsed();
    }
    let start = Instant::now();
    let mut volume = assemble_series(&images).expect("assemble synthetic volume");
    let assembly_time = start.elapsed();
    eprintln!(
        "phase read: {:.3}s, parse+decode sequential: {:.3}s, assembly(with clone): {:.3}s",
        read_total.as_secs_f64(),
        parse_total.as_secs_f64(),
        assembly_time.as_secs_f64()
    );
    for plane in [Plane::Coronal, Plane::Sagittal] {
        let window = Window::parse("2048,4096").expect("window");
        let start = Instant::now();
        let image = render_mip(&volume, plane, window).expect("render mip");
        eprintln!(
            "phase render_mip {} ({}x{}): {:.3}s",
            plane,
            image.width,
            image.height,
            start.elapsed().as_secs_f64()
        );
    }
    let _ = std::fs::remove_file(&output_png);
    // Keep volume live so the compiler cannot discard the loaded pixel data.
    volume.data.shrink_to_fit();
}
