mod common;

use common::jpeg::*;
use common::*;
use trasluz::dicom::parse_dicom;
use trasluz::error::Error;

fn jpeg_image_spec(
    rows: u16,
    cols: u16,
    bits_allocated: u16,
    bits_stored: u16,
    pixel_representation: u16,
    frames: usize,
) -> ImageSpec {
    let mut spec = ImageSpec::new("1.2.3.200", rows, cols, Vec::new());
    spec.modality = "CT".to_string();
    spec.bits_allocated = bits_allocated;
    spec.bits_stored = Some(bits_stored);
    spec.high_bit = Some(bits_stored - 1);
    spec.pixel_representation = pixel_representation;
    if frames > 1 {
        spec.number_of_frames = Some(frames as u32);
    }
    spec.syntax = TestSyntax::Explicit;
    spec
}

fn jpeg_dicom(
    spec: &ImageSpec,
    transfer_syntax_uid: &str,
    bot: &[u32],
    fragments: &[Vec<u8>],
) -> Vec<u8> {
    let mut bytes = file_meta(transfer_syntax_uid);
    bytes.extend_from_slice(&metadata_dataset_bytes(spec));
    bytes.extend_from_slice(&encapsulated_pixel_data(bot, fragments));
    bytes
}

fn parse_single_stream(spec: &ImageSpec, ts_uid: &str, stream: Vec<u8>) -> Result<Vec<i32>, Error> {
    let file = jpeg_dicom(spec, ts_uid, &[], &[stream]);
    let image = parse_dicom(&file)?;
    Ok(image.frames[0].samples.clone())
}

fn patterned_samples(width: usize, height: usize, precision: u8, seed: u32) -> Vec<u16> {
    let modulus = 1u32 << precision;
    let mut samples = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let value = (x as u32 * 53
                + y as u32 * 97
                + seed * 29
                + (x * y) as u32 * 13
                + (x as u32).pow(2) * 7)
                % modulus;
            samples.push(value as u16);
        }
    }
    samples
}

fn unsigned_expected(samples: &[u16]) -> Vec<i32> {
    samples.iter().map(|&sample| i32::from(sample)).collect()
}

fn signed_expected(samples: &[u16], bits_stored: u16) -> Vec<i32> {
    let sign_bit = 1u16 << (bits_stored - 1);
    samples
        .iter()
        .map(|&sample| {
            if sample & sign_bit != 0 {
                i32::from(sample) - (1i32 << bits_stored)
            } else {
                i32::from(sample)
            }
        })
        .collect()
}

