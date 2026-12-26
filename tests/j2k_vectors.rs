mod common;

use common::j2k::*;
use common::*;
use trasluz::dicom::parse_dicom;

struct Vector {
    name: &'static str,
    rows: u16,
    cols: u16,
    bits_allocated: u16,
    bits_stored: u16,
    signed: bool,
    samples_per_pixel: u16,
    photometric: Option<&'static str>,
    syntax: &'static str,
    tolerance: i32,
}

fn fixture(name: &str) -> (Vec<u8>, Vec<u8>) {
    let j2k_path = format!("tests/fixtures/j2k/{name}");
    let raw_path = j2k_path
        .rsplit_once('.')
        .map(|(stem, _)| format!("{stem}.raw"))
        .expect("extension");
    (
        std::fs::read(&j2k_path).expect("read fixture codestream"),
        std::fs::read(&raw_path).expect("read fixture raw samples"),
    )
}

fn raw_samples(raw: &[u8], bits_allocated: u16, signed: bool) -> Vec<i32> {
    if bits_allocated == 8 {
        raw.iter()
            .map(|&value| {
                if signed {
                    i32::from(value as i8)
                } else {
                    i32::from(value)
                }
            })
            .collect()
    } else {
        let (chunks, _) = raw.as_chunks::<2>();
        chunks
            .iter()
            .map(|chunk| {
                let value = u16::from_le_bytes([chunk[0], chunk[1]]);
                if signed {
                    i32::from(value as i16)
                } else {
                    i32::from(value)
                }
            })
            .collect()
    }
}

fn check_samples(actual: &[i32], expected: &[i32], tolerance: i32, what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}: sample count");
    let mut max_diff = 0;
    for (index, (&got, &want)) in actual.iter().zip(expected.iter()).enumerate() {
        let diff = (got - want).abs();
        if diff > max_diff {
            max_diff = diff;
        }
        assert!(
            diff <= tolerance,
            "{what}: sample {index} decoded {got}, expected {want} (diff {diff}, tolerance {tolerance}, max diff {max_diff})"
        );
    }
}

fn parse_fixture(vector: &Vector, stream: &[u8]) -> Vec<i32> {
    let mut spec = ImageSpec::new(
        &format!("1.2.3.900.{}", vector.name.len()),
        vector.rows,
        vector.cols,
        Vec::new(),
    );
    spec.bits_allocated = vector.bits_allocated;
    spec.bits_stored = Some(vector.bits_stored);
    spec.high_bit = Some(vector.bits_stored - 1);
    spec.pixel_representation = u16::from(vector.signed);
    spec.samples_per_pixel = vector.samples_per_pixel;
    if let Some(photometric) = vector.photometric {
        spec.extra_elements.push(explicit_elem(
            (0x0028, 0x0004),
            "CS",
            photometric.as_bytes(),
        ));
    }
    let file = j2k_dicom_file(&spec, vector.syntax, stream);
    let image = parse_dicom(&file).unwrap_or_else(|err| panic!("{}: {err}", vector.name));
    image.frames[0].samples.clone()
}

fn check_vector(vector: &Vector) {
    let (stream, raw) = fixture(vector.name);
    let expected = raw_samples(&raw, vector.bits_allocated, vector.signed);
    let actual = parse_fixture(vector, &stream);
    check_samples(&actual, &expected, vector.tolerance, vector.name);
}

fn lossless(
    name: &'static str,
    rows: u16,
    cols: u16,
    bits_allocated: u16,
    bits_stored: u16,
    signed: bool,
) -> Vector {
    Vector {
        name,
        rows,
        cols,
        bits_allocated,
        bits_stored,
        signed,
        samples_per_pixel: 1,
        photometric: None,
        syntax: TS_JPEG2000_LOSSLESS,
        tolerance: 0,
    }
}

fn color(name: &'static str, rows: u16, cols: u16, syntax: &'static str, tolerance: i32) -> Vector {
    Vector {
        name,
        rows,
        cols,
        bits_allocated: 8,
        bits_stored: 8,
        signed: false,
        samples_per_pixel: 3,
        photometric: Some("RGB"),
        syntax,
        tolerance,
    }
}

#[test]
fn vector_01_flat_8x8() {
    check_vector(&lossless("01_flat_8x8.j2k", 8, 8, 8, 8, false));
}

#[test]
fn vector_02_one_level_16x16() {
    check_vector(&lossless("02_one_level_16x16.j2k", 16, 16, 8, 8, false));
}

#[test]
fn vector_03_levels_64x48() {
    check_vector(&lossless("03_levels_64x48.j2k", 48, 64, 8, 8, false));
}

