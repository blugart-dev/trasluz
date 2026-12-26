mod common;

use common::jpeg::*;
use common::jpeg_ls::*;
use common::*;
use trasluz::dicom::parse_dicom;
use trasluz::error::Error;

fn jls_image_spec(
    rows: u16,
    cols: u16,
    bits_allocated: u16,
    bits_stored: u16,
    pixel_representation: u16,
    frames: usize,
) -> ImageSpec {
    let mut spec = ImageSpec::new("1.2.3.202", rows, cols, Vec::new());
    spec.modality = "MR".to_string();
    spec.bits_allocated = bits_allocated;
    spec.bits_stored = Some(bits_stored);
    spec.high_bit = Some(bits_stored - 1);
    spec.pixel_representation = pixel_representation;
    if frames > 1 {
        spec.number_of_frames = Some(frames as u32);
    }
    spec
}

fn parse_stream(spec: &ImageSpec, ts_uid: &str, stream: &[u8]) -> Result<Vec<i32>, Error> {
    let file = jpeg_dicom_file(spec, ts_uid, &[], &[stream.to_vec()]);
    Ok(parse_dicom(&file)?.frames[0].samples.clone())
}

fn patterned(width: usize, height: usize, precision: u8, seed: u32) -> Vec<u16> {
    let modulus = 1u32 << precision;
    let mut samples = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let value = (x as u32 * 97
                + y as u32 * 53
                + seed * 31
                + ((x * y + 2 * x) as u32) * 11
                + if y % 3 == 0 { 137 } else { 0 })
                % modulus;
            samples.push(value as u16);
        }
    }
    samples
}

fn encode(width: usize, height: usize, precision: u8, near: u8, samples: &[u16]) -> Vec<u8> {
    encode_jpegls_jpeg(&JlsJpegSpec {
        width,
        height,
        precision,
        near,
        samples,
    })
}

fn bot_offsets_for_frames(frame_fragments: &[Vec<Vec<u8>>]) -> Vec<u32> {
    let mut offset = 0u32;
    let mut entries = Vec::new();
    for frame in frame_fragments {
        entries.push(offset);
        for fragment in frame {
            offset += 8 + fragment.len() as u32;
        }
    }
    entries
}

#[test]
fn jpegls_lossless_decodes_precisions_2_through_16_exactly() {
    for precision in 2..=16u8 {
        let width = 11usize;
        let height = 8usize;
        let samples = patterned(width, height, precision, u32::from(precision));
        let stream = encode(width, height, precision, 0, &samples);
        let bits_allocated = if precision <= 8 { 8 } else { 16 };
        let spec = jls_image_spec(
            height as u16,
            width as u16,
            bits_allocated,
            u16::from(precision),
            0,
            1,
        );
        for ts_uid in [TS_JPEG_LS_LOSSLESS, TS_JPEG_LS_NEAR] {
            let decoded = parse_stream(&spec, ts_uid, &stream)
                .unwrap_or_else(|err| panic!("precision {precision} {ts_uid}: {err}"));
            let expected: Vec<i32> = samples.iter().map(|&v| i32::from(v)).collect();
            assert_eq!(decoded, expected, "precision {precision} {ts_uid}");
        }
    }
}

#[test]
fn jpegls_near_lossless_bounds_each_sample_by_near() {
    for (precision, near_values) in [
        (8u8, vec![1u8, 2, 5]),
        (12u8, vec![1u8, 4]),
        (16u8, vec![1u8, 3]),
    ] {
        let width = 13usize;
        let height = 9usize;
        let samples = patterned(width, height, precision, u32::from(precision) + 9);
        let bits_allocated = if precision <= 8 { 8 } else { 16 };
        let spec = jls_image_spec(
            height as u16,
            width as u16,
            bits_allocated,
            u16::from(precision),
            0,
            1,
        );
        for near in near_values {
            let stream = encode(width, height, precision, near, &samples);
            let decoded = parse_stream(&spec, TS_JPEG_LS_NEAR, &stream)
                .unwrap_or_else(|err| panic!("precision {precision} near {near}: {err}"));
            for (index, (&actual, &original)) in decoded.iter().zip(&samples).enumerate() {
                let error = (actual - i32::from(original)).abs();
                assert!(
                    error <= i32::from(near),
                    "precision {precision} near {near} pixel {index}: decoded {actual}, original {original}"
                );
            }
            // The lossless syntax must refuse a nonzero NEAR parameter.
            let err = parse_stream(&spec, TS_JPEG_LS_LOSSLESS, &stream)
                .expect_err("lossless syntax with near > 0");
            assert!(matches!(err, Error::Parse(_) | Error::Unsupported(_)));
            assert!(
                err.to_string().to_lowercase().contains("near")
                    || err.to_string().to_lowercase().contains("lossless")
            );
        }
    }
}

