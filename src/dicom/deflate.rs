//! Bounded raw DEFLATE (RFC 1951) decompressor for Deflated Explicit VR
//! Little Endian datasets and ZIP entries. No zlib/gzip wrapper is used.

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

    /// Drops the rest of the byte being read, and gives back those after it.
    fn rewind_to_byte(&mut self) {
        self.next_byte -= (self.count / 8) as usize;
        self.bits = 0;
        self.count = 0;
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

/// The most that a match reaches back.
const WINDOW: usize = 32 * 1024;
/// What is inflated at once; less at the start, as often only that is wanted.
const STEP: usize = 64 * 1024;
const FIRST_STEP: usize = 512;
/// Deflate never makes data smaller than about 1/1032 of its size.
pub(crate) const MAX_RATIO: usize = 1032;

/// Where the next bytes come from.
enum Block {
    /// The header of the next block, if there is one.
    Next,
    /// Bytes left of a stored block.
    Stored(usize),
    Codes(Box<(Huffman, Huffman)>),
}

/// Called with everything that is inflated, in order.
type Watch<'a> = Box<dyn FnMut(&[u8]) + 'a>;

/// Reads a raw RFC 1951 DEFLATE stream from start to end, and holds little
/// more than its window whatever the size of what comes out.
pub(crate) struct Inflater<'a> {
    reader: BitReader<'a>,
    block: Block,
    last_block: bool,
    ended: bool,
    /// Found after the bytes that are still to be read.
    error: Option<Error>,
    /// The window, then what has not been read yet.
    buffer: Vec<u8>,
    /// Where in `buffer` the reader is.
    at: usize,
    position: usize,
    /// Bytes that may still come out.
    room: usize,
    limit: Limit,
    watch: Option<Watch<'a>>,
}

/// The most that may come out of a stream.
#[derive(Clone, Copy)]
enum Limit {
    Budget(usize),
    /// It says to have this size, so with more it is damaged.
    Size(usize),
}

impl Limit {
    fn error(self) -> Error {
        match self {
            Self::Budget(limit) => Error::over_limit(format!(
                "decompressed dataset exceeds the configured memory budget limit of {limit} bytes"
            )),
            Self::Size(size) => deflate_error(format!("over the {size} bytes that it should have")),
        }
    }
}

impl<'a> Inflater<'a> {
    /// Fails once more than `limit` bytes come out.
    pub(crate) fn new(input: &'a [u8], limit: usize) -> Self {
        Self {
            reader: BitReader::new(input),
            block: Block::Next,
            last_block: false,
            ended: false,
            error: None,
            buffer: Vec::new(),
            at: 0,
            position: 0,
            room: limit,
            limit: Limit::Budget(limit),
            watch: None,
        }
    }

    /// For a stream that says to hold `size` bytes. `watch` is given all.
    pub(crate) fn watched(input: &'a [u8], size: usize, watch: impl FnMut(&[u8]) + 'a) -> Self {
        Self {
            limit: Limit::Size(size),
            watch: Some(Box::new(watch)),
            ..Self::new(input, size)
        }
    }

    /// Bytes that it says to hold, if it does.
    pub(crate) fn size(&self) -> Option<usize> {
        match self.limit {
            Limit::Budget(_) => None,
            Limit::Size(size) => Some(size),
        }
    }

    /// Bytes read so far.
    pub(crate) fn position(&self) -> usize {
        self.position
    }

    /// The last bytes read, up to a window of them.
    pub(crate) fn behind(&self) -> &[u8] {
        &self.buffer[..self.at]
    }

    /// The next bytes, without reading them: `want` or more, or all that are
    /// left. `want` must be small, as they are held.
    pub(crate) fn ahead(&mut self, want: usize) -> Result<&[u8], Error> {
        if self.buffer.len() - self.at < want && !self.ended {
            self.inflate(want);
        }
        if self.buffer.len() - self.at < want
            && let Some(error) = self.error.take()
        {
            return Err(error);
        }
        Ok(&self.buffer[self.at..])
    }

    /// Reads `count` bytes that `ahead` has given.
    pub(crate) fn advance(&mut self, count: usize) {
        self.at += count;
        self.position += count;
    }

    /// Gives the next `count` bytes to `sink`, in pieces whose size is a
    /// multiple of 8 except for the last one. Returns how many there were.
    pub(crate) fn read(
        &mut self,
        count: usize,
        mut sink: impl FnMut(&[u8]),
    ) -> Result<usize, Error> {
        let mut left = count;
        while left > 0 {
            let ahead = self.ahead(left.min(8))?;
            let piece = match ahead.len().min(left) {
                0 => break,
                all if all == left || all < 8 => all,
                some => some / 8 * 8,
            };
            sink(&ahead[..piece]);
            self.advance(piece);
            left -= piece;
        }
        Ok(count - left)
    }

    pub(crate) fn skip(&mut self, count: usize) -> Result<usize, Error> {
        self.read(count, |_| {})
    }

