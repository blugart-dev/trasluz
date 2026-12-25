//! Bounded raw DEFLATE (RFC 1951) decompressor for Deflated Explicit VR
//! Little Endian datasets. No zlib/gzip wrapper is used.

use std::sync::{Mutex, MutexGuard};

use crate::error::Error;

const MAX_BITS: usize = 15;
const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DISTANCE_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DISTANCE_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CODE_LENGTH_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

static INFLATE_INFLIGHT: Mutex<()> = Mutex::new(());

/// RAII guard that allows only one inflated dataset to be live at a time.
/// The guard is held by the parser for as long as the inflated dataset is
/// alive, so parallel directory/thread loading cannot multiply the inflate
/// memory budget.
pub(crate) struct InflateLease {
    _guard: MutexGuard<'static, ()>,
}

pub(crate) fn lock_inflate() -> InflateLease {
    InflateLease {
        _guard: INFLATE_INFLIGHT
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    }
}

fn deflate_error(message: impl Into<String>) -> Error {
    Error::Parse(format!(
        "invalid Deflated Explicit VR Little Endian data: {}",
        message.into()
    ))
}

struct BitReader<'a> {
    data: &'a [u8],
    next_byte: usize,
    bits: u64,
    count: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            next_byte: 0,
            bits: 0,
            count: 0,
        }
    }

    #[inline]
    fn refill(&mut self) {
        if let Some(chunk) = self
            .data
            .get(self.next_byte..)
            .and_then(|rest| rest.first_chunk::<8>())
        {
            // Take as many whole bytes as fit; keep unused high bits clear.
            let take = (63 - self.count) / 8;
            self.bits |= u64::from_le_bytes(*chunk) << self.count;
            self.next_byte += take as usize;
            self.count += take * 8;
            self.bits &= u64::MAX >> (64 - self.count);
            return;
        }
        while self.count <= 56 && self.next_byte < self.data.len() {
            self.bits |= u64::from(self.data[self.next_byte]) << self.count;
            self.next_byte += 1;
            self.count += 8;
        }
    }

    fn read_bits(&mut self, needed: u32) -> Result<u32, Error> {
        if needed == 0 {
            return Ok(0);
        }
        if self.count < needed {
            self.refill();
            if self.count < needed {
                return Err(deflate_error("truncated deflate stream"));
            }
        }
        let mask = (1u64 << needed) - 1;
        let value = (self.bits & mask) as u32;
        self.bits >>= needed;
        self.count -= needed;
        Ok(value)
    }

    fn align_to_byte(&mut self) {
        let drop = self.count % 8;
        if drop != 0 {
            self.bits >>= drop;
            self.count -= drop;
        }
    }

    fn trailing_bytes(&mut self) -> Vec<u8> {
        self.align_to_byte();
        let mut trailing = Vec::new();
        while self.count >= 8 {
            trailing.push((self.bits & 0xFF) as u8);
            self.bits >>= 8;
            self.count -= 8;
        }
        trailing.extend_from_slice(&self.data[self.next_byte..]);
        trailing
    }
}

/// Codes up to this length are decoded with one table lookup.
const FAST_BITS: u32 = 10;

struct Huffman {
    count: [u16; MAX_BITS + 1],
    symbols: Vec<u16>,
    /// Indexed by the next `FAST_BITS` stream bits: `symbol << 4 | length`,
    /// or 0 when the code is longer (or invalid).
    fast: Vec<u16>,
}

