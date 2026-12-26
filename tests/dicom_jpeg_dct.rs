mod common;

use common::jpeg::*;
use common::jpeg_dct::*;
use common::*;
use trasluz::dicom::parse_dicom;
use trasluz::error::Error;

fn dct_image_spec(
    rows: u16,
    cols: u16,
    bits_allocated: u16,
    bits_stored: u16,
    pixel_representation: u16,
    frames: usize,
) -> ImageSpec {
    let mut spec = ImageSpec::new("1.2.3.201", rows, cols, Vec::new());
    spec.modality = "CT".to_string();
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
            let value = (x as u32 * 131
                + y as u32 * 71
                + seed * 17
                + ((x * x + 3 * y) as u32) * 19
                + if (x + y) % 5 == 0 { 400 } else { 0 })
                % modulus;
            samples.push(value as u16);
        }
    }
    samples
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

fn encode(
    width: usize,
    height: usize,
    precision: u8,
    restart_interval: usize,
    samples: &[u16],
    quant: &[u16; 64],
) -> EncodedDct {
    encode_dct_jpeg(&DctJpegSpec {
        width,
        height,
        precision,
        restart_interval,
        samples,
        quant,
    })
}

#[test]
fn baseline_and_extended_dct_decode_within_one_of_reference_idct() {
    for (precision, ts_uid) in [(8u8, TS_JPEG_BASELINE), (12u8, TS_JPEG_EXTENDED)] {
        let width = 13usize;
        let height = 10usize;
        let samples = patterned(width, height, precision, u32::from(precision));
        let quant = varied_quant_table();
        let encoded = encode(width, height, precision, 0, &samples, &quant);
        let bits_allocated = if precision == 8 { 8 } else { 16 };
        let spec = dct_image_spec(
            height as u16,
            width as u16,
            bits_allocated,
            u16::from(precision),
            0,
            1,
        );
        let file = jpeg_dicom_file(&spec, ts_uid, &[], std::slice::from_ref(&encoded.stream));
        let image = parse_dicom(&file).unwrap_or_else(|err| panic!("{ts_uid}: {err}"));
        assert_eq!(image.transfer_syntax.uid(), ts_uid);
        assert_eq!(image.frames.len(), 1);
        let decoded = &image.frames[0].samples;
        assert_eq!(decoded.len(), encoded.reference.len());
        for (index, (&actual, &expected)) in decoded.iter().zip(&encoded.reference).enumerate() {
            assert!(
                (actual - i32::from(expected)).abs() <= 1,
                "precision {precision} pixel {index}: decoded {actual}, reference {expected}"
            );
        }
    }
}

#[test]
fn dct_flat_dc_blocks_decode_exactly_for_8_and_12_bit_and_8_bit_extended() {
    for (precision, ts_uid, sof_marker) in [
        (8u8, TS_JPEG_BASELINE, 0xC0u8),
        (8u8, TS_JPEG_EXTENDED, 0xC1u8),
        (12u8, TS_JPEG_EXTENDED, 0xC1u8),
    ] {
        let width = 16usize;
        let height = 8usize;
        let value = if precision == 8 { 173u16 } else { 3001u16 };
        let samples = vec![value; width * height];
        let quant = flat_quant_table();
        let mut encoded = encode(width, height, precision, 0, &samples, &quant);
        // The test encoder picks SOF0 for 8-bit; force SOF1 for the extended
        // 8-bit case to exercise the SOF1 path.
        if precision == 8 && sof_marker == 0xC1 {
            let pos = encoded
                .stream
                .windows(2)
                .position(|pair| pair == [0xFF, 0xC0])
                .expect("SOF0 marker");
            encoded.stream[pos + 1] = 0xC1;
        }
        let bits_allocated = if precision == 8 { 8 } else { 16 };
        let spec = dct_image_spec(
            height as u16,
            width as u16,
            bits_allocated,
            u16::from(precision),
            0,
            1,
        );
        let decoded = parse_stream(&spec, ts_uid, &encoded.stream).expect("flat DCT");
        assert_eq!(decoded, vec![i32::from(value); width * height]);
    }
}