fn split_stream(stream: &[u8], cuts: &[usize]) -> Vec<Vec<u8>> {
    let mut pieces = Vec::new();
    let mut start = 0usize;
    for &cut in cuts {
        assert!(cut > start && cut < stream.len(), "invalid test split cut");
        pieces.push(stream[start..cut].to_vec());
        start = cut;
    }
    pieces.push(stream[start..].to_vec());
    pieces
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

fn find_marker(stream: &[u8], marker: u8) -> usize {
    stream
        .windows(2)
        .position(|pair| pair == [0xFF, marker])
        .unwrap_or_else(|| panic!("marker FF {marker:02X} not found"))
}

fn raw_jpeg_stream(
    sof_payload: &[u8],
    dht: Option<Vec<u8>>,
    sos_payload: &[u8],
    entropy: &[u8],
) -> Vec<u8> {
    let mut stream = vec![0xFF, 0xD8];
    stream.extend_from_slice(&jpeg_segment(0xC3, sof_payload));
    if let Some(dht) = dht {
        stream.extend_from_slice(&dht);
    }
    stream.extend_from_slice(&jpeg_segment(0xDA, sos_payload));
    stream.extend_from_slice(entropy);
    stream.push(0xFF);
    stream.push(0xD9);
    stream
}

#[test]
fn lossless_predictors_1_to_7_decode_for_both_transfer_syntaxes() {
    let width = 7usize;
    let height = 5usize;
    let precision = 12u8;
    for predictor in 1..=7u8 {
        let samples = patterned_samples(width, height, precision, u32::from(predictor));
        let stream = encode_lossless_jpeg(&LosslessJpegSpec {
            width,
            height,
            precision,
            predictor,
            point_transform: 0,
            restart_interval: 0,
            samples: &samples,
        });
        for ts_uid in [TS_JPEG_LOSSLESS_P14, TS_JPEG_LOSSLESS_SV1] {
            let spec = jpeg_image_spec(height as u16, width as u16, 16, u16::from(precision), 0, 1);
            let file = jpeg_dicom(&spec, ts_uid, &[], std::slice::from_ref(&stream));
            let image = parse_dicom(&file)
                .unwrap_or_else(|err| panic!("predictor {predictor} ts {ts_uid}: {err}"));
            assert_eq!(image.transfer_syntax.uid(), ts_uid);
            assert_eq!(image.frames.len(), 1);
            assert_eq!(image.frames[0].samples, unsigned_expected(&samples));
        }
    }
}

#[test]
fn lossless_precisions_2_through_16_decode() {
    for precision in 2..=16u8 {
        let width = 5usize;
        let height = 3usize;
        let predictor = ((precision - 2) % 7) + 1;
        let samples = patterned_samples(width, height, precision, u32::from(precision));
        let stream = encode_lossless_jpeg(&LosslessJpegSpec {
            width,
            height,
            precision,
            predictor,
            point_transform: 0,
            restart_interval: 0,
            samples: &samples,
        });
        let bits_allocated = if precision <= 8 { 8 } else { 16 };
        let spec = jpeg_image_spec(
            height as u16,
            width as u16,
            bits_allocated,
            u16::from(precision),
            0,
            1,
        );
        let decoded = parse_single_stream(&spec, TS_JPEG_LOSSLESS_P14, stream)
            .unwrap_or_else(|err| panic!("precision {precision}: {err}"));
        assert_eq!(
            decoded,
            unsigned_expected(&samples),
            "precision {precision}"
        );
    }
}

#[test]
fn lossless_point_transform_and_signed_storage() {
    let width = 5usize;
    let height = 3usize;
    let samples: Vec<u16> = patterned_samples(width, height, 12, 9)
        .into_iter()
        .map(|value| value & !3)
        .collect();
    let stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width,
        height,
        precision: 12,
        predictor: 6,
        point_transform: 2,
        restart_interval: 0,
        samples: &samples,
    });
    let spec = jpeg_image_spec(height as u16, width as u16, 16, 12, 0, 1);
    let decoded =
        parse_single_stream(&spec, TS_JPEG_LOSSLESS_P14, stream).expect("point transform");
    assert_eq!(decoded, unsigned_expected(&samples));

    let signed_samples: Vec<u16> = vec![2048, 4095, 0, 1, 2047, 100, 3000, 9];
    let stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width: 4,
        height: 2,
        precision: 12,
        predictor: 7,
        point_transform: 0,
        restart_interval: 0,
        samples: &signed_samples,
    });
    let spec = jpeg_image_spec(2, 4, 16, 12, 1, 1);
    let decoded = parse_single_stream(&spec, TS_JPEG_LOSSLESS_SV1, stream).expect("signed 12-bit");
    assert_eq!(decoded, signed_expected(&signed_samples, 12));

    let signed16: Vec<u16> = vec![0, 32768, 65535, 32767, 1, 65500, 40000, 12345];
    let stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width: 4,
        height: 2,
        precision: 16,
        predictor: 4,
        point_transform: 0,
        restart_interval: 0,
        samples: &signed16,
    });
    let spec = jpeg_image_spec(2, 4, 16, 16, 1, 1);
    let decoded = parse_single_stream(&spec, TS_JPEG_LOSSLESS_P14, stream).expect("signed 16-bit");
    assert_eq!(decoded, signed_expected(&signed16, 16));

    // Real-world quirk: a 16-bit-precision lossless codestream carrying
    // 12-bit signed DICOM samples sign-extended into 16 bits.
    let wide_precision: Vec<u16> = vec![0xFC00, 0xFFFF, 0x0000, 0x07FF, 0xFC00, 0x0400];
    let stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width: 3,
        height: 2,
        precision: 16,
        predictor: 2,
        point_transform: 0,
        restart_interval: 0,
        samples: &wide_precision,
    });
    let spec = jpeg_image_spec(2, 3, 16, 12, 1, 1);
    let decoded =
        parse_single_stream(&spec, TS_JPEG_LOSSLESS_P14, stream).expect("P16 / BitsStored12");
    assert_eq!(decoded, vec![-1024, -1, 0, 2047, -1024, 1024]);
}

