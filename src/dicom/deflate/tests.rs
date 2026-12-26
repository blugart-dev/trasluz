use super::{Inflater, STEP, inflate_raw, inflate_raw_prefix};

struct BitWriter {
    out: Vec<u8>,
    bit: u8,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            bit: 0,
        }
    }

    fn write_bits(&mut self, value: u32, count: u32) {
        for index in 0..count {
            if self.bit == 0 {
                self.out.push(0);
            }
            if (value >> index) & 1 == 1 {
                *self.out.last_mut().unwrap() |= 1 << self.bit;
            }
            self.bit = (self.bit + 1) % 8;
        }
    }

    fn write_msb(&mut self, code: u32, count: u32) {
        for index in (0..count).rev() {
            self.write_bits((code >> index) & 1, 1);
        }
    }
}

/// Made with Python's zlib (`Z_HUFFMAN_ONLY`) from Fibonacci symbol counts,
/// so it has codes on both sides of `FAST_BITS`.
const LONG_CODES: &str = "\
    05c1814104410c03b1da80ffbbddc49ee9bf1b24032ab84a8cb60ad3aaa9a706f9821761518fb810540da946 \
    48c14847b0d6c43add15b11de05ab23a3a1cc48aa22d4cb3d527edb2aab3d7955541ed529ac8b8e3d58bd634 \
    c160d144ee2dafd7c51757845c44cd6051e3342daa2d570ddd138c9d11565a5595ea5ab7874a9d4f23369196 \
    a7d565dc885c56a151052e19556dd1a3e8596f5484d6aebb1563b59bab08d1a5a25a004c4a75224245dd8d94 \
    6e01bb564411edd8b5259d76a5c03aea1251311c35971455c4aab6a3fc81a862d4166555948ea23a082010be \
    f1565e0e5d148d0e6a4555b398c441aa0d0a5c7d2463f4f48bd1b6e9c8b311e9bed0b5fd5d4edc7100d54720 \
    b96398a82000e2b7565365e82a8aabd37a4099809658d72ebc68a056e76d8331dd715bad47b598d5525758a0 \
    a626b88832aabca65ca154f5ea2a0ab5ae2ef75a29b5d07abb62abb8b0d668d57e2443955aad11892a1888fe \
    19a45b2b2b88629b88e9039668788d30893f69d66a15541447156d68c0a83d87d2aa5b5f2b42556a35529722 \
    aa94f002b4aeec32b19ec20a7662aba651a40a53bca73675502b8a186b85514d3c2e55756ebdae586cd95a5a \
    68ad896a5eebed72a94aa382f3047451be545021ab4d4c574556580105068bf15a21a95142d3857829158bb2 \
    5aa9e2b551d96e305ea932ec838e36b7f453385e8ea752468c48aba038462522a82a8abeb64424ae288d1592 \
    655f55199784b443948db5525bff01";

fn long_code_sample() -> (Vec<u8>, Vec<u8>) {
    let digits: Vec<u32> = LONG_CODES.chars().filter_map(|c| c.to_digit(16)).collect();
    let stream = digits.chunks(2).map(|d| (d[0] * 16 + d[1]) as u8).collect();
    let (mut a, mut b) = (1usize, 1usize);
    let mut data = Vec::new();
    for symbol in 0..15u8 {
        data.extend(std::iter::repeat_n(65 + symbol, a));
        (a, b) = (b, a + b);
    }
    let mut x = 1u64;
    for i in (1..data.len()).rev() {
        x = (x * 1_103_515_245 + 12_345) & 0x7FFF_FFFF;
        data.swap(i, (x >> 8) as usize % (i + 1));
    }
    (stream, data)
}

#[test]
fn codes_longer_than_the_lookup_table_match_zlib() {
    let (stream, data) = long_code_sample();
    assert_eq!(inflate_raw(&stream, data.len()).expect("inflate"), data);
    assert!(inflate_raw(&stream, data.len() - 1).is_err());
    for cut in 0..stream.len() - 1 {
        assert!(inflate_raw(&stream[..cut], data.len()).is_err(), "{cut}");
    }
}

#[test]
fn prefix_needs_only_the_first_bytes_of_the_stream() {
    let (stream, data) = long_code_sample();
    assert_eq!(
        inflate_raw_prefix(&stream[..250], 132).expect("prefix"),
        data[..132]
    );
    assert_eq!(inflate_raw_prefix(&stream, 9999).expect("all"), data);
    assert!(inflate_raw_prefix(&stream[..20], 132).is_err());
}

#[test]
fn inflates_dynamic_huffman_stream() {
    let mut writer = BitWriter::new();
    writer.write_bits(1, 1); // BFINAL
    writer.write_bits(2, 2); // BTYPE dynamic
    writer.write_bits(0, 5); // HLIT=257
    writer.write_bits(0, 5); // HDIST=1
    writer.write_bits(14, 4); // HCLEN=18 code-length codes
    let order = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1];
    for symbol in order {
        writer.write_bits(u32::from(symbol == 1 || symbol == 18), 3);
    }
    // Symbol 1 has canonical code 0, symbol 18 has canonical code 1.
    writer.write_bits(1, 1); // code-length symbol 18
    writer.write_bits(65 - 11, 7);
    writer.write_bits(0, 1); // code-length symbol 1
    writer.write_bits(1, 1); // symbol 18
    writer.write_bits(138 - 11, 7);
    writer.write_bits(1, 1); // symbol 18
    writer.write_bits(52 - 11, 7);
    writer.write_bits(0, 1); // code-length symbol 1
    writer.write_bits(0, 1); // code-length symbol 1 (distance)
    // Literal symbol 65 'A' has code 0, EOB has code 1.
    writer.write_bits(0, 1);
    writer.write_bits(1, 1);
    assert_eq!(
        inflate_raw(&writer.out, 1024).expect("inflate dynamic"),
        b"A"
    );
}