#[test]
fn dct_restart_markers_reset_dc_predictors_and_cycle() {
    let width = 17usize;
    let height = 11usize;
    let precision = 8u8;
    let samples = patterned(width, height, precision, 7);
    let quant = flat_quant_table();
    for restart_interval in [1usize, 2, 3, 5] {
        let encoded = encode(width, height, precision, restart_interval, &samples, &quant);
        let expected_rst = (0..7).any(|rst| {
            encoded
                .stream
                .windows(2)
                .any(|pair| pair == [0xFF, 0xD0 + rst])
        });
        assert!(expected_rst, "fixture should contain restart markers");
        let spec = dct_image_spec(height as u16, width as u16, 8, 8, 0, 1);
        let decoded = parse_stream(&spec, TS_JPEG_BASELINE, &encoded.stream)
            .unwrap_or_else(|err| panic!("restart interval {restart_interval}: {err}"));
        for (index, (&actual, &expected)) in decoded.iter().zip(&encoded.reference).enumerate() {
            assert!(
                (actual - i32::from(expected)).abs() <= 1,
                "restart {restart_interval} pixel {index}: {actual} vs {expected}"
            );
        }
    }
}

#[test]
fn dct_fragments_bot_and_multiframe_decode() {
    let width = 9usize;
    let height = 6usize;
    let precision = 8u8;
    let samples0 = patterned(width, height, precision, 1);
    let samples1 = patterned(width, height, precision, 2);
    let quant = flat_quant_table();
    let enc0 = encode(width, height, precision, 0, &samples0, &quant);
    let enc1 = encode(width, height, precision, 0, &samples1, &quant);

    let split = |stream: &[u8]| -> Vec<Vec<u8>> {
        let first = stream.len() / 3;
        let second = 2 * stream.len() / 3;
        vec![
            stream[..first].to_vec(),
            stream[first..second].to_vec(),
            stream[second..].to_vec(),
        ]
    };
    let frame_fragments = [split(&enc0.stream), split(&enc1.stream)];
    let bot = bot_offsets_for_frames(&frame_fragments);
    let fragments: Vec<Vec<u8>> = frame_fragments.iter().flatten().cloned().collect();
    let spec = dct_image_spec(height as u16, width as u16, 8, 8, 0, 2);

    let with_bot = parse_dicom(&jpeg_dicom_file(&spec, TS_JPEG_BASELINE, &bot, &fragments))
        .expect("baseline multi-frame with BOT");
    assert_eq!(with_bot.frames.len(), 2);
    for (frame, encoded) in with_bot.frames.iter().zip([&enc0, &enc1]) {
        for (index, (&actual, &expected)) in
            frame.samples.iter().zip(&encoded.reference).enumerate()
        {
            assert!((actual - i32::from(expected)).abs() <= 1, "pixel {index}");
        }
    }

    let without_bot = parse_dicom(&jpeg_dicom_file(&spec, TS_JPEG_BASELINE, &[], &fragments))
        .expect("baseline multi-frame without BOT");
    assert_eq!(without_bot.frames.len(), 2);
    assert_eq!(without_bot.frames[0].samples.len(), width * height);
    assert_eq!(without_bot.frames[1].samples.len(), width * height);

    let mut single_fragments = split(&enc0.stream);
    single_fragments.last_mut().unwrap().push(0);
    let single = dct_image_spec(height as u16, width as u16, 8, 8, 0, 1);
    let image = parse_dicom(&jpeg_dicom_file(
        &single,
        TS_JPEG_BASELINE,
        &[],
        &single_fragments,
    ))
    .expect("single frame fragmented");
    for (index, (&actual, &expected)) in image.frames[0]
        .samples
        .iter()
        .zip(&enc0.reference)
        .enumerate()
    {
        assert!((actual - i32::from(expected)).abs() <= 1, "pixel {index}");
    }
}