#[test]
fn lossless_precision_above_bits_stored_is_refused_or_preserves_values() {
    let samples: Vec<u16> = vec![0x0ABC, 0x0FFF, 0x0100, 0x0800, 0x0011, 0x0FED];
    let stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width: 3,
        height: 2,
        precision: 12,
        predictor: 1,
        point_transform: 0,
        restart_interval: 0,
        samples: &samples,
    });
    let spec = jpeg_image_spec(2, 3, 16, 8, 0, 1);
    match parse_single_stream(&spec, TS_JPEG_LOSSLESS_P14, stream) {
        Ok(decoded) => {
            let expected: Vec<i32> = samples.iter().map(|&v| i32::from(v)).collect();
            assert_eq!(
                decoded, expected,
                "precision 12 codestream samples must not be silently masked to BitsStored 8"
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
fn lossless_category_16_difference_and_ff00_stuffing() {
    // First pixel = 0 with initial predictor 32768 gives a category-16
    // difference (-32768 modulo 2^16), carried with no extra bits.
    let stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width: 1,
        height: 1,
        precision: 16,
        predictor: 1,
        point_transform: 0,
        restart_interval: 0,
        samples: &[0],
    });
    let spec = jpeg_image_spec(1, 1, 16, 16, 0, 1);
    let decoded = parse_single_stream(&spec, TS_JPEG_LOSSLESS_P14, stream).expect("category 16");
    assert_eq!(decoded, vec![0]);

    // First pixel = 65535 produces a 15-bit extra value of all 1s, which
    // forces 0xFF bytes in the entropy stream and therefore 0xFF00 stuffing.
    let stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width: 2,
        height: 1,
        precision: 16,
        predictor: 1,
        point_transform: 0,
        restart_interval: 0,
        samples: &[65535, 0],
    });
    let sos = find_marker(&stream, 0xDA);
    assert!(
        stream[sos..].windows(2).any(|pair| pair == [0xFF, 0x00]),
        "test fixture must exercise 0xFF00 stuffing"
    );
    let spec = jpeg_image_spec(1, 2, 16, 16, 0, 1);
    let decoded = parse_single_stream(&spec, TS_JPEG_LOSSLESS_P14, stream).expect("stuffed data");
    assert_eq!(decoded, vec![65535, 0]);
}

#[test]
fn lossless_restart_markers_reset_predictors_and_cycle() {
    for (predictor, width, height, restart_interval) in
        [(7u8, 3usize, 20usize, 3usize), (4, 4, 9, 8), (6, 5, 7, 10)]
    {
        let samples = patterned_samples(width, height, 12, u32::from(predictor));
        let stream = encode_lossless_jpeg(&LosslessJpegSpec {
            width,
            height,
            precision: 12,
            predictor,
            point_transform: 0,
            restart_interval,
            samples: &samples,
        });
        // The 1-row interval case must cycle through RST0..RST7 and back.
        if restart_interval == width && height > 10 {
            assert!(stream.windows(2).any(|pair| pair == [0xFF, 0xD0]));
            assert!(stream.windows(2).any(|pair| pair == [0xFF, 0xD7]));
        }
        let spec = jpeg_image_spec(height as u16, width as u16, 16, 12, 0, 1);
        let decoded = parse_single_stream(&spec, TS_JPEG_LOSSLESS_P14, stream)
            .unwrap_or_else(|err| panic!("predictor {predictor} restart: {err}"));
        assert_eq!(decoded, unsigned_expected(&samples));
    }
}

