//! DEFLATE (RFC 1951), to write: what was already said not long ago is told by
//! where it is, and the rest with fewer bits the more often it comes.
//!
//! Each block has its own codes, and goes with repetitions, without them, or as
//! it is if nothing makes it smaller: so nothing grows by more than some bytes.
//! The fixed codes of the standard are not used: they would only help in tiny
//! files.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// How far back a repetition may be.
const WINDOW: usize = 1 << 15;
/// The shortest repetition that is looked for. The standard allows 3: with 4 the
/// search is simpler, and images come out about as small.
const SHORTEST: usize = 4;
const LONGEST: usize = 258;
/// From this distance on, one of the shortest ones takes more than it saves.
const FAR: usize = 4096;
/// Repetitions that are tried in each place.
const TRIES: usize = 24;
/// One this long is taken without looking at whether the next byte has a better one.
const GOOD: usize = 32;
/// Parts in each block.
const PARTS: usize = 1 << 15;
/// The most that a block without compression holds.
const MOST_STORED: usize = 0xFFFF;

const HASH_BITS: u32 = 15;
const NONE: u32 = u32::MAX;

const END: usize = 256;
const LITERALS: usize = 286;
const DISTANCES: usize = 30;
/// The longest code that the standard allows, and that of the codes of the lengths.
const LONGEST_CODE: u8 = 15;
const LONGEST_SMALL_CODE: u8 = 7;
/// In which order the lengths of the small codes are written.
const SMALL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// From the lowest bit up.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    held: u64,
    count: u32,
}

impl Bits {
    /// Up to 32 bits.
    fn put(&mut self, value: u32, count: u32) {
        self.held |= u64::from(value) << self.count;
        self.count += count;
        if self.count >= 32 {
            self.out
                .extend_from_slice(&(self.held as u32).to_le_bytes());
            self.held >>= 32;
            self.count -= 32;
        }
    }

    /// As it is, from a whole byte on, in blocks. With nothing in it, it is only
    /// a way to get to a whole byte.
    fn put_stored(&mut self, data: &[u8]) {
        let mut rest = data;
        loop {
            let (part, after) = rest.split_at(rest.len().min(MOST_STORED));
            self.put(0, 3);
            let bytes = self.count.div_ceil(8) as usize;
            self.out
                .extend_from_slice(&self.held.to_le_bytes()[..bytes]);
            (self.held, self.count) = (0, 0);
            let size = part.len() as u16;
            self.out.extend_from_slice(&size.to_le_bytes());
            self.out.extend_from_slice(&(!size).to_le_bytes());
            self.out.extend_from_slice(part);
            if after.is_empty() {
                return;
            }
            rest = after;
        }
    }
}

/// A byte, or a repetition if it has a length.
#[derive(Clone, Copy)]
struct Part {
    length: u16,
    /// The byte, or how far back it is.
    value: u16,
}

impl Part {
    fn byte(byte: u8) -> Self {
        Self {
            length: 0,
            value: byte.into(),
        }
    }
}

/// A symbol, how many bits come after it, and them.
type Symbol = (usize, u32, u32);

fn length_symbol(length: usize) -> Symbol {
    let past = length - 3;
    if length == LONGEST {
        return (285, 0, 0);
    }
    if past < 8 {
        return (257 + past, 0, 0);
    }
    let extra = past.ilog2() - 2;
    let symbol = 261 + 4 * extra as usize + (past >> extra & 3);
    (symbol, extra, (past & ((1 << extra) - 1)) as u32)
}

fn distance_symbol(distance: usize) -> Symbol {
    let past = distance - 1;
    if past < 4 {
        return (past, 0, 0);
    }
    let extra = past.ilog2() - 1;
    let symbol = 2 + 2 * extra as usize + (past >> extra & 1);
    (symbol, extra, (past & ((1 << extra) - 1)) as u32)
}