#[test]
fn inflates_overlapping_back_reference() {
    let mut writer = BitWriter::new();
    writer.write_bits(1, 1);
    writer.write_bits(1, 2); // fixed Huffman
    writer.write_msb(0x30 + b'a' as u32, 8);
    writer.write_msb(1, 7); // length symbol 257 => length 3
    writer.write_msb(0, 5); // distance symbol 0 => distance 1
    writer.write_msb(0, 7); // end of block
    assert_eq!(
        inflate_raw(&writer.out, 1024).expect("inflate backref"),
        b"aaaa"
    );
}

#[test]
fn inflates_fixed_huffman_stream() {
    // Raw DEFLATE (fixed Huffman) encoding of "hello".
    let compressed = [0xCB, 0x48, 0xCD, 0xC9, 0xC9, 0x07, 0x00];
    assert_eq!(
        inflate_raw(&compressed, 1024).expect("inflate fixed"),
        b"hello"
    );
}

#[test]
fn rejects_bad_blocks_and_trailing_junk() {
    assert!(inflate_raw(&[0x07], 1024).is_err()); // BTYPE=3 reserved
    assert!(inflate_raw(&[0x01, 0x00, 0x00, 0x00, 0x00], 1024).is_err());
    assert!(inflate_raw(&[0x04], 1024).is_err()); // truncated fixed block
    let mut trailing = vec![0x01, 0x00, 0x00, 0xFF, 0xFF];
    trailing.extend_from_slice(&[0xAA]);
    assert!(inflate_raw(&trailing, 1024).is_err());
}

/// Some programs leave the end of a gzip file there, as in `image_dfl.dcm` of
/// pydicom: a checksum and the size.
#[test]
fn the_end_of_a_gzip_file_is_not_damage() {
    let hello = [0xCB, 0x48, 0xCD, 0xC9, 0xC9, 0x07, 0x00];
    let with = |end: &[u8]| inflate_raw(&[&hello[..], end].concat(), 1024);
    let checksum = [0x86, 0xA6, 0x10, 0x36];
    for end in [&[5, 0, 0, 0][..], &[5, 0, 0, 0, 0]] {
        let whole = with(&[&checksum[..], end].concat());
        assert_eq!(whole.expect("inflate"), b"hello");
    }
    // Of another size, cut, or with something more.
    for end in [
        &[4, 0, 0, 0][..],
        &[5, 0, 0],
        &[5, 0, 0, 0, 1],
        &[5, 0, 0, 0, 0, 0],
    ] {
        assert!(with(&[&checksum[..], end].concat()).is_err(), "{end:?}");
    }
}

/// Blocks of all kinds, with matches that repeat themselves, in pieces of
/// any size.
#[test]
fn reads_in_pieces_what_it_inflates_whole() {
    let (long_codes, sample) = long_code_sample();
    let mut stream = Vec::new();
    let mut expected = Vec::new();
    for _ in 0..200 {
        stream.push(0);
        stream.extend_from_slice(&(sample.len() as u16).to_le_bytes());
        stream.extend_from_slice(&(!(sample.len() as u16)).to_le_bytes());
        stream.extend_from_slice(&sample);
        expected.extend_from_slice(&sample);
    }
    let mut writer = BitWriter::new();
    writer.write_bits(0, 1);
    writer.write_bits(1, 2);
    for byte in *b"xy" {
        writer.write_msb(0x30 + u32::from(byte), 8);
    }
    for _ in 0..60_000 {
        writer.write_msb(8, 7); // length 10
        writer.write_msb(1, 5); // distance 2
    }
    writer.write_msb(0, 7);
    // An empty stored block, to end at a byte.
    writer.write_bits(0, 3);
    stream.extend(writer.out);
    stream.extend([0, 0, 0xFF, 0xFF]);
    expected.extend(b"xy".repeat(300_001));
    stream.extend(long_codes);
    expected.extend(sample);

    assert_eq!(inflate_raw(&stream, usize::MAX).expect("whole"), expected);
    assert!(inflate_raw(&stream, expected.len() - 1).is_err());
    let mut seen = 0;
    let mut inflater = Inflater::watched(&stream, usize::MAX, |piece| seen += piece.len());
    let mut at = 0;
    for size in [1, 7, 8, 513, 70_000, 3, 200_001].into_iter().cycle() {
        assert_eq!(inflater.position(), at);
        assert!(expected[..at].ends_with(inflater.behind()));
        let mut out = Vec::new();
        let count = inflater.read(size, |piece| out.extend_from_slice(piece));
        assert_eq!(count.expect("piece"), size.min(expected.len() - at));
        assert_eq!(out, expected[at..at + out.len()]);
        at += out.len();
        if out.len() < size {
            break;
        }
        let held = inflater.buffer.capacity();
        assert!(held <= 8 * STEP, "{held} bytes held");
    }
    drop(inflater);
    assert_eq!((at, seen), (expected.len(), expected.len()));
}

#[test]
fn an_error_comes_after_the_bytes_before_it() {
    // Ten bytes and then a block of a type that does not exist.
    let mut stream = vec![0, 10, 0, 0xF5, 0xFF];
    stream.extend(0..10);
    stream.push(7);
    let mut inflater = Inflater::new(&stream, 1000);
    assert_eq!(inflater.ahead(4).expect("start")[..4], [0, 1, 2, 3]);
    assert_eq!(inflater.ahead(10).expect("all").len(), 10);
    assert!(inflater.ahead(11).is_err());
    assert!(inflate_raw(&stream, 1000).is_err());
}