#[test]
fn lossless_frames_split_across_fragments_with_and_without_bot() {
    let width = 4usize;
    let height = 3usize;
    let precision = 8u8;
    let samples0 = patterned_samples(width, height, precision, 1);
    let samples1 = patterned_samples(width, height, precision, 2);
    let stream0 = encode_lossless_jpeg(&LosslessJpegSpec {
        width,
        height,
        precision,
        predictor: 5,
        point_transform: 0,
        restart_interval: 0,
        samples: &samples0,
    });
    let stream1 = encode_lossless_jpeg(&LosslessJpegSpec {
        width,
        height,
        precision,
        predictor: 7,
        point_transform: 0,
        restart_interval: 0,
        samples: &samples1,
    });
    let frames = vec![
        split_stream(&stream0, &[stream0.len() / 4, stream0.len() / 2]),
        split_stream(&stream1, &[stream1.len() / 3, 2 * stream1.len() / 3]),
    ];
    let bot = bot_offsets_for_frames(&frames);
    let fragments: Vec<Vec<u8>> = frames.iter().flatten().cloned().collect();
    let spec = jpeg_image_spec(height as u16, width as u16, 8, 8, 0, 2);

    let with_bot = parse_dicom(&jpeg_dicom(&spec, TS_JPEG_LOSSLESS_P14, &bot, &fragments))
        .expect("multi-frame JPEG with BOT");
    assert_eq!(with_bot.frames.len(), 2);
    assert_eq!(with_bot.frames[0].samples, unsigned_expected(&samples0));
    assert_eq!(with_bot.frames[1].samples, unsigned_expected(&samples1));

    let without_bot = parse_dicom(&jpeg_dicom(&spec, TS_JPEG_LOSSLESS_SV1, &[], &fragments))
        .expect("multi-frame JPEG without BOT");
    assert_eq!(without_bot.frames.len(), 2);
    assert_eq!(without_bot.frames[0].samples, unsigned_expected(&samples0));
    assert_eq!(without_bot.frames[1].samples, unsigned_expected(&samples1));

    // Single frame split over fragments, no BOT, with a trailing pad byte.
    let mut single_fragments = split_stream(&stream0, &[stream0.len() / 3, 2 * stream0.len() / 3]);
    single_fragments.last_mut().unwrap().push(0);
    let single_spec = jpeg_image_spec(height as u16, width as u16, 8, 8, 0, 1);
    let image = parse_dicom(&jpeg_dicom(
        &single_spec,
        TS_JPEG_LOSSLESS_P14,
        &[],
        &single_fragments,
    ))
    .expect("single frame fragmented");
    assert_eq!(image.frames[0].samples, unsigned_expected(&samples0));
}

#[test]
fn lossless_color_and_multicomponent_streams_are_rejected_clearly() {
    // JPEG frame says 3 components while DICOM says one sample per pixel.
    let sof3 = sof3_payload(2, 2, 8, &[(1, 0x11), (2, 0x11), (3, 0x11)]);
    let mut stream = vec![0xFF, 0xD8];
    stream.extend_from_slice(&jpeg_segment(0xC3, &sof3));
    stream.extend_from_slice(&jpeg_segment(0xDA, &sos_payload(1, 0, 1, 0)));
    stream.extend_from_slice(&[0xFF, 0xD9]);
    let spec = jpeg_image_spec(2, 2, 8, 8, 0, 1);
    let err = parse_dicom(&jpeg_dicom(&spec, TS_JPEG_LOSSLESS_P14, &[], &[stream]))
        .expect_err("multi-component JPEG must be rejected");
    assert!(matches!(err, Error::Unsupported(_)), "error: {err:?}");
    let message = err.to_string().to_lowercase();
    assert!(
        (message.contains("multi-component")
            || message.contains("color")
            || message.contains("colour"))
            && message.contains("not supported"),
        "message: {message}"
    );

    // DICOM header itself identifies colour/multi-sample pixels.
    let mut color_spec = jpeg_image_spec(2, 2, 8, 8, 0, 1);
    color_spec.samples_per_pixel = 3;
    let samples = vec![0u16, 1, 2, 3];
    let stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width: 2,
        height: 2,
        precision: 8,
        predictor: 1,
        point_transform: 0,
        restart_interval: 0,
        samples: &samples,
    });
    let err = parse_dicom(&jpeg_dicom(
        &color_spec,
        TS_JPEG_LOSSLESS_P14,
        &[],
        &[stream],
    ))
    .expect_err("color DICOM must be rejected");
    assert!(matches!(err, Error::Unsupported(_)));
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("samplesperpixel") || message.contains("color"),
        "message: {message}"
    );
}