/// How long the code of each symbol is, by how many times it comes. There are
/// always two codes or more, as not all programs take one alone.
fn code_lengths(counts: &[u32], longest: u8) -> Vec<u8> {
    let mut counts = counts.to_vec();
    for at in 0..2 {
        if counts.iter().filter(|count| **count > 0).count() < 2 {
            counts[at] = counts[at].max(1);
        }
    }
    loop {
        let lengths = shortest_lengths(&counts);
        if lengths.iter().all(|length| *length <= longest) {
            return lengths;
        }
        // Closer to each other, their codes are too.
        for count in counts.iter_mut().filter(|count| **count > 0) {
            *count = *count / 2 + 1;
        }
    }
}

/// Of Huffman.
fn shortest_lengths(counts: &[u32]) -> Vec<u8> {
    let mut heap: BinaryHeap<_> = (counts.iter().enumerate())
        .filter(|(_, count)| **count > 0)
        .map(|(symbol, count)| Reverse((u64::from(*count), symbol)))
        .collect();
    // The symbols, and after them each pair in the order that it was made.
    let mut parents = vec![0; counts.len()];
    while let (Some(Reverse(one)), Some(Reverse(other))) = (heap.pop(), heap.pop()) {
        let pair = parents.len();
        parents.push(0);
        parents[one.1] = pair;
        parents[other.1] = pair;
        heap.push(Reverse((one.0 + other.0, pair)));
        if heap.len() == 1 {
            break;
        }
    }
    let mut depths = vec![0u8; parents.len()];
    for at in (0..parents.len() - 1).rev() {
        if at >= counts.len() || counts[at] > 0 {
            depths[at] = depths[parents[at]].saturating_add(1);
        }
    }
    depths.truncate(counts.len());
    depths
}

/// The code of each symbol as it is written, from its lowest bit up, and its length.
fn codes(lengths: &[u8]) -> Vec<(u32, u32)> {
    let mut next = [0u32; LONGEST_CODE as usize + 2];
    for length in lengths.iter().filter(|length| **length > 0) {
        next[usize::from(*length) + 1] += 1;
    }
    for length in 1..next.len() {
        next[length] = (next[length] + next[length - 1]) << 1;
    }
    (lengths.iter())
        .map(|&length| {
            if length == 0 {
                return (0, 0);
            }
            let code = &mut next[usize::from(length)];
            *code += 1;
            let length = u32::from(length);
            ((*code - 1).reverse_bits() >> (32 - length), length)
        })
        .collect()
}

/// The lengths of the codes, with those that repeat told together.
fn told_lengths(lengths: &[u8]) -> Vec<Symbol> {
    let mut told = Vec::new();
    for run in lengths.chunk_by(|one, other| one == other) {
        let symbol = usize::from(run[0]);
        let mut left = run.len();
        if symbol == 0 {
            while left >= 3 {
                let some = left.min(138);
                told.push(match some {
                    ..=10 => (17, 3, some as u32 - 3),
                    _ => (18, 7, some as u32 - 11),
                });
                left -= some;
            }
        } else {
            told.push((symbol, 0, 0));
            left -= 1;
            while left >= 3 {
                let some = left.min(6);
                told.push((16, 2, some as u32 - 3));
                left -= some;
            }
        }
        told.extend(std::iter::repeat_n((symbol, 0, 0), left));
    }
    told
}

fn bits_of(counts: &[u32], lengths: &[u8]) -> u64 {
    (counts.iter().zip(lengths))
        .map(|(count, length)| u64::from(*count) * u64::from(*length))
        .sum()
}

/// How many are left without the zeros at the end.
fn used(lengths: &[u8]) -> usize {
    lengths.len() - lengths.iter().rev().take_while(|one| **one == 0).count()
}

/// The codes of a block, and how many bits it takes with them.
struct Coded {
    /// Of the literals and lengths, and of the distances.
    lengths: [Vec<u8>; 2],
    /// The lengths of the codes as they are told, and those of their own codes.
    told: Vec<Symbol>,
    small: Vec<u8>,
    size: u64,
}