#[test]
fn dct_signed_storage_masks_and_sign_extends() {
    let width = 8usize;
    let height = 16usize;
    let mut samples = Vec::with_capacity(width * height);
    samples.extend(std::iter::repeat_n(0x800u16, width * 8));
    samples.extend(std::iter::repeat_n(0x7FFu16, width * 8));
    let quant = flat_quant_table();
    let encoded = encode(width, height, 12, 0, &samples, &quant);
    let spec = dct_image_spec(height as u16, width as u16, 16, 12, 1, 1);
    let decoded = parse_stream(&spec, TS_JPEG_EXTENDED, &encoded.stream).expect("signed DCT");
    let mut expected = vec![-2048i32; width * 8];
    expected.extend(std::iter::repeat_n(2047i32, width * 8));
    assert_eq!(decoded, expected);
}

fn stream_error(label: &str, spec: &ImageSpec, ts_uid: &str, stream: &[u8]) -> Error {
    let file = jpeg_dicom_file(spec, ts_uid, &[], &[stream.to_vec()]);
    match std::panic::catch_unwind(|| parse_dicom(&file)) {
        Ok(Err(err)) => err,
        Ok(Ok(_)) => panic!("{label}: malformed DCT JPEG was accepted"),
        Err(_) => panic!("{label}: parser panicked"),
    }
}

fn sof_payload(width: usize, height: usize, precision: u8, components: &[(u8, u8)]) -> Vec<u8> {
    let mut payload = vec![precision];
    payload.extend_from_slice(&(height as u16).to_be_bytes());
    payload.extend_from_slice(&(width as u16).to_be_bytes());
    payload.push(components.len() as u8);
    for &(id, sampling) in components {
        payload.extend_from_slice(&[id, sampling, 0]);
    }
    payload
}

fn simple_dct_stream(
    sof_marker: u8,
    sof: &[u8],
    dqt: Option<Vec<u8>>,
    dht: Option<Vec<u8>>,
    sos: &[u8],
    entropy: &[u8],
) -> Vec<u8> {
    let mut stream = vec![0xFF, 0xD8];
    stream.extend_from_slice(&jpeg_segment(sof_marker, sof));
    if let Some(dqt) = dqt {
        stream.extend_from_slice(&dqt);
    }
    if let Some(dht) = dht {
        stream.extend_from_slice(&dht);
    }
    stream.extend_from_slice(&jpeg_segment(0xDA, sos));
    stream.extend_from_slice(entropy);
    stream.extend_from_slice(&[0xFF, 0xD9]);
    stream
}

fn minimal_dqt() -> Vec<u8> {
    let mut payload = vec![0u8];
    payload.extend_from_slice(&[1u8; 64]);
    jpeg_segment(0xDB, &payload)
}

fn minimal_dht() -> Vec<u8> {
    let mut out = Vec::new();
    let mut dc_counts = [0u8; 16];
    dc_counts[3] = 12;
    out.extend_from_slice(&dht_segment(
        &dc_counts,
        &(0u8..12).collect::<Vec<_>>(),
        0,
        0,
    ));
    let mut ac_symbols = vec![0x00u8, 0xF0u8];
    for run in 0..16u8 {
        for size in 1..=10u8 {
            ac_symbols.push((run << 4) | size);
        }
    }
    let mut ac_counts = [0u8; 16];
    ac_counts[7] = ac_symbols.len() as u8;
    out.extend_from_slice(&dht_segment(&ac_counts, &ac_symbols, 1, 0));
    out
}