fn jpeg_error(label: &str, spec: &ImageSpec, stream: &[u8]) -> Error {
    let file = jpeg_dicom(spec, TS_JPEG_LOSSLESS_P14, &[], &[stream.to_vec()]);
    match std::panic::catch_unwind(|| parse_dicom(&file)) {
        Ok(Err(err)) => err,
        Ok(Ok(_)) => panic!("{label}: malformed JPEG was accepted"),
        Err(_) => panic!("{label}: parser panicked"),
    }
}

#[test]
fn lossless_bad_huffman_tables_are_errors() {
    let spec = jpeg_image_spec(1, 1, 16, 16, 0, 1);
    let sof = sof3_payload(1, 1, 16, &[(1, 0x11)]);
    let sos = sos_payload(1, 0, 1, 0);

    // Oversubscribed: 3 codes of length 1 exceed the 2 available codes.
    let mut counts = [0u8; 16];
    counts[0] = 3;
    let dht = dht_segment(&counts, &[0, 1, 2], 0, 0);
    let stream = raw_jpeg_stream(&sof, Some(dht), &sos, &[0x00]);
    let err = jpeg_error("oversubscribed Huffman table", &spec, &stream);
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("huffman") || message.contains("oversubscribed"),
        "message: {message}"
    );

    // Declared symbol counts need more bytes than the DHT segment contains.
    let mut counts = [0u8; 16];
    counts[4] = 16;
    counts[5] = 1;
    let dht = dht_segment(&counts, &[0, 1, 2, 3, 4], 0, 0);
    let stream = raw_jpeg_stream(&sof, Some(dht), &sos, &[0x00]);
    assert!(matches!(
        jpeg_error("truncated DHT symbols", &spec, &stream),
        Error::Parse(_)
    ));

    // No Huffman table defined before SOS.
    let stream = raw_jpeg_stream(&sof, None, &sos, &[0x00]);
    let message = jpeg_error("missing Huffman table", &spec, &stream)
        .to_string()
        .to_lowercase();
    assert!(
        message.contains("huffman") || message.contains("table"),
        "message: {message}"
    );

    // DC table symbol above the lossless category range 0..=16.
    let mut counts = [0u8; 16];
    counts[4] = 1;
    let dht = dht_segment(&counts, &[17], 0, 0);
    let stream = raw_jpeg_stream(&sof, Some(dht), &sos, &[0x00]);
    let message = jpeg_error("bad DC symbol", &spec, &stream)
        .to_string()
        .to_lowercase();
    assert!(
        message.contains("huffman") || message.contains("symbol"),
        "message: {message}"
    );

    // Entropy bits do not match any Huffman code in the table.
    let mut counts = [0u8; 16];
    counts[0] = 1;
    let dht = dht_segment(&counts, &[0], 0, 0);
    let stream = raw_jpeg_stream(&sof, Some(dht), &sos, &[0xFF, 0x00, 0xFF, 0x00]);
    assert!(matches!(
        jpeg_error("invalid Huffman code", &spec, &stream),
        Error::Parse(_)
    ));
}