impl Coded {
    fn of(parts: impl Iterator<Item = Part>) -> Self {
        let mut literals = [0u32; LITERALS];
        let mut distances = [0u32; DISTANCES];
        literals[END] = 1;
        let mut extra = 0u64;
        for part in parts {
            if part.length == 0 {
                literals[usize::from(part.value)] += 1;
                continue;
            }
            let length = length_symbol(usize::from(part.length));
            let distance = distance_symbol(usize::from(part.value));
            literals[length.0] += 1;
            distances[distance.0] += 1;
            extra += u64::from(length.1 + distance.1);
        }
        let mut lengths =
            [&literals[..], &distances[..]].map(|one| code_lengths(one, LONGEST_CODE));
        extra += bits_of(&literals, &lengths[0]) + bits_of(&distances, &lengths[1]);
        for some in &mut lengths {
            some.truncate(used(some));
        }
        let told = told_lengths(&lengths.concat());
        let mut counts = [0u32; SMALL_ORDER.len()];
        for (symbol, more, _) in &told {
            counts[*symbol] += 1;
            extra += u64::from(*more);
        }
        let small = code_lengths(&counts, LONGEST_SMALL_CODE);
        let size = 17 + 3 * Self::small_count(&small) as u64 + extra + bits_of(&counts, &small);
        Self {
            lengths,
            told,
            small,
            size,
        }
    }

    /// How many of the small codes are told.
    fn small_count(small: &[u8]) -> usize {
        used(&SMALL_ORDER.map(|symbol| small[symbol])).max(4)
    }

    /// Not as the last block.
    fn put(&self, bits: &mut Bits, parts: impl Iterator<Item = Part>) {
        let [literals, distances] = &self.lengths;
        let small_count = Self::small_count(&self.small);
        bits.put(0b100, 3);
        bits.put(literals.len() as u32 - 257, 5);
        bits.put(distances.len() as u32 - 1, 5);
        bits.put(small_count as u32 - 4, 4);
        for symbol in &SMALL_ORDER[..small_count] {
            bits.put(self.small[*symbol].into(), 3);
        }
        let mut put = |codes: &[(u32, u32)], (symbol, count, more): Symbol| {
            let (code, length) = codes[symbol];
            bits.put(code | more << length, length + count);
        };
        let small = codes(&self.small);
        for symbol in &self.told {
            put(&small, *symbol);
        }
        let (literals, distances) = (codes(literals), codes(distances));
        for part in parts {
            let value = usize::from(part.value);
            if part.length == 0 {
                put(&literals, (value, 0, 0));
            } else {
                put(&literals, length_symbol(usize::from(part.length)));
                put(&distances, distance_symbol(value));
            }
        }
        put(&literals, (END, 0, 0));
    }
}

/// The parts of a block, that together are `data`: in the way that takes the
/// least. In an image with noise, it is often better to tell no repetition.
fn put_block(bits: &mut Bits, parts: &[Part], data: &[u8]) {
    let parts = || parts.iter().copied();
    let bytes = || data.iter().map(|byte| Part::byte(*byte));
    let (with, without) = (Coded::of(parts()), Coded::of(bytes()));
    let stored = 8 * (data.len() + 5 * data.len().div_ceil(MOST_STORED)) as u64;
    if stored <= with.size.min(without.size) {
        bits.put_stored(data);
    } else if without.size < with.size {
        without.put(bits, bytes());
    } else {
        with.put(bits, parts());
    }
}

/// Where the same bytes were before.
struct Finder<'a> {
    data: &'a [u8],
    /// The last place of each hash of four bytes, and of each place the one before
    /// it with the same hash.
    last: Vec<u32>,
    before: Vec<u32>,
    /// The places before this one are in the lists.
    known: usize,
}