#[test]
fn dct_rejects_colour_progressive_arithmetic_and_syntax_mismatches() {
    let spec = dct_image_spec(8, 8, 8, 8, 0, 1);
    let dqt = Some(minimal_dqt());
    let dht = Some(minimal_dht());
    let sos = [1u8, 1, 0, 0, 63, 0];

    // A colour stream in an image that says it is grey.
    let color_sof = sof_payload(8, 8, 8, &[(1, 0x11), (2, 0x11), (3, 0x11)]);
    let color = simple_dct_stream(0xC0, &color_sof, dqt.clone(), dht.clone(), &sos, &[0x00]);
    let err = stream_error("multi-component", &spec, TS_JPEG_BASELINE, &color);
    assert!(matches!(err, Error::Unsupported(_)), "{err:?}");
    let message = err.to_string().to_lowercase();
    assert!(message.contains("color") || message.contains("component"));
    assert!(message.contains("not supported"));

    // Progressive SOF2, arithmetic SOF9, lossless SOF3 under DCT syntax.
    for marker in [0xC2u8, 0xC9, 0xC3, 0xC5] {
        let stream = simple_dct_stream(
            marker,
            &sof_payload(8, 8, 8, &[(1, 0x11)]),
            dqt.clone(),
            dht.clone(),
            &sos,
            &[0x00],
        );
        let err = stream_error("unsupported process", &spec, TS_JPEG_BASELINE, &stream);
        assert!(
            matches!(err, Error::Unsupported(_) | Error::Parse(_)),
            "marker {marker:02X}: {err:?}"
        );
    }

    // Baseline syntax cannot carry 12-bit data; extended requires SOF1.
    let sof12 = sof_payload(8, 8, 12, &[(1, 0x11)]);
    let baseline12 = simple_dct_stream(0xC0, &sof12, dqt.clone(), dht.clone(), &sos, &[0x00]);
    let err = stream_error("baseline 12-bit", &spec, TS_JPEG_BASELINE, &baseline12);
    assert!(matches!(err, Error::Unsupported(_) | Error::Parse(_)));
    let ext_spec = dct_image_spec(8, 8, 16, 12, 0, 1);
    let ext_sof0 = simple_dct_stream(0xC0, &sof12, dqt.clone(), dht.clone(), &sos, &[0x00]);
    let err = stream_error("extended SOF0", &ext_spec, TS_JPEG_EXTENDED, &ext_sof0);
    assert!(matches!(err, Error::Unsupported(_) | Error::Parse(_)));

    // DICOM SamplesPerPixel=3 (colour) is rejected by common validation.
    let mut color_dicom = dct_image_spec(8, 8, 8, 8, 0, 1);
    color_dicom.samples_per_pixel = 3;
    let encoded = encode(8, 8, 8, 0, &[7u16; 64], &flat_quant_table());
    let file = jpeg_dicom_file(&color_dicom, TS_JPEG_BASELINE, &[], &[encoded.stream]);
    let err = parse_dicom(&file).expect_err("color DICOM");
    assert!(matches!(err, Error::Unsupported(_)));
}

/// The sampling of the only component has nothing to be compared with, and
/// some encoders write 2x2.
#[test]
fn dct_sampling_of_a_single_component_means_nothing() {
    let samples = patterned(20, 18, 8, 3);
    let encoded = encode(20, 18, 8, 0, &samples, &flat_quant_table());
    let spec = dct_image_spec(18, 20, 8, 8, 0, 1);
    let decode = |stream: Vec<u8>| {
        let file = jpeg_dicom_file(&spec, TS_JPEG_BASELINE, &[], &[stream]);
        parse_dicom(&file).expect("it opens").frames[0]
            .samples
            .clone()
    };
    let mut sampled = encoded.stream.clone();
    let frame = sampled
        .windows(2)
        .position(|pair| pair == [0xFF, 0xC0])
        .expect("frame header");
    assert_eq!(sampled[frame + 11], 0x11);
    sampled[frame + 11] = 0x22;
    assert_eq!(decode(sampled), decode(encoded.stream));
}