#[test]
fn lossless_truncated_scans_and_damage_are_errors_without_panics() {
    let width = 4usize;
    let height = 3usize;
    let samples = patterned_samples(width, height, 12, 4);
    let stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width,
        height,
        precision: 12,
        predictor: 7,
        point_transform: 0,
        restart_interval: 0,
        samples: &samples,
    });
    let spec = jpeg_image_spec(height as u16, width as u16, 16, 12, 0, 1);
    for cut in 0..stream.len() {
        let prefix = &stream[..cut];
        let label = format!("truncated stream at {cut}");
        assert!(
            std::panic::catch_unwind(|| {
                let file = jpeg_dicom(&spec, TS_JPEG_LOSSLESS_P14, &[], &[prefix.to_vec()]);
                parse_dicom(&file)
            })
            .is_ok(),
            "{label}: panicked"
        );
        let err = jpeg_error(&label, &spec, prefix);
        assert!(matches!(err, Error::Parse(_)), "{label}: {err:?}");
    }
}

#[test]
fn lossless_header_and_scan_validation_errors() {
    let spec = jpeg_image_spec(2, 3, 16, 12, 0, 1);
    let sof = sof3_payload(3, 2, 12, &[(1, 0x11)]);
    let (counts, symbols) = {
        let mut counts = [0u8; 16];
        counts[4] = 16;
        counts[5] = 1;
        (counts, (0u8..=16).collect::<Vec<_>>())
    };
    let dht = dht_segment(&counts, &symbols, 0, 0);
    let sos = sos_payload(1, 0, 1, 0);

    // Dimension mismatch between JPEG frame header and DICOM Rows/Columns.
    let bad_sof = sof3_payload(4, 2, 12, &[(1, 0x11)]);
    let stream = raw_jpeg_stream(&bad_sof, Some(dht.clone()), &sos, &[0x00]);
    let err = jpeg_error("width mismatch", &spec, &stream);
    assert!(matches!(err, Error::Parse(_)));
    assert!(
        err.to_string().to_lowercase().contains("dimension"),
        "message: {err}"
    );
    let bad_sof = sof3_payload(3, 1, 12, &[(1, 0x11)]);
    let stream = raw_jpeg_stream(&bad_sof, Some(dht.clone()), &sos, &[0x00]);
    let err = jpeg_error("height mismatch", &spec, &stream);
    assert!(matches!(err, Error::Parse(_)));
    assert!(
        err.to_string().to_lowercase().contains("dimension"),
        "message: {err}"
    );

    // Baseline DCT SOF0 is not lossless SOF3.
    let mut baseline = vec![0xFF, 0xD8];
    baseline.extend_from_slice(&jpeg_segment(0xC0, &sof));
    baseline.extend_from_slice(&dht);
    baseline.extend_from_slice(&jpeg_segment(0xDA, &sos));
    baseline.extend_from_slice(&[0xFF, 0xD9]);
    let err = jpeg_error("baseline SOF0", &spec, &baseline);
    assert!(matches!(err, Error::Unsupported(_) | Error::Parse(_)));
    assert!(
        err.to_string().to_lowercase().contains("sof3")
            || err.to_string().to_lowercase().contains("lossless"),
        "message: {err}"
    );

    // Predictor selection values outside 1..=7.
    for predictor in [0u8, 8] {
        let stream = raw_jpeg_stream(
            &sof,
            Some(dht.clone()),
            &sos_payload(1, 0, predictor, 0),
            &[0x00],
        );
        let err = jpeg_error("bad predictor", &spec, &stream);
        assert!(matches!(err, Error::Parse(_)));
        assert!(
            err.to_string().to_lowercase().contains("predictor"),
            "message: {err}"
        );
    }

    // Point transform must be smaller than precision.
    let spec8 = jpeg_image_spec(2, 3, 8, 8, 0, 1);
    let sof8 = sof3_payload(3, 2, 8, &[(1, 0x11)]);
    let stream = raw_jpeg_stream(&sof8, Some(dht.clone()), &sos_payload(1, 0, 1, 8), &[0x00]);
    let err = jpeg_error("bad point transform", &spec8, &stream);
    assert!(matches!(err, Error::Parse(_)));
    assert!(
        err.to_string().to_lowercase().contains("point transform"),
        "message: {err}"
    );

    // Precision outside 2..=16.
    for precision in [1u8, 17u8] {
        let bad_precision = sof3_payload(3, 2, precision, &[(1, 0x11)]);
        let stream = raw_jpeg_stream(&bad_precision, Some(dht.clone()), &sos, &[0x00]);
        assert!(
            jpeg_error("bad precision", &spec, &stream)
                .to_string()
                .contains("precision")
        );
    }

    // Component sampling other than 1x1.
    let bad_sampling = sof3_payload(3, 2, 12, &[(1, 0x21)]);
    let stream = raw_jpeg_stream(&bad_sampling, Some(dht.clone()), &sos, &[0x00]);
    assert!(
        jpeg_error("subsampled component", &spec, &stream)
            .to_string()
            .to_lowercase()
            .contains("sampling")
    );

    // Malformed marker segment length (< 2) and truncated marker segment.
    let mut bad_len = vec![0xFF, 0xD8, 0xFF, 0xC3, 0x00, 0x01];
    bad_len.extend_from_slice(&[0xFF, 0xD9]);
    assert!(matches!(
        jpeg_error("marker length below 2", &spec, &bad_len),
        Error::Parse(_)
    ));
    let mut truncated_segment = vec![0xFF, 0xD8, 0xFF, 0xC3, 0x00, 0x20, 0x0C];
    truncated_segment.extend_from_slice(&[0xFF, 0xD9]);
    assert!(matches!(
        jpeg_error("truncated segment", &spec, &truncated_segment),
        Error::Parse(_)
    ));
}