impl<'a> Finder<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            last: vec![NONE; 1 << HASH_BITS],
            before: vec![NONE; WINDOW],
            known: 0,
        }
    }

    fn hash(&self, at: usize) -> Option<usize> {
        let bytes = self.data.get(at..)?.first_chunk()?;
        let mixed = u32::from_le_bytes(*bytes).wrapping_mul(0x9E37_79B1);
        Some((mixed >> (32 - HASH_BITS)) as usize)
    }

    /// How long the longest repetition from here is, and how far back. 0 if there is none.
    fn look(&mut self, at: usize) -> (usize, usize) {
        while self.known < at {
            if let Some(hash) = self.hash(self.known) {
                self.before[self.known % WINDOW] = self.last[hash];
                self.last[hash] = self.known as u32;
            }
            self.known += 1;
        }
        let Some(hash) = self.hash(at) else {
            return (0, 0);
        };
        let here = &self.data[at..self.data.len().min(at + LONGEST)];
        let mut best = (SHORTEST - 1, 0);
        let mut there = self.last[hash];
        for _ in 0..TRIES {
            // Those that are too far are also those that the list has lost.
            if there == NONE || at - there as usize > WINDOW {
                break;
            }
            let distance = at - there as usize;
            let old = &self.data[there as usize..];
            if old[best.0] == here[best.0] {
                let length = alike(here, old);
                if length > best.0 && (length > SHORTEST || distance <= FAR) {
                    best = (length, distance);
                    if length == here.len() {
                        break;
                    }
                }
            }
            there = self.before[there as usize % WINDOW];
        }
        if best.1 == 0 { (0, 0) } else { best }
    }
}

/// How many bytes are the same from the beginning. The second one is not shorter.
fn alike(one: &[u8], other: &[u8]) -> usize {
    let (eights, _) = one.as_chunks::<8>();
    let (others, _) = other.as_chunks::<8>();
    for (at, (a, b)) in eights.iter().zip(others).enumerate() {
        let differ = u64::from_le_bytes(*a) ^ u64::from_le_bytes(*b);
        if differ != 0 {
            return 8 * at + differ.trailing_zeros() as usize / 8;
        }
    }
    let start = 8 * eights.len();
    let same = (one[start..].iter().zip(&other[start..])).take_while(|(a, b)| a == b);
    start + same.count()
}