#[test]
fn vector_04_u12_61x37() {
    check_vector(&lossless("04_u12_61x37.j2k", 37, 61, 16, 12, false));
}

#[test]
fn vector_05_s16_64() {
    check_vector(&lossless("05_s16_64.j2k", 64, 64, 16, 16, true));
}

#[test]
fn vector_08_rgb_40() {
    check_vector(&color("08_rgb_40.j2k", 40, 40, TS_JPEG2000_LOSSLESS, 0));
}

#[test]
fn vector_10_lossy97_64() {
    check_vector(&Vector {
        name: "10_lossy97_64.j2k",
        rows: 64,
        cols: 64,
        bits_allocated: 8,
        bits_stored: 8,
        signed: false,
        samples_per_pixel: 1,
        photometric: None,
        syntax: TS_JPEG2000_LOSSY,
        tolerance: 1,
    });
}

#[test]
fn vector_11_lossy_rgb_64() {
    check_vector(&color("11_lossy_rgb_64.j2k", 64, 64, TS_JPEG2000_LOSSY, 1));
}

#[test]
fn vector_12_jp2_32() {
    check_vector(&lossless("12_jp2_32.jp2", 32, 32, 8, 8, false));
}

#[test]
fn color_vectors_accept_ybr_rct_and_ybr_ict_photometric() {
    let mut rct = color("08_rgb_40.j2k", 40, 40, TS_JPEG2000_LOSSLESS, 0);
    rct.photometric = Some("YBR_RCT");
    check_vector(&rct);
    let mut ict = color("11_lossy_rgb_64.j2k", 64, 64, TS_JPEG2000_LOSSY, 1);
    ict.photometric = Some("YBR_ICT");
    check_vector(&ict);
}

fn find_pair(stream: &[u8], from: usize, first: u8, second: u8) -> usize {
    from + stream[from..]
        .windows(2)
        .position(|pair| pair == [first, second])
        .expect("marker not found")
}

#[test]
fn single_tile_split_across_tile_parts_decodes() {
    let (stream, raw) = fixture("01_flat_8x8.j2k");
    let sot = find_pair(&stream, 0, 0xFF, 0x90);
    let sod = find_pair(&stream, sot, 0xFF, 0x93);
    assert_eq!(&stream[stream.len() - 2..], &[0xFF, 0xD9]);
    assert_eq!(&stream[sot + 4..sot + 6], &[0, 0]);
    let tile = &stream[sod + 2..stream.len() - 2];
    let split = tile.len() / 2;
    let mut rebuilt = stream[..sot].to_vec();
    for (index, chunk) in [tile[..split].as_ref(), tile[split..].as_ref()]
        .into_iter()
        .enumerate()
    {
        let psot = 12 + 2 + chunk.len() as u32;
        rebuilt.extend_from_slice(&[0xFF, 0x90, 0x00, 0x0A]);
        rebuilt.extend_from_slice(&0u16.to_be_bytes());
        rebuilt.extend_from_slice(&psot.to_be_bytes());
        rebuilt.push(index as u8);
        rebuilt.push(2);
        rebuilt.extend_from_slice(&[0xFF, 0x93]);
        rebuilt.extend_from_slice(chunk);
    }
    rebuilt.extend_from_slice(&[0xFF, 0xD9]);
    let vector = lossless("tile-parts", 8, 8, 8, 8, false);
    let actual = parse_fixture(&vector, &rebuilt);
    check_samples(&actual, &raw_samples(&raw, 8, false), 0, "tile-parts");
}

#[test]
fn jpeg2000_multiframe_fragmented_with_and_without_bot() {
    let (frame, raw) = fixture("12_jp2_32.jp2");
    let split = frame.len() / 2;
    let frame_fragments = [
        vec![frame[..split].to_vec(), frame[split..].to_vec()],
        vec![frame.clone()],
    ];
    let fragments: Vec<Vec<u8>> = frame_fragments.iter().flatten().cloned().collect();
    let mut offset = 0u32;
    let mut bot = Vec::new();
    for frame in &frame_fragments {
        bot.push(offset);
        for fragment in frame {
            offset += 8 + fragment.len() as u32;
        }
    }
    let mut spec = ImageSpec::new("1.2.3.901", 32, 32, Vec::new());
    spec.bits_allocated = 8;
    spec.bits_stored = Some(8);
    spec.high_bit = Some(7);
    spec.number_of_frames = Some(2);
    let unbundled = vec![frame.clone(), frame.clone()];
    for (label, bot, fragments) in [
        ("with-bot", bot, fragments),
        ("without-bot", Vec::new(), unbundled),
    ] {
        let file = j2k_dicom_file_fragments(&spec, TS_JPEG2000_LOSSLESS, &bot, &fragments);
        let image = parse_dicom(&file).unwrap_or_else(|err| panic!("{label}: {err}"));
        assert_eq!(image.frames.len(), 2, "{label}");
        let expected = raw_samples(&raw, 8, false);
        for frame in &image.frames {
            check_samples(&frame.samples, &expected, 0, label);
        }
    }
}