impl Huffman {
    fn build(lengths: &[u8]) -> Result<Self, Error> {
        let mut count = [0u16; MAX_BITS + 1];
        for &length in lengths {
            if usize::from(length) > MAX_BITS {
                return Err(deflate_error("Huffman code length exceeds 15 bits"));
            }
            if length > 0 {
                count[usize::from(length)] += 1;
            }
        }
        let mut left = 1i32;
        for &amount in count.iter().skip(1) {
            left <<= 1;
            left -= i32::from(amount);
            if left < 0 {
                return Err(deflate_error("oversubscribed Huffman code tree"));
            }
        }
        if count.iter().skip(1).all(|&amount| amount == 0) {
            return Ok(Self {
                count,
                symbols: Vec::new(),
                fast: vec![0; 1 << FAST_BITS],
            });
        }
        let total: usize = count.iter().map(|&amount| usize::from(amount)).sum();
        let mut offsets = [0u16; MAX_BITS + 1];
        let mut running = 0u16;
        for length in 1..=MAX_BITS {
            offsets[length] = running;
            running = running
                .checked_add(count[length])
                .ok_or_else(|| deflate_error("Huffman symbol table overflow"))?;
        }
        let mut symbols = vec![0u16; total];
        let mut next = offsets;
        for (symbol, &length) in lengths.iter().enumerate() {
            if length > 0 {
                let slot = usize::from(next[usize::from(length)]);
                symbols[slot] = u16::try_from(symbol)
                    .map_err(|_| deflate_error("Huffman symbol does not fit in u16"))?;
                next[usize::from(length)] += 1;
            }
        }
        let mut fast = vec![0u16; 1 << FAST_BITS];
        let mut code = 0u32;
        let mut index = 0usize;
        for length in 1..=FAST_BITS {
            for _ in 0..count[length as usize] {
                // Codes are sent most significant bit first.
                let reversed = code.reverse_bits() >> (32 - length);
                let entry = symbols[index] << 4 | length as u16;
                for slot in (reversed as usize..1 << FAST_BITS).step_by(1 << length) {
                    fast[slot] = entry;
                }
                code += 1;
                index += 1;
            }
            code <<= 1;
        }
        Ok(Self {
            count,
            symbols,
            fast,
        })
    }

    #[inline]
    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, Error> {
        if reader.count < MAX_BITS as u32 {
            reader.refill();
        }
        let entry = self.fast[(reader.bits & ((1 << FAST_BITS) - 1)) as usize];
        let length = u32::from(entry & 15);
        if length != 0 && length <= reader.count {
            reader.bits >>= length;
            reader.count -= length;
            return Ok(entry >> 4);
        }
        self.decode_slow(reader)
    }

    fn decode_slow(&self, reader: &mut BitReader<'_>) -> Result<u16, Error> {
        let mut code = 0u32;
        let mut first = 0u32;
        let mut index = 0usize;
        for length in 1..=MAX_BITS {
            code |= reader.read_bits(1)?;
            let amount = u32::from(self.count[length]);
            if code >= first && code < first + amount {
                let symbol_index = index + (code - first) as usize;
                return self
                    .symbols
                    .get(symbol_index)
                    .copied()
                    .ok_or_else(|| deflate_error("Huffman symbol index out of range"));
            }
            index += amount as usize;
            first = (first + amount) << 1;
            code <<= 1;
        }
        Err(deflate_error("invalid Huffman code"))
    }
}