/// Blocks with all the data, none of which is the last one, up to a whole byte.
pub(super) fn squeeze(data: &[u8]) -> Vec<u8> {
    let mut bits = Bits::default();
    let mut finder = Finder::new(data);
    let mut parts = Vec::with_capacity(PARTS);
    let (mut at, mut begun) = (0, 0);
    let mut found = finder.look(0);
    while at < data.len() {
        // If the next byte has a longer one, this goes alone.
        let next = (found.0 < GOOD).then(|| finder.look(at + 1));
        if found.0 > 0 && next.is_none_or(|next| next.0 <= found.0) {
            parts.push(Part {
                length: found.0 as u16,
                value: found.1 as u16,
            });
            at += found.0;
            found = finder.look(at);
        } else {
            parts.push(Part::byte(data[at]));
            at += 1;
            found = next.unwrap_or((0, 0));
        }
        if parts.len() == PARTS {
            put_block(&mut bits, &parts, &data[begun..at]);
            parts.clear();
            begun = at;
        }
    }
    if !parts.is_empty() {
        put_block(&mut bits, &parts, &data[begun..]);
    }
    bits.put_stored(&[]);
    bits.out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dicom::inflate_raw;

    fn noise(count: usize, mut state: u32) -> Vec<u8> {
        std::iter::repeat_with(|| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        })
        .take(count)
        .collect()
    }

    /// Goes there and back, and says how large it was.
    fn size(data: &[u8]) -> usize {
        let mut out = squeeze(data);
        let size = out.len();
        out.extend([3, 0]);
        assert!(
            inflate_raw(&out, data.len()).unwrap() == data,
            "{}",
            data.len()
        );
        size
    }

    #[test]
    fn what_is_read_back_is_what_was_written() {
        for count in (0..70usize).chain([257, 258, 259, 300, 65_535, 65_536, 200_000]) {
            // It grows by the blocks of what goes as it is, and by the one at the end.
            let blocks = count.div_ceil(PARTS) + 1;
            assert!(size(&noise(count, 1)) <= count + 5 * blocks, "{count}");
            assert!(size(&vec![9; count]) <= 30 + count / 200, "{count}");
            let steps: Vec<u8> = (0..count).map(|at| (at / 7) as u8).collect();
            size(&steps);
            // Four values: two bits each, but one of them has to be longer to leave a
            // code for the end of the block.
            let four: Vec<u8> = noise(count, 2).iter().map(|one| one % 4 * 50).collect();
            assert!(size(&four) <= 60 + count * 29 / 100, "{count}");
        }
    }

    /// Pieces of noise, runs and what was said before, one after another, of sizes
    /// around those where something changes.
    #[test]
    fn any_mixture_is_read_back_as_it_was() {
        const SIZES: [usize; 12] = [1, 2, 3, 4, 5, 32, 258, 259, 4096, 32_767, 32_768, 40_000];
        let mut state = 11u32;
        let mut below = |count: usize| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as usize % count
        };
        for case in 0..120 {
            let mut data: Vec<u8> = Vec::new();
            for _ in 0..1 + below(12) {
                let count = SIZES[below(SIZES.len())];
                match below(4) {
                    0 => data.extend(noise(count, case)),
                    1 => data.extend(vec![below(256) as u8; count]),
                    2 => {
                        let few = 1 + below(5) as u8;
                        data.extend(noise(count, case).iter().map(|one| one % few));
                    }
                    _ => {
                        let from = below(data.len() + 1);
                        let to = data.len().min(from + count);
                        data.extend_from_within(from..to);
                    }
                }
            }
            assert!(size(&data) <= data.len() + 5 * (data.len() / PARTS + 2));
        }
    }

    #[test]
    fn it_looks_as_far_back_as_can_be_told() {
        let once = noise(WINDOW, 5);
        let twice = [&once[..], &once[..]].concat();
        assert!(size(&twice) < WINDOW + 1000);
        // One byte further, and it cannot be told.
        let apart = [&once[..], &[0], &once[..]].concat();
        assert!(size(&apart) > 2 * WINDOW);
    }

    #[test]
    fn every_length_and_distance_has_its_symbol() {
        let limits = |symbol: fn(usize) -> Symbol, from: usize, to: usize| {
            let mut next = from;
            let mut last = symbol(from).0;
            for value in from..=to {
                let (code, extra, more) = symbol(value);
                if code != last {
                    assert_eq!((code, more), (last + 1, 0), "{value}");
                    (last, next) = (code, value);
                }
                assert_eq!(more as usize, value - next);
                assert!(more < 1 << extra);
            }
            last
        };
        assert_eq!(limits(length_symbol, 3, LONGEST), 285);
        assert_eq!(limits(distance_symbol, 1, WINDOW), 29);
        // Some of the table of the standard.
        assert_eq!(length_symbol(10), (264, 0, 0));
        assert_eq!(length_symbol(11), (265, 1, 0));
        assert_eq!(length_symbol(257), (284, 5, 30));
        assert_eq!(distance_symbol(24_577), (29, 13, 0));
    }

    #[test]
    fn no_code_is_longer_than_allowed_and_none_is_wasted() {
        // Of Fibonacci: what makes the longest codes.
        let mut counts = vec![1u32, 1];
        while counts.len() < 40 {
            counts.push(counts[counts.len() - 1] + counts[counts.len() - 2]);
        }
        assert!(shortest_lengths(&counts).iter().any(|one| *one > 30));
        for (counts, longest) in [
            (&counts[..], LONGEST_CODE),
            (&counts[..19], LONGEST_SMALL_CODE),
            (&[0, 0, 5][..], LONGEST_CODE),
            (&[0; 30][..], LONGEST_CODE),
            (&[1; 286][..], LONGEST_CODE),
        ] {
            let lengths = code_lengths(counts, longest);
            let taken: f64 = (lengths.iter().filter(|one| **one > 0))
                .map(|one| 0.5f64.powi(i32::from(*one)))
                .sum();
            assert_eq!(taken, 1.0, "{lengths:?}");
            assert!(lengths.iter().all(|one| *one <= longest));
            assert!((counts.iter().zip(&lengths)).all(|(count, one)| *count == 0 || *one > 0));
        }
    }
}
