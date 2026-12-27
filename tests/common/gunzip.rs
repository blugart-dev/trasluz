//! Reads a gzip file bit by bit, as RFC 1951 and RFC 1952 tell it, and not with
//! the code of the program. Slow, and it panics with anything that is wrong.

struct Bits<'a> {
    data: &'a [u8],
    /// In bits.
    at: usize,
}

impl Bits<'_> {
    fn take(&mut self, count: usize) -> usize {
        (0..count).fold(0, |value, i| {
            let bit = self.data[self.at / 8] >> (self.at % 8) & 1;
            self.at += 1;
            value | usize::from(bit) << i
        })
    }

    fn whole_byte(&mut self) -> usize {
        self.at = self.at.next_multiple_of(8);
        self.at / 8
    }
}

/// How many codes there are of each length, and the symbols in their order.
struct Codes {
    counts: [usize; 16],
    symbols: Vec<usize>,
}

impl Codes {
    fn new(lengths: &[usize]) -> Self {
        let mut counts = [0; 16];
        for length in lengths.iter().filter(|length| **length > 0) {
            counts[*length] += 1;
        }
        let taken: usize = (1..16).map(|length| counts[length] << (15 - length)).sum();
        assert_eq!(taken, 1 << 15, "codes that are missing or too many");
        let mut symbols: Vec<_> = (0..lengths.len()).filter(|at| lengths[*at] > 0).collect();
        symbols.sort_by_key(|at| lengths[*at]);
        Self { counts, symbols }
    }

    fn next(&self, bits: &mut Bits<'_>) -> usize {
        let (mut code, mut first, mut index) = (0, 0, 0);
        for count in &self.counts[1..] {
            code |= bits.take(1);
            if code < first + count {
                return self.symbols[index + code - first];
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        panic!("a code that there is not");
    }
}

fn block_codes(bits: &mut Bits<'_>) -> (Codes, Codes) {
    let literals = bits.take(5) + 257;
    let distances = bits.take(5) + 1;
    assert!(literals <= 286 && distances <= 30);
    let count = bits.take(4) + 4;
    let mut small = [0; 19];
    let order = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    for at in &order[..count] {
        small[*at] = bits.take(3);
    }
    let small = Codes::new(&small);
    let mut lengths = Vec::new();
    while lengths.len() < literals + distances {
        let (length, times) = match small.next(bits) {
            16 => (*lengths.last().unwrap(), 3 + bits.take(2)),
            17 => (0, 3 + bits.take(3)),
            18 => (0, 11 + bits.take(7)),
            length => (length, 1),
        };
        lengths.extend(std::iter::repeat_n(length, times));
    }
    assert_eq!(lengths.len(), literals + distances);
    let (literals, distances) = lengths.split_at(literals);
    (Codes::new(literals), Codes::new(distances))
}

/// With so many extra bits after it, where each symbol starts.
fn starts(first: usize, extras: &[usize]) -> Vec<usize> {
    let mut next = first;
    let start = |extra: &usize| {
        let start = next;
        next += 1 << extra;
        start
    };
    extras.iter().map(start).collect()
}

pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ if crc & 1 == 1 { 0xEDB8_8320 } else { 0 }
        })
    })
}

/// The data of a file with one member, no name and no date.
pub fn gunzip(file: &[u8]) -> Vec<u8> {
    assert_eq!(file[..4], [0x1F, 0x8B, 8, 0], "deflate, and nothing more");
    assert_eq!(file[4..8], [0; 4], "a date");
    let mut bits = Bits {
        data: &file[10..],
        at: 0,
    };
    let mut length_extras: Vec<usize> = (0..28).map(|at: usize| (at / 4).max(1) - 1).collect();
    length_extras.push(0);
    let mut length_starts = starts(3, &length_extras);
    length_starts[28] = 258;
    let distance_extras: Vec<usize> = (0..30).map(|at: usize| (at / 2).max(1) - 1).collect();
    let distance_starts = starts(1, &distance_extras);
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = bits.take(1) == 1;
        match bits.take(2) {
            0 => {
                let at = bits.whole_byte();
                let short = |at| u16::from_le_bytes([bits.data[at], bits.data[at + 1]]);
                assert_eq!(short(at), !short(at + 2));
                let size = usize::from(short(at));
                out.extend(&bits.data[at + 4..at + 4 + size]);
                bits.at += 8 * (4 + size);
            }
            // The only one that the program writes with these codes has nothing in it.
            1 => assert_eq!(bits.take(7), 0),
            2 => {
                let (literals, distances) = block_codes(&mut bits);
                loop {
                    let symbol = literals.next(&mut bits);
                    if symbol == 256 {
                        break;
                    }
                    if let Ok(byte) = u8::try_from(symbol) {
                        out.push(byte);
                        continue;
                    }
                    let length =
                        length_starts[symbol - 257] + bits.take(length_extras[symbol - 257]);
                    let symbol = distances.next(&mut bits);
                    let back = distance_starts[symbol] + bits.take(distance_extras[symbol]);
                    for _ in 0..length {
                        out.push(out[out.len() - back]);
                    }
                }
            }
            _ => panic!("a block of no kind"),
        }
        if last {
            break;
        }
    }
    let end = 10 + bits.whole_byte();
    assert_eq!(file[end..end + 4], crc32(&out).to_le_bytes());
    assert_eq!(file[end + 4..], (out.len() as u32).to_le_bytes());
    out
}