#[test]
fn jpegls_run_mode_regular_mode_and_ff_escape_roundtrip() {
    let width = 19usize;
    let height = 7usize;
    // Long flat runs, abrupt transitions, and values that force 0xFF bytes.
    let mut samples = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let value = match (y, x) {
                (0, _) => 255,
                (1, 0..=5) => 255,
                (1, 6..=12) => 0,
                (1, _) => 255,
                (2, _) => ((x * 17) % 256) as u16,
                (3, _) => 128,
                (4, _) if x % 2 == 0 => 255,
                (4, _) => 254,
                (5, _) => ((x * 29 + y * 7) % 256) as u16,
                _ => 0,
            };
            samples.push(value);
        }
    }
    let stream = encode(width, height, 8, 0, &samples);
    assert!(
        stream
            .windows(2)
            .any(|pair| pair[0] == 0xFF && pair[1] < 0x80 && pair[1] != 0x00),
        "fixture should exercise JPEG-LS 7-bit escaping after 0xFF"
    );
    let spec = jls_image_spec(height as u16, width as u16, 8, 8, 0, 1);
    let decoded = parse_stream(&spec, TS_JPEG_LS_LOSSLESS, &stream).expect("run/escape");
    let expected: Vec<i32> = samples.iter().map(|&v| i32::from(v)).collect();
    assert_eq!(decoded, expected);

    // A constant all-0xFF image is all run mode and maximum escaping.
    let constant = vec![255u16; 16 * 5];
    let stream = encode(16, 5, 8, 0, &constant);
    let spec = jls_image_spec(5, 16, 8, 8, 0, 1);
    let decoded = parse_stream(&spec, TS_JPEG_LS_LOSSLESS, &stream).expect("constant");
    assert_eq!(decoded, vec![255; 16 * 5]);
}