#[test]
fn dct_truncation_and_hostile_headers_never_panic() {
    let width = 10usize;
    let height = 7usize;
    let samples = patterned(width, height, 8, 3);
    let encoded = encode(width, height, 8, 2, &samples, &flat_quant_table());
    let spec = dct_image_spec(height as u16, width as u16, 8, 8, 0, 1);
    for cut in 0..encoded.stream.len() {
        let prefix = &encoded.stream[..cut];
        assert!(
            std::panic::catch_unwind(|| {
                let file = jpeg_dicom_file(&spec, TS_JPEG_BASELINE, &[], &[prefix.to_vec()]);
                parse_dicom(&file)
            })
            .is_ok(),
            "truncated stream at {cut}: panicked"
        );
        let err = stream_error(
            &format!("truncated at {cut}"),
            &spec,
            TS_JPEG_BASELINE,
            prefix,
        );
        assert!(matches!(err, Error::Parse(_)), "cut {cut}: {err:?}");
    }

    let sos = [1u8, 1, 0, 0, 63, 0];
    let dqt = minimal_dqt();
    let dht = minimal_dht();
    let sof = sof_payload(8, 8, 8, &[(1, 0x11)]);

    // Missing DQT, DHT, and SOS tables.
    for (label, dqt_opt, dht_opt) in [
        ("missing dqt", None, Some(dht.clone())),
        ("missing dht", Some(dqt.clone()), None),
    ] {
        let stream = simple_dct_stream(0xC0, &sof, dqt_opt, dht_opt, &sos, &[0x00]);
        let err = stream_error(label, &spec, TS_JPEG_BASELINE, &stream);
        assert!(matches!(err, Error::Parse(_)), "{label}: {err:?}");
    }

    // Bad DQT: zero quantizer, bad precision, truncated payload.
    let mut zero_dqt = vec![0u8];
    zero_dqt.extend_from_slice(&[0u8; 64]);
    let stream = simple_dct_stream(
        0xC0,
        &sof,
        Some(jpeg_segment(0xDB, &zero_dqt)),
        Some(dht.clone()),
        &sos,
        &[0x00],
    );
    assert!(matches!(
        stream_error("zero quant", &spec, TS_JPEG_BASELINE, &stream),
        Error::Parse(_)
    ));
    let bad_precision_dqt = vec![0x20u8; 1];
    let stream = simple_dct_stream(
        0xC0,
        &sof,
        Some(jpeg_segment(0xDB, &bad_precision_dqt)),
        Some(dht.clone()),
        &sos,
        &[0x00],
    );
    assert!(matches!(
        stream_error("bad dqt precision", &spec, TS_JPEG_BASELINE, &stream),
        Error::Parse(_)
    ));

    // Oversubscribed DHT.
    let mut counts = [0u8; 16];
    counts[0] = 3;
    let bad_dht = dht_segment(&counts, &[0, 1, 2], 0, 0);
    let stream = simple_dct_stream(0xC0, &sof, Some(dqt.clone()), Some(bad_dht), &sos, &[0x00]);
    assert!(matches!(
        stream_error("oversubscribed dht", &spec, TS_JPEG_BASELINE, &stream),
        Error::Parse(_)
    ));

    // DICOM dimensions disagreeing with SOF.
    let wrong_spec = dct_image_spec(9, 8, 8, 8, 0, 1);
    let stream = simple_dct_stream(
        0xC0,
        &sof,
        Some(dqt.clone()),
        Some(dht.clone()),
        &sos,
        &[0x00],
    );
    let err = stream_error("dimension mismatch", &wrong_spec, TS_JPEG_BASELINE, &stream);
    assert!(err.to_string().to_lowercase().contains("dimension"));

    // Invalid SOS table selectors and spectral selection.
    let bad_sos = [1u8, 1, 0x50, 0, 63, 0];
    let stream = simple_dct_stream(0xC0, &sof, Some(dqt), Some(dht), &bad_sos, &[0x00]);
    assert!(matches!(
        stream_error("bad sos table", &spec, TS_JPEG_BASELINE, &stream),
        Error::Parse(_)
    ));

    // Defined-length pixel data under a compressed transfer syntax is rejected.
    let mut defined_spec = dct_image_spec(2, 2, 8, 8, 0, 1);
    defined_spec.samples = vec![0; 4];
    let mut defined = file_meta(TS_JPEG_BASELINE);
    defined.extend_from_slice(&image_dataset_bytes(&defined_spec));
    let err = parse_dicom(&defined).expect_err("defined pixel data under JPEG");
    assert!(matches!(err, Error::Parse(_) | Error::Unsupported(_)));
}