fn fixed_trees() -> Result<(Huffman, Huffman), Error> {
    let mut literal_lengths = [0u8; 288];
    for (symbol, length) in literal_lengths.iter_mut().enumerate() {
        *length = match symbol {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    let distance_lengths = [5u8; 32];
    Ok((
        Huffman::build(&literal_lengths)?,
        Huffman::build(&distance_lengths)?,
    ))
}

fn dynamic_trees(reader: &mut BitReader<'_>) -> Result<(Huffman, Huffman), Error> {
    let literal_count = reader.read_bits(5)? as usize + 257;
    if literal_count > 286 {
        return Err(deflate_error(
            "dynamic Huffman literal/length count exceeds 286",
        ));
    }
    let distance_count = reader.read_bits(5)? as usize + 1;
    if distance_count > 32 {
        return Err(deflate_error("dynamic Huffman distance count exceeds 32"));
    }
    let code_length_count = reader.read_bits(4)? as usize + 4;
    let mut code_lengths = [0u8; 19];
    for &symbol in CODE_LENGTH_ORDER.iter().take(code_length_count) {
        code_lengths[symbol] = reader.read_bits(3)? as u8;
    }
    let code_tree = Huffman::build(&code_lengths)?;
    let total = literal_count + distance_count;
    let mut lengths = Vec::with_capacity(total);
    while lengths.len() < total {
        let symbol = code_tree.decode(reader)?;
        match symbol {
            0..=15 => lengths.push(symbol as u8),
            16 => {
                let previous = *lengths
                    .last()
                    .ok_or_else(|| deflate_error("repeat code without a previous length"))?;
                let repeat = reader.read_bits(2)? as usize + 3;
                if lengths.len() + repeat > total {
                    return Err(deflate_error("Huffman code lengths exceed declared counts"));
                }
                lengths.extend(std::iter::repeat_n(previous, repeat));
            }
            17 => {
                let repeat = reader.read_bits(3)? as usize + 3;
                if lengths.len() + repeat > total {
                    return Err(deflate_error("Huffman zero run exceeds declared counts"));
                }
                lengths.extend(std::iter::repeat_n(0u8, repeat));
            }
            18 => {
                let repeat = reader.read_bits(7)? as usize + 11;
                if lengths.len() + repeat > total {
                    return Err(deflate_error("Huffman zero run exceeds declared counts"));
                }
                lengths.extend(std::iter::repeat_n(0u8, repeat));
            }
            _ => return Err(deflate_error("invalid code-length symbol")),
        }
    }
    if lengths.get(256) == Some(&0) {
        return Err(deflate_error("end-of-block symbol has zero code length"));
    }
    let literal_tree = Huffman::build(&lengths[..literal_count])?;
    let distance_tree = Huffman::build(&lengths[literal_count..])?;
    Ok((literal_tree, distance_tree))
}

fn push_bounded(output: &mut Vec<u8>, byte: u8, limit: usize) -> Result<(), Error> {
    if output.len() >= limit {
        return Err(Error::over_limit(format!(
            "decompressed dataset exceeds the configured memory budget limit of {limit} bytes"
        )));
    }
    output.push(byte);
    Ok(())
}

fn copy_match(
    output: &mut Vec<u8>,
    distance: usize,
    length: usize,
    limit: usize,
    next_check: &mut usize,
    progress: &mut dyn FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    if distance == 0 || distance > output.len() {
        return Err(deflate_error("invalid match distance"));
    }
    let required = output
        .len()
        .checked_add(length)
        .ok_or_else(|| deflate_error("output size overflow"))?;
    if required > limit {
        return Err(Error::over_limit(format!(
            "decompressed dataset exceeds the configured memory budget limit of {limit} bytes"
        )));
    }
    let start = output.len() - distance;
    if distance >= length {
        output.extend_from_within(start..start + length);
    } else {
        for index in start..start + length {
            output.push(output[index]);
        }
    }
    if output.len() >= *next_check {
        progress(output)?;
        *next_check = output.len().saturating_add(64);
    }
    Ok(())
}

fn push_checked(
    output: &mut Vec<u8>,
    byte: u8,
    limit: usize,
    next_check: &mut usize,
    progress: &mut dyn FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    push_bounded(output, byte, limit)?;
    if output.len() >= *next_check {
        progress(output)?;
        *next_check = output.len().saturating_add(64);
    }
    Ok(())
}

fn decode_huffman_block(
    reader: &mut BitReader<'_>,
    output: &mut Vec<u8>,
    limit: usize,
    literal_tree: &Huffman,
    distance_tree: &Huffman,
    next_check: &mut usize,
    progress: &mut dyn FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    loop {
        let symbol = literal_tree.decode(reader)?;
        match symbol {
            0..=255 => push_checked(output, symbol as u8, limit, next_check, progress)?,
            256 => return Ok(()),
            257..=285 => {
                let length_index = usize::from(symbol - 257);
                let extra = reader.read_bits(u32::from(LENGTH_EXTRA[length_index]))?;
                let length = usize::from(LENGTH_BASE[length_index]) + extra as usize;
                let distance_symbol = distance_tree.decode(reader)?;
                if distance_symbol >= 30 {
                    return Err(deflate_error("reserved distance symbol"));
                }
                let distance_index = usize::from(distance_symbol);
                let extra = reader.read_bits(u32::from(DISTANCE_EXTRA[distance_index]))?;
                let distance = usize::from(DISTANCE_BASE[distance_index]) + extra as usize;
                copy_match(output, distance, length, limit, next_check, progress)?;
            }
            _ => return Err(deflate_error("reserved literal/length symbol")),
        }
    }
}

fn stored_block(
    reader: &mut BitReader<'_>,
    output: &mut Vec<u8>,
    limit: usize,
    next_check: &mut usize,
    progress: &mut dyn FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    reader.align_to_byte();
    let length = reader.read_bits(16)? as usize;
    let complement = reader.read_bits(16)? as u16;
    if (length as u16) ^ complement != 0xFFFF {
        return Err(deflate_error("stored block length complement mismatch"));
    }
    let required = output
        .len()
        .checked_add(length)
        .ok_or_else(|| deflate_error("output size overflow"))?;
    if required > limit {
        return Err(Error::over_limit(format!(
            "decompressed dataset exceeds the configured memory budget limit of {limit} bytes"
        )));
    }
    for _ in 0..length {
        let byte = reader.read_bits(8)? as u8;
        push_checked(output, byte, limit, next_check, progress)?;
    }
    Ok(())
}

/// Inflate a raw RFC 1951 DEFLATE stream, failing before output exceeds
/// `max_output` bytes.
pub(crate) fn inflate_raw(input: &[u8], max_output: usize) -> Result<Vec<u8>, Error> {
    let mut output = Vec::with_capacity(max_output.min(input.len().saturating_mul(4)));
    inflate_into(
        input,
        max_output,
        &mut output,
        usize::MAX,
        &mut |_: &[u8]| Ok(()),
    )?;
    Ok(output)
}

/// At least the first `want` bytes of a raw DEFLATE stream, or everything it
/// holds if shorter. `input` may be cut anywhere after the bytes needed.
pub(crate) fn inflate_raw_prefix(input: &[u8], want: usize) -> Result<Vec<u8>, Error> {
    let mut output = Vec::new();
    let limit = want.saturating_add(1 << 16);
    let result = inflate_into(input, limit, &mut output, want, &mut |_: &[u8]| {
        Err(deflate_error("prefix complete"))
    });
    if output.len() < want {
        result?;
    }
    output.truncate(want);
    Ok(output)
}

/// Inflate a raw RFC 1951 DEFLATE stream while periodically invoking
/// `progress` with the output produced so far. If `progress` returns an
/// error, inflation stops immediately and that error is returned.
pub(crate) fn inflate_raw_with_progress<F>(
    input: &[u8],
    max_output: usize,
    progress: &mut F,
) -> Result<Vec<u8>, Error>
where
    F: FnMut(&[u8]) -> Result<(), Error>,
{
    let mut output = Vec::new();
    inflate_into(input, max_output, &mut output, 1, progress)?;
    Ok(output)
}

/// `progress` is first called once the output holds `next_check` bytes.
fn inflate_into(
    input: &[u8],
    max_output: usize,
    output: &mut Vec<u8>,
    mut next_check: usize,
    progress: &mut dyn FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut reader = BitReader::new(input);
    loop {
        let final_block = reader.read_bits(1)?;
        let block_type = reader.read_bits(2)?;
        match block_type {
            0 => stored_block(&mut reader, output, max_output, &mut next_check, progress)?,
            1 => {
                let (literal_tree, distance_tree) = fixed_trees()?;
                decode_huffman_block(
                    &mut reader,
                    output,
                    max_output,
                    &literal_tree,
                    &distance_tree,
                    &mut next_check,
                    progress,
                )?;
            }
            2 => {
                let (literal_tree, distance_tree) = dynamic_trees(&mut reader)?;
                decode_huffman_block(
                    &mut reader,
                    output,
                    max_output,
                    &literal_tree,
                    &distance_tree,
                    &mut next_check,
                    progress,
                )?;
            }
            _ => return Err(deflate_error("reserved block type 3")),
        }
        if final_block == 1 {
            break;
        }
    }
    let trailing = reader.trailing_bytes();
    if !trailing.is_empty() {
        let allowed_zero_pad = trailing.len() == 1 && trailing[0] == 0;
        if !allowed_zero_pad {
            return Err(deflate_error("trailing bytes after final deflate block"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{inflate_raw, inflate_raw_prefix, inflate_raw_with_progress, lock_inflate};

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

    #[test]
    fn progress_callback_can_stop_inflation_early() {
        let len = 65_000usize;
        let mut compressed = vec![0x01];
        compressed.extend_from_slice(&(len as u16).to_le_bytes());
        compressed.extend_from_slice(&(!(len as u16)).to_le_bytes());
        compressed.extend_from_slice(&vec![0u8; len]);
        let mut max_seen = 0usize;
        let err = inflate_raw_with_progress(&compressed, 200_000, &mut |output| {
            max_seen = max_seen.max(output.len());
            if output.len() >= 1024 {
                Err(crate::error::Error::Parse("stop".to_string()))
            } else {
                Ok(())
            }
        })
        .expect_err("callback should stop inflation");
        assert!(err.to_string().contains("stop"));
        assert!(
            max_seen < 4096,
            "inflater kept producing past the callback stop: {max_seen}"
        );
    }

    #[test]
    fn inflate_lock_bounds_concurrent_inflight_work() {
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..4 {
            let active = Arc::clone(&active);
            let peak = Arc::clone(&peak);
            handles.push(std::thread::spawn(move || {
                let _guard = lock_inflate();
                let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(10));
                active.fetch_sub(1, Ordering::SeqCst);
            }));
        }
        for handle in handles {
            handle.join().expect("worker");
        }
        assert_eq!(peak.load(Ordering::SeqCst), 1);
    }
}