#[test]
fn jpegls_fragments_bot_and_multiframe_decode() {
    let width = 10usize;
    let height = 7usize;
    let precision = 12u8;
    let spec = jls_image_spec(height as u16, width as u16, 16, 12, 0, 2);
    for (ts_uid, near) in [(TS_JPEG_LS_LOSSLESS, 0i32), (TS_JPEG_LS_NEAR, 1)] {
        let samples0 = patterned(width, height, precision, 1);
        let samples1 = patterned(width, height, precision, 2);
        let stream0 = encode(width, height, precision, near as u8, &samples0);
        let stream1 = encode(width, height, precision, near as u8, &samples1);
        let split = |stream: &[u8]| -> Vec<Vec<u8>> {
            let a = stream.len() / 4;
            let b = stream.len() / 2;
            let c = 3 * stream.len() / 4;
            vec![
                stream[..a].to_vec(),
                stream[a..b].to_vec(),
                stream[b..c].to_vec(),
                stream[c..].to_vec(),
            ]
        };
        let frame_fragments = [split(&stream0), split(&stream1)];
        let bot = bot_offsets_for_frames(&frame_fragments);
        let fragments: Vec<Vec<u8>> = frame_fragments.iter().flatten().cloned().collect();
        let with_bot = parse_dicom(&jpeg_dicom_file(&spec, ts_uid, &bot, &fragments))
            .expect("JPEG-LS multi-frame with BOT");
        assert_eq!(with_bot.frames.len(), 2);
        for (frame_index, frame) in with_bot.frames.iter().enumerate() {
            let original = if frame_index == 0 {
                &samples0
            } else {
                &samples1
            };
            for (index, (&actual, &source)) in frame.samples.iter().zip(original).enumerate() {
                assert!(
                    (actual - i32::from(source)).abs() <= near,
                    "frame {frame_index} pixel {index}: {actual} vs {source}"
                );
            }
        }
        let without_bot = parse_dicom(&jpeg_dicom_file(&spec, ts_uid, &[], &fragments))
            .expect("JPEG-LS multi-frame without BOT");
        assert_eq!(without_bot.frames.len(), 2);
        assert_eq!(without_bot.frames[0].samples.len(), width * height);
    }

    let samples0 = patterned(width, height, precision, 1);
    let stream0 = encode(width, height, precision, 0, &samples0);
    let single_fragments = {
        let a = stream0.len() / 4;
        let b = stream0.len() / 2;
        let c = 3 * stream0.len() / 4;
        vec![
            stream0[..a].to_vec(),
            stream0[a..b].to_vec(),
            stream0[b..c].to_vec(),
            stream0[c..].to_vec(),
        ]
    };
    let mut single_fragments = single_fragments;
    single_fragments.last_mut().unwrap().push(0);
    let single_spec = jls_image_spec(height as u16, width as u16, 16, 12, 0, 1);
    let image = parse_dicom(&jpeg_dicom_file(
        &single_spec,
        TS_JPEG_LS_LOSSLESS,
        &[],
        &single_fragments,
    ))
    .expect("single fragmented JPEG-LS frame");
    let expected: Vec<i32> = samples0.iter().map(|&v| i32::from(v)).collect();
    assert_eq!(image.frames[0].samples, expected);
}

#[test]
fn jpegls_signed_storage_masks_and_sign_extends() {
    let samples = vec![0x800u16, 0x7FF, 0, 0xFFF, 100, 2000, 3000, 4095];
    let stream = encode(4, 2, 12, 0, &samples);
    let spec = jls_image_spec(2, 4, 16, 12, 1, 1);
    let decoded = parse_stream(&spec, TS_JPEG_LS_LOSSLESS, &stream).expect("signed JPEG-LS");
    assert_eq!(decoded, vec![-2048, 2047, 0, -1, 100, 2000, -1096, -1]);
}

fn jls_stream_error(label: &str, spec: &ImageSpec, ts_uid: &str, stream: &[u8]) -> Error {
    let file = jpeg_dicom_file(spec, ts_uid, &[], &[stream.to_vec()]);
    match std::panic::catch_unwind(|| parse_dicom(&file)) {
        Ok(Err(err)) => err,
        Ok(Ok(_)) => panic!("{label}: malformed JPEG-LS was accepted"),
        Err(_) => panic!("{label}: parser panicked"),
    }
}

fn jls_sof(width: usize, height: usize, precision: u8, components: &[(u8, u8)]) -> Vec<u8> {
    let mut sof = vec![precision];
    sof.extend_from_slice(&(height as u16).to_be_bytes());
    sof.extend_from_slice(&(width as u16).to_be_bytes());
    sof.push(components.len() as u8);
    for &(id, sampling) in components {
        sof.extend_from_slice(&[id, sampling, 0]);
    }
    sof
}