#[test]
fn lossless_restart_and_bot_malformations_are_errors() {
    // Restart interval that is not a multiple of width.
    let width = 3usize;
    let height = 2usize;
    let samples = patterned_samples(width, height, 12, 3);
    let valid = encode_lossless_jpeg(&LosslessJpegSpec {
        width,
        height,
        precision: 12,
        predictor: 5,
        point_transform: 0,
        restart_interval: 3,
        samples: &samples,
    });
    let spec = jpeg_image_spec(height as u16, width as u16, 16, 12, 0, 1);
    let sos = find_marker(&valid, 0xDA);
    let mut partial_interval = valid[..sos].to_vec();
    partial_interval.extend_from_slice(&jpeg_segment(0xDD, &2u16.to_be_bytes()));
    partial_interval.extend_from_slice(&valid[sos..]);
    let err = jpeg_error("partial-row restart interval", &spec, &partial_interval);
    assert!(
        err.to_string().to_lowercase().contains("restart"),
        "message: {err}"
    );

    // Wrong restart marker number and missing restart marker.
    let rst = find_marker(&valid, 0xD0);
    let mut wrong_rst = valid.clone();
    wrong_rst[rst + 1] = 0xD1;
    assert!(
        jpeg_error("wrong restart marker", &spec, &wrong_rst)
            .to_string()
            .to_lowercase()
            .contains("restart")
    );
    let mut missing_rst = valid.clone();
    missing_rst.drain(rst..rst + 2);
    assert!(matches!(
        jpeg_error("missing restart marker", &spec, &missing_rst),
        Error::Parse(_)
    ));

    // BOT malformed for two-frame DICOM: wrong entry count / wrong offset.
    let stream = encode_lossless_jpeg(&LosslessJpegSpec {
        width: 2,
        height: 2,
        precision: 8,
        predictor: 1,
        point_transform: 0,
        restart_interval: 0,
        samples: &[1, 2, 3, 4],
    });
    let frame_spec = jpeg_image_spec(2, 2, 8, 8, 0, 2);
    let fragments = vec![stream.clone(), stream];
    for bot in [vec![0u32], vec![0u32, 9999]] {
        let file = jpeg_dicom(&frame_spec, TS_JPEG_LOSSLESS_P14, &bot, &fragments);
        let result = std::panic::catch_unwind(|| parse_dicom(&file));
        assert!(matches!(result, Ok(Err(_))), "BOT {bot:?} must fail");
    }
}