    /// Inflates until there are `want` bytes ahead, or more.
    fn inflate(&mut self, want: usize) {
        if self.at > WINDOW + STEP {
            self.buffer.drain(..self.at - WINDOW);
            self.at = WINDOW;
        }
        let seen = self.buffer.len();
        let step = self.position.clamp(FIRST_STEP, STEP);
        let result = self.fill(self.at + want.max(step));
        if let Some(watch) = &mut self.watch {
            watch(&self.buffer[seen..]);
        }
        if let Err(error) = result {
            self.error = Some(error);
            self.ended = true;
        }
    }

    /// Goes on until the buffer has `target` bytes or the stream ends.
    fn fill(&mut self, target: usize) -> Result<(), Error> {
        while self.buffer.len() < target && !self.ended {
            let done = match &mut self.block {
                Block::Next if self.last_block => {
                    self.reader.rewind_to_byte();
                    let rest = &self.reader.data[self.reader.next_byte..];
                    if !matches!(rest, [] | [0]) {
                        return Err(deflate_error("trailing bytes after final deflate block"));
                    }
                    self.ended = true;
                    false
                }
                Block::Next => {
                    self.next_block()?;
                    false
                }
                Block::Stored(left) => {
                    let rest = &self.reader.data[self.reader.next_byte..];
                    let count = (*left).min(rest.len()).min(target - self.buffer.len());
                    self.buffer.extend_from_slice(&rest[..count]);
                    self.reader.next_byte += count;
                    self.room -= count;
                    *left -= count;
                    if *left > 0 && count == rest.len() {
                        return Err(deflate_error("truncated deflate stream"));
                    }
                    *left == 0
                }
                Block::Codes(trees) => {
                    let mut output = Output {
                        bytes: &mut self.buffer,
                        room: &mut self.room,
                        limit: self.limit,
                    };
                    decode_codes(&mut self.reader, trees, &mut output, target)?
                }
            };
            if done {
                self.block = Block::Next;
            }
        }
        Ok(())
    }

    fn next_block(&mut self) -> Result<(), Error> {
        self.last_block = self.reader.read_bits(1)? == 1;
        self.block = match self.reader.read_bits(2)? {
            0 => {
                self.reader.align_to_byte();
                let length = self.reader.read_bits(16)?;
                let complement = self.reader.read_bits(16)?;
                if length ^ complement != 0xFFFF {
                    return Err(deflate_error("stored block length complement mismatch"));
                }
                if length as usize > self.room {
                    return Err(self.limit.error());
                }
                self.reader.rewind_to_byte();
                Block::Stored(length as usize)
            }
            1 => Block::Codes(Box::new(fixed_trees()?)),
            2 => Block::Codes(Box::new(dynamic_trees(&mut self.reader)?)),
            _ => return Err(deflate_error("reserved block type 3")),
        };
        Ok(())
    }
}

struct Output<'a> {
    bytes: &'a mut Vec<u8>,
    room: &'a mut usize,
    limit: Limit,
}

impl Output<'_> {
    #[inline]
    fn take_room(&mut self, count: usize) -> Result<(), Error> {
        *self.room = self
            .room
            .checked_sub(count)
            .ok_or_else(|| self.limit.error())?;
        Ok(())
    }

    fn copy_match(&mut self, distance: usize, length: usize) -> Result<(), Error> {
        let start = self
            .bytes
            .len()
            .checked_sub(distance)
            .ok_or_else(|| deflate_error("invalid match distance"))?;
        self.take_room(length)?;
        // A match may repeat what it has just written.
        let mut left = length;
        while left > 0 {
            let count = left.min(self.bytes.len() - start);
            self.bytes.extend_from_within(start..start + count);
            left -= count;
        }
        Ok(())
    }
}

/// Decodes until the output has `target` bytes. Returns whether the block has
/// ended.
fn decode_codes(
    reader: &mut BitReader<'_>,
    (literal_tree, distance_tree): &(Huffman, Huffman),
    output: &mut Output<'_>,
    target: usize,
) -> Result<bool, Error> {
    while output.bytes.len() < target {
        let symbol = literal_tree.decode(reader)?;
        match symbol {
            0..=255 => {
                output.take_room(1)?;
                output.bytes.push(symbol as u8);
            }
            256 => return Ok(true),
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
                output.copy_match(distance, length)?;
            }
            _ => return Err(deflate_error("reserved literal/length symbol")),
        }
    }
    Ok(false)
}

/// Inflate a raw RFC 1951 DEFLATE stream, failing before output exceeds
/// `max_output` bytes.
pub(crate) fn inflate_raw(input: &[u8], max_output: usize) -> Result<Vec<u8>, Error> {
    let mut output = Vec::with_capacity(max_output.min(input.len().saturating_mul(MAX_RATIO)));
    let mut inflater = Inflater::new(input, max_output);
    inflater.read(usize::MAX, |piece| output.extend_from_slice(piece))?;
    Ok(output)
}

/// At least the first `want` bytes of a raw DEFLATE stream, or everything it
/// holds if shorter. `input` may be cut anywhere after the bytes needed.
pub(crate) fn inflate_raw_prefix(input: &[u8], want: usize) -> Result<Vec<u8>, Error> {
    let mut inflater = Inflater::new(input, want.saturating_add(STEP));
    let prefix = inflater.ahead(want)?;
    Ok(prefix[..prefix.len().min(want)].to_vec())
}

#[cfg(test)]
mod tests {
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
}