#[test]
fn jpegls_rejects_colour_headers_and_structural_damage() {
    let spec = jls_image_spec(8, 8, 8, 8, 0, 1);
    let sos = [1u8, 1, 0, 0, 0, 0];

    // Multi-component SOF55.
    let mut stream = vec![0xFF, 0xD8];
    stream.extend_from_slice(&jpeg_segment(
        0xF7,
        &jls_sof(8, 8, 8, &[(1, 0x11), (2, 0x11), (3, 0x11)]),
    ));
    stream.extend_from_slice(&jpeg_segment(0xDA, &sos));
    stream.extend_from_slice(&[0x00, 0xFF, 0xD9]);
    let err = jls_stream_error("multi-component SOF55", &spec, TS_JPEG_LS_LOSSLESS, &stream);
    assert!(matches!(err, Error::Unsupported(_)), "{err:?}");
    let message = err.to_string().to_lowercase();
    assert!(
        (message.contains("color") || message.contains("component"))
            && message.contains("not supported")
    );

    // Multi-component SOS.
    let mut stream = vec![0xFF, 0xD8];
    stream.extend_from_slice(&jpeg_segment(0xF7, &jls_sof(8, 8, 8, &[(1, 0x11)])));
    stream.extend_from_slice(&jpeg_segment(0xDA, &[2u8, 1, 0, 2, 0, 0, 0, 0]));
    stream.extend_from_slice(&[0x00, 0xFF, 0xD9]);
    assert!(matches!(
        jls_stream_error("multi-component SOS", &spec, TS_JPEG_LS_LOSSLESS, &stream),
        Error::Unsupported(_)
    ));

    // Subsampled component.
    let mut stream = vec![0xFF, 0xD8];
    stream.extend_from_slice(&jpeg_segment(0xF7, &jls_sof(8, 8, 8, &[(1, 0x22)])));
    stream.extend_from_slice(&jpeg_segment(0xDA, &sos));
    stream.extend_from_slice(&[0x00, 0xFF, 0xD9]);
    assert!(matches!(
        jls_stream_error("subsampled", &spec, TS_JPEG_LS_LOSSLESS, &stream),
        Error::Unsupported(_) | Error::Parse(_)
    ));

    // Wrong frame dimensions relative to DICOM Rows/Columns.
    let mut stream = vec![0xFF, 0xD8];
    stream.extend_from_slice(&jpeg_segment(0xF7, &jls_sof(9, 8, 8, &[(1, 0x11)])));
    stream.extend_from_slice(&jpeg_segment(0xDA, &sos));
    stream.extend_from_slice(&[0x00, 0xFF, 0xD9]);
    let err = jls_stream_error("dimension", &spec, TS_JPEG_LS_LOSSLESS, &stream);
    assert!(err.to_string().to_lowercase().contains("dimension"));

    // Missing SOF55 / SOS.
    let bad = vec![
        0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x08, 1, 1, 0, 0, 0, 0, 0xFF, 0xD9,
    ];
    assert!(matches!(
        jls_stream_error("missing sof", &spec, TS_JPEG_LS_LOSSLESS, &bad),
        Error::Parse(_)
    ));

    // Bad LSE length/type.
    let mut stream = vec![0xFF, 0xD8];
    stream.extend_from_slice(&jpeg_segment(0xF7, &jls_sof(8, 8, 8, &[(1, 0x11)])));
    stream.extend_from_slice(&jpeg_segment(0xF8, &[1, 0, 0]));
    stream.extend_from_slice(&jpeg_segment(0xDA, &sos));
    stream.extend_from_slice(&[0x00, 0xFF, 0xD9]);
    assert!(matches!(
        jls_stream_error("bad lse", &spec, TS_JPEG_LS_LOSSLESS, &stream),
        Error::Parse(_)
    ));

    // Entropy with no terminating one bits must error, not loop.
    let mut stream = vec![0xFF, 0xD8];
    stream.extend_from_slice(&jpeg_segment(0xF7, &jls_sof(8, 8, 8, &[(1, 0x11)])));
    stream.extend_from_slice(&jpeg_segment(0xDA, &sos));
    stream.extend_from_slice(&[0x00; 128]);
    stream.extend_from_slice(&[0xFF, 0xD9]);
    assert!(matches!(
        jls_stream_error("all-zero entropy", &spec, TS_JPEG_LS_LOSSLESS, &stream),
        Error::Parse(_)
    ));

    // Truncation at every prefix never panics.
    let samples = patterned(6, 4, 8, 5);
    let good = encode(6, 4, 8, 0, &samples);
    let spec = jls_image_spec(4, 6, 8, 8, 0, 1);
    for cut in 0..good.len() {
        let prefix = &good[..cut];
        assert!(
            std::panic::catch_unwind(|| {
                let file = jpeg_dicom_file(&spec, TS_JPEG_LS_LOSSLESS, &[], &[prefix.to_vec()]);
                parse_dicom(&file)
            })
            .is_ok(),
            "cut {cut} panicked"
        );
        let err = jls_stream_error(&format!("cut {cut}"), &spec, TS_JPEG_LS_LOSSLESS, prefix);
        assert!(matches!(err, Error::Parse(_)), "cut {cut}: {err:?}");
    }
}