#[test]
fn jp2_codestream_with_trailing_metadata_box_decodes() {
    let (stream, raw) = fixture("12_jp2_32.jp2");
    let mut with_box = stream;
    with_box.extend_from_slice(&jp2_box(b"xml ", b"<metadata/>"));
    let vector = lossless("jp2-extra-box", 32, 32, 8, 8, false);
    let actual = parse_fixture(&vector, &with_box);
    check_samples(&actual, &raw_samples(&raw, 8, false), 0, "jp2-extra-box");
}

#[test]
fn jp2_stream_with_trailing_dicom_pad_byte_decodes() {
    let (stream, raw) = fixture("12_jp2_32.jp2");
    let mut odd_stream = stream;
    odd_stream.extend_from_slice(&jp2_box(b"xml ", b"odd"));
    assert!(odd_stream.len() % 2 == 1);
    odd_stream.push(0); // DICOM even-length fragment padding
    let vector = lossless("jp2-padded", 32, 32, 8, 8, false);
    let actual = parse_fixture(&vector, &odd_stream);
    check_samples(&actual, &raw_samples(&raw, 8, false), 0, "jp2-padded");
}

/// Data Elements have an even length, and not everyone fills it up with a zero:
/// `US1_J2KR` of pydicom has a 0xFF.
#[test]
fn a_codestream_with_any_padding_after_its_end_decodes() {
    let (stream, raw) = fixture("08_rgb_40.j2k");
    let mut vector = color("08_rgb_40.j2k", 40, 40, TS_JPEG2000_LOSSLESS, 0);
    vector.photometric = Some("YBR_RCT");
    for padding in [&[0xFF][..], &[0xFF, 0xFF], &[0x00, 0xFF]] {
        let padded = [&stream, padding].concat();
        let actual = parse_fixture(&vector, &padded);
        check_samples(&actual, &raw_samples(&raw, 8, false), 0, "padded");
    }
}

/// What is not padding still tells that the file is not as it was written.
#[test]
fn something_else_after_the_end_is_refused() {
    let (stream, _) = fixture("01_flat_8x8.j2k");
    let mut spec = ImageSpec::new("1.2.3.902", 8, 8, Vec::new());
    spec.bits_allocated = 8;
    for rest in [&stream[..], &[0x12, 0x34]] {
        let file = j2k_dicom_file(&spec, TS_JPEG2000_LOSSLESS, &[&stream, rest].concat());
        assert!(parse_dicom(&file).is_err());
    }
}

/// The codestream says that its samples have no sign and the file that they
/// have: the bits are those of the file, in two's complement, as in
/// `J2K_pixelrep_mismatch` of pydicom.
#[test]
fn samples_without_sign_take_that_of_the_file() {
    let (stream, raw) = fixture("03_levels_64x48.j2k");
    assert_eq!(stream[42], 7, "eight bits without sign");
    // In a file with room for more, the sign is still in the eighth bit.
    let vector = lossless("03_levels_64x48.j2k", 48, 64, 16, 8, true);
    let expected = raw_samples(&raw, 8, true);
    assert!(expected.iter().any(|value| *value < 0));
    check_samples(&parse_fixture(&vector, &stream), &expected, 0, "signed");
}

fn check_gradient_precinct(name: &str, rows: u16, cols: u16) {
    let stream = std::fs::read(format!("tests/fixtures/j2k/{name}")).expect("read fixture");
    let vector = lossless("precinct", rows, cols, 8, 8, false);
    let actual = parse_fixture(&vector, &stream);
    let mut expected = Vec::with_capacity(usize::from(rows) * usize::from(cols));
    for y in 0..usize::from(rows) {
        for x in 0..usize::from(cols) {
            expected.push(((x + 2 * y) & 255) as i32);
        }
    }
    check_samples(&actual, &expected, 0, name);
}

fn lossy_vector(name: &'static str) -> Vector {
    Vector {
        name,
        rows: 64,
        cols: 64,
        bits_allocated: 8,
        bits_stored: 8,
        signed: false,
        samples_per_pixel: 1,
        photometric: None,
        syntax: TS_JPEG2000_LOSSY,
        tolerance: 1,
    }
}

