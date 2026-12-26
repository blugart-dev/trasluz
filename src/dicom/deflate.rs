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
                    let size = self.position + self.buffer.len() - self.at;
                    if !matches!(rest, [] | [0]) && !is_gzip_end(rest, size) {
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

/// What a gzip file has after its data, a checksum and the size, that some
/// programs leave in a deflated DICOM file.
fn is_gzip_end(rest: &[u8], size: usize) -> bool {
    let said = (size as u32).to_le_bytes();
    let after = rest.get(4..).and_then(|rest| rest.strip_prefix(&said));
    matches!(after, Some([] | [0]))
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
mod tests;