#[test]
fn jpegls_header_and_bot_validation_errors() {
    let spec = jls_image_spec(8, 8, 8, 8, 0, 1);
    let sos = [1u8, 1, 0, 0, 0, 0];

    // Precision outside 2..=16.
    for precision in [1u8, 17u8] {
        let mut stream = vec![0xFF, 0xD8];
        stream.extend_from_slice(&jpeg_segment(0xF7, &jls_sof(8, 8, precision, &[(1, 0x11)])));
        stream.extend_from_slice(&jpeg_segment(0xDA, &sos));
        stream.extend_from_slice(&[0x00, 0xFF, 0xD9]);
        assert!(
            jls_stream_error("precision", &spec, TS_JPEG_LS_LOSSLESS, &stream)
                .to_string()
                .to_lowercase()
                .contains("precision")
        );
    }

    // Wrong SOF marker under JPEG-LS transfer syntax.
    let mut stream = vec![0xFF, 0xD8];
    stream.extend_from_slice(&jpeg_segment(0xC0, &jls_sof(8, 8, 8, &[(1, 0x11)])));
    stream.extend_from_slice(&jpeg_segment(0xDA, &sos));
    stream.extend_from_slice(&[0x00, 0xFF, 0xD9]);
    assert!(matches!(
        jls_stream_error("wrong sof", &spec, TS_JPEG_LS_LOSSLESS, &stream),
        Error::Unsupported(_) | Error::Parse(_)
    ));

    // Malformed BOT for two frames.
    let samples = patterned(4, 4, 8, 1);
    let stream = encode(4, 4, 8, 0, &samples);
    let frame_spec = jls_image_spec(4, 4, 8, 8, 0, 2);
    let fragments = vec![stream.clone(), stream];
    for bot in [vec![0u32], vec![0u32, 9999]] {
        let file = jpeg_dicom_file(&frame_spec, TS_JPEG_LS_LOSSLESS, &bot, &fragments);
        let result = std::panic::catch_unwind(|| parse_dicom(&file));
        assert!(matches!(result, Ok(Err(_))), "BOT {bot:?} must fail");
    }
}