fn rewrite_main_qcd(stream: &[u8], transform: impl FnOnce(&[u8]) -> Vec<(u8, Vec<u8>)>) -> Vec<u8> {
    let marker = find_qcd(stream);
    let length = u16::from_be_bytes([stream[marker + 2], stream[marker + 3]]) as usize;
    let payload = &stream[marker + 4..marker + 2 + length];
    let segment_end = marker + 2 + length;
    let mut out = stream[..marker].to_vec();
    for (code, body) in transform(payload) {
        out.push(0xFF);
        out.push(code);
        out.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&body);
    }
    out.extend_from_slice(&stream[segment_end..]);
    out
}

fn find_qcd(stream: &[u8]) -> usize {
    let mut pos = 2usize;
    while pos + 4 <= stream.len() {
        assert_eq!(stream[pos], 0xFF, "marker expected at {pos}");
        let code = stream[pos + 1];
        if code == 0x5C {
            return pos;
        }
        if code == 0x90 || code == 0xD9 {
            break;
        }
        let length = u16::from_be_bytes([stream[pos + 2], stream[pos + 3]]) as usize;
        pos += 2 + length;
    }
    panic!("QCD marker not found");
}

/// Streams that decoded wrongly, or were refused, before the seventh review:
/// one-sample lines, tile and image offsets, position-based progressions away
/// from the origin, marker precedence, derived quantization, truncated layers
/// and code-block style combinations. See `tools/oracle/make_vectors.py`.
#[test]
fn regression_vectors_match_openjpeg() {
    let index = std::fs::read_to_string("tests/fixtures/j2k/30_index.txt").expect("vector index");
    let mut checked = 0;
    for line in index.lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        let number = |i: usize| fields[i].parse::<u16>().expect("vector index number");
        let name = fields[0];
        let lossy = number(6) == 1;
        let bits = number(4);
        let vector = Vector {
            name: "regression",
            rows: number(1),
            cols: number(2),
            bits_allocated: if bits > 8 { 16 } else { 8 },
            bits_stored: bits,
            signed: number(5) == 1,
            samples_per_pixel: number(3),
            photometric: (number(3) == 3).then_some("RGB"),
            syntax: if lossy {
                TS_JPEG2000_LOSSY
            } else {
                TS_JPEG2000_LOSSLESS
            },
            tolerance: i32::from(lossy),
        };
        let read = |ext: &str| {
            std::fs::read(format!("tests/fixtures/j2k/{name}.{ext}")).expect("read vector")
        };
        let raw = read("raw");
        let (samples, _) = raw.as_chunks::<4>();
        let expected: Vec<i32> = samples.iter().map(|b| i32::from_le_bytes(*b)).collect();
        println!("{name}");
        let actual = parse_fixture(&vector, &read("j2k"));
        check_samples(&actual, &expected, vector.tolerance, name);
        checked += 1;
    }
    assert!(checked >= 20, "only {checked} vectors listed");
}

#[test]
fn qcc_before_qcd_overrides_the_default_quantization() {
    let (stream, raw) = fixture("10_lossy97_64.j2k");
    let rebuilt = rewrite_main_qcd(&stream, |payload| {
        let mut other = vec![payload[0]];
        for pair in payload[1..].as_chunks::<2>().0 {
            let value = u16::from_be_bytes([pair[0], pair[1]]) ^ 0x0400;
            other.extend_from_slice(&value.to_be_bytes());
        }
        let mut qcc = vec![0u8];
        qcc.extend_from_slice(payload);
        vec![(0x5D, qcc), (0x5C, other)]
    });
    let vector = lossy_vector("qcc-before-qcd");
    let actual = parse_fixture(&vector, &rebuilt);
    let expected = raw_samples(&raw, 8, false);
    check_samples(&actual, &expected, 1, "qcc-before-qcd");
}

#[test]
fn precincts_decode_exactly_for_512_and_multiple_progressions() {
    check_gradient_precinct("13_precinct_512_p128.j2k", 512, 512);
}

#[test]
fn precinct_sizes_down_to_16_decode_across_progression_orders() {
    for name in [
        "14_precinct_128_p16_lrcp.j2k",
        "15_precinct_128_p16_rlcp.j2k",
        "16_precinct_128_p16_rpcl.j2k",
        "17_precinct_128_p16_pcrl.j2k",
        "18_precinct_128_p16_cprl.j2k",
        "19_precinct_128_p64_pcrl.j2k",
        "20_precinct_61x37_p16.j2k",
    ] {
        if name.contains("61x37") {
            check_gradient_precinct(name, 37, 61);
        } else {
            check_gradient_precinct(name, 128, 128);
        }
    }
}
