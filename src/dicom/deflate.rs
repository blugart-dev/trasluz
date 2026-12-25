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

    fn refill(&mut self) {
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

struct Huffman {
    count: [u16; MAX_BITS + 1],
    symbols: Vec<u16>,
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
        Ok(Self { count, symbols })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, Error> {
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
        return Err(deflate_error(format!(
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
        return Err(deflate_error(format!(
            "decompressed dataset exceeds the configured memory budget limit of {limit} bytes"
        )));
    }
    for _ in 0..length {
        let index = output.len() - distance;
        output.push(output[index]);
        if output.len() >= *next_check {
            progress(output)?;
            *next_check = output.len().saturating_add(64);
        }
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
        return Err(deflate_error(format!(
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
#[cfg(test)]
pub(crate) fn inflate_raw(input: &[u8], max_output: usize) -> Result<Vec<u8>, Error> {
    inflate_raw_with_progress(input, max_output, &mut |_| Ok(()))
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
    let mut reader = BitReader::new(input);
    let mut output = Vec::new();
    let mut next_check = 1usize;
    loop {
        let final_block = reader.read_bits(1)?;
        let block_type = reader.read_bits(2)?;
        match block_type {
            0 => stored_block(
                &mut reader,
                &mut output,
                max_output,
                &mut next_check,
                progress,
            )?,
            1 => {
                let (literal_tree, distance_tree) = fixed_trees()?;
                decode_huffman_block(
                    &mut reader,
                    &mut output,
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
                    &mut output,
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
    Ok(output)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{inflate_raw, inflate_raw_with_progress, lock_inflate};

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