#[test]
fn jpegls_lse_defaults_and_unsupported_scan_options() {
    let samples = patterned(9, 6, 8, 7);
    let stream = encode(9, 6, 8, 0, &samples);
    let sos = stream
        .windows(2)
        .position(|pair| pair == [0xFF, 0xDA])
        .expect("SOS marker");
    let spec = jls_image_spec(6, 9, 8, 8, 0, 1);
    let expected: Vec<i32> = samples.iter().map(|&v| i32::from(v)).collect();

    // LSE type 1 with zero values means "use defaults" per T.87.
    let lse = jpeg_segment(0xF8, &[1u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let mut with_lse = stream[..sos].to_vec();
    with_lse.extend_from_slice(&lse);
    with_lse.extend_from_slice(&stream[sos..]);
    let decoded = parse_stream(&spec, TS_JPEG_LS_LOSSLESS, &with_lse).expect("LSE defaults");
    assert_eq!(decoded, expected);

    // Truncated LSE type 1 and palette/oversize/unknown LSE types are rejected.
    for payload in [
        vec![1u8, 0, 0],
        vec![2u8, 0, 1, 2, 3],
        vec![3u8, 0, 1, 2, 3],
        vec![4u8, 0, 1],
        vec![9u8],
    ] {
        let mut bad = stream[..sos].to_vec();
        bad.extend_from_slice(&jpeg_segment(0xF8, &payload));
        bad.extend_from_slice(&stream[sos..]);
        assert!(
            std::panic::catch_unwind(|| parse_stream(&spec, TS_JPEG_LS_LOSSLESS, &bad)).is_ok(),
            "LSE {payload:?} panicked"
        );
        assert!(
            matches!(
                parse_stream(&spec, TS_JPEG_LS_LOSSLESS, &bad),
                Err(Error::Parse(_) | Error::Unsupported(_))
            ),
            "LSE {payload:?} was accepted"
        );
    }

    // DRI with zero disables restarts; nonzero is explicitly unsupported.
    let mut zero_dri = stream[..sos].to_vec();
    zero_dri.extend_from_slice(&jpeg_segment(0xDD, &[0u8, 0]));
    zero_dri.extend_from_slice(&stream[sos..]);
    assert_eq!(
        parse_stream(&spec, TS_JPEG_LS_LOSSLESS, &zero_dri).expect("DRI zero"),
        expected
    );
    for dri in [vec![0u8, 1], vec![0u8, 0, 1], vec![0u8, 0, 0, 1]] {
        let mut nonzero = stream[..sos].to_vec();
        nonzero.extend_from_slice(&jpeg_segment(0xDD, &dri));
        nonzero.extend_from_slice(&stream[sos..]);
        let err = parse_stream(&spec, TS_JPEG_LS_LOSSLESS, &nonzero)
            .expect_err("nonzero DRI must be rejected");
        assert!(matches!(err, Error::Unsupported(_)), "{err:?}");
    }

    // Interleaving, mapping selectors, and point transform are rejected.
    for (label, sos_payload) in [
        ("ilv", vec![1u8, 1, 0, 0, 1, 0]),
        ("mapping", vec![1u8, 1, 1, 0, 0, 0]),
        ("point", vec![1u8, 1, 0, 0, 0, 1]),
    ] {
        let mut bad = stream[..sos].to_vec();
        bad.extend_from_slice(&jpeg_segment(0xDA, &sos_payload));
        bad.extend_from_slice(&stream[sos + 10..]);
        let err = parse_stream(&spec, TS_JPEG_LS_LOSSLESS, &bad)
            .expect_err("unsupported SOS option must be rejected");
        assert!(
            matches!(err, Error::Parse(_) | Error::Unsupported(_)),
            "{label}: {err:?}"
        );
    }
}

#[test]
fn jpegls_precision_above_bits_stored_is_refused_or_preserves_values() {
    let samples: Vec<u16> = vec![0xABC, 0xFFF, 0x100, 0x800, 0x011, 0xFED];
    let stream = encode(3, 2, 12, 0, &samples);
    let spec = jls_image_spec(2, 3, 16, 8, 0, 1);
    match parse_stream(&spec, TS_JPEG_LS_LOSSLESS, &stream) {
        Ok(decoded) => {
            let expected: Vec<i32> = samples.iter().map(|&v| i32::from(v)).collect();
            assert_eq!(
                decoded, expected,
                "precision 12 JPEG-LS samples must not be silently masked to BitsStored 8"
            );
        }
        Err(err) => {
            let message = err.to_string().to_lowercase();
            assert!(
                message.contains("precision") && message.contains("bits"),
                "refusal should name precision/BitsStored: {message}"
            );
        }
    }
}

#[test]
fn jpegls_lossless_non_power_of_two_maxval_reduces_modulo_maxval_plus_one() {
    let samples: Vec<u16> = vec![0, 200, 199, 150, 128, 64, 1, 77, 100, 12, 199, 0];
    let stream = encode_jpegls_jpeg_with_maxval(
        &JlsJpegSpec {
            width: 4,
            height: 3,
            precision: 8,
            near: 0,
            samples: &samples,
        },
        200,
    );
    let spec = jls_image_spec(3, 4, 8, 8, 0, 1);
    let decoded = parse_stream(&spec, TS_JPEG_LS_LOSSLESS, &stream)
        .expect("MAXVAL=200 JPEG-LS lossless stream");
    let expected: Vec<i32> = samples.iter().map(|&v| i32::from(v)).collect();
    assert_eq!(decoded, expected);
}
