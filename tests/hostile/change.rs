//! What is done to a good file for it to be bad: at any byte, or knowing what is there.

use crate::chance::Chance;
use crate::common::*;

const NUMBERS: [u32; 24] = [
    0,
    1,
    2,
    3,
    7,
    8,
    9,
    15,
    16,
    17,
    32,
    64,
    127,
    128,
    255,
    256,
    0x7FFF,
    0x8000,
    0xFFFE,
    0xFFFF,
    0x0001_0000,
    0x7FFF_FFFF,
    0xFFFF_FFFE,
    0xFFFF_FFFF,
];

/// What is written where a number or a name should be.
const TEXTS: [&[u8]; 46] = [
    b"",
    b" ",
    b"\\",
    b"\\\\\\\\\\\\\\\\\\\\",
    b"0",
    b"-0",
    b"-1",
    b"1",
    b"2",
    b"65535",
    b"65536",
    b"2147483647",
    b"2147483648",
    b"-2147483648",
    b"4294967296",
    b"9223372036854775808",
    b"99999999999999999999",
    b"1e15",
    b"1e38",
    b"1e300",
    b"1e309",
    b"-1e309",
    b"1e-300",
    b"1e-320",
    b"0.0000001",
    b"0.1",
    b"nan",
    b"inf",
    b"-inf",
    b"1\\2",
    b"0\\0",
    b"0\\0\\0",
    b"1\\0\\0\\0\\1\\0",
    b"1\\0\\0\\1\\0\\0",
    b"nan\\nan\\nan\\nan\\nan\\nan",
    b"1e200\\1e200\\1e200\\1e200\\1e200\\1e200",
    b"1/2",
    b"99999999",
    b"20240230",
    b"246060.999999",
    b"\xE9\xFF\x80\x00\x1B$B\x30\x21\x1B",
    b"\\ISO 2022 IR 87\\ISO 2022 IR 149",
    b"ISO_IR 192",
    b"../../../../x",
    b"MONOCHROME1",
    b"PALETTE COLOR",
];

const VRS: [&str; 32] = [
    "AE", "AS", "AT", "CS", "DA", "DS", "DT", "FL", "FD", "IS", "LO", "LT", "OB", "OD", "OF", "OL",
    "OV", "OW", "PN", "SH", "SL", "SQ", "SS", "ST", "SV", "TM", "UC", "UI", "UL", "UN", "US", "UT",
];

/// Elements that the program reads.
const TAGS: [Tag; 62] = [
    (0x0002, 0x0010),
    (0x0004, 0x1220),
    (0x0004, 0x1430),
    (0x0004, 0x1500),
    (0x0008, 0x0005),
    (0x0008, 0x0008),
    (0x0008, 0x0016),
    (0x0008, 0x0018),
    (0x0008, 0x0022),
    (0x0008, 0x0032),
    (0x0008, 0x0060),
    (0x0008, 0x2218),
    (0x0010, 0x0010),
    (0x0010, 0x0020),
    (0x0010, 0x1030),
    (0x0018, 0x0050),
    (0x0018, 0x0088),
    (0x0018, 0x1060),
    (0x0018, 0x1120),
    (0x0018, 0x6011),
    (0x0018, 0x9087),
    (0x0018, 0x9089),
    (0x0019, 0x100A),
    (0x0020, 0x000D),
    (0x0020, 0x000E),
    (0x0020, 0x0012),
    (0x0020, 0x0013),
    (0x0020, 0x0032),
    (0x0020, 0x0037),
    (0x0020, 0x0052),
    (0x0020, 0x0100),
    (0x0020, 0x9157),
    (0x0020, 0x9221),
    (0x0020, 0x9222),
    (0x0028, 0x0002),
    (0x0028, 0x0004),
    (0x0028, 0x0006),
    (0x0028, 0x0008),
    (0x0028, 0x0010),
    (0x0028, 0x0011),
    (0x0028, 0x0030),
    (0x0028, 0x0034),
    (0x0028, 0x0100),
    (0x0028, 0x0101),
    (0x0028, 0x0102),
    (0x0028, 0x0103),
    (0x0028, 0x0120),
    (0x0028, 0x1050),
    (0x0028, 0x1051),
    (0x0028, 0x1052),
    (0x0028, 0x1053),
    (0x0028, 0x1101),
    (0x0028, 0x1201),
    (0x0028, 0x3010),
    (0x0029, 0x1010),
    (0x0054, 0x0016),
    (0x0054, 0x1001),
    (0x2005, 0x100E),
    (0x5200, 0x9229),
    (0x5200, 0x9230),
    (0x7FE0, 0x0001),
    (0x7FE0, 0x0010),
];

/// A small number, one of those where things change, or any.
fn number(chance: &mut Chance) -> u32 {
    match chance.below(4) {
        0 => chance.next() as u32,
        1 => chance.below(300) as u32,
        _ => *chance.pick(&NUMBERS),
    }
}

/// Where something begins and ends inside of `size` bytes, and more often short.
fn range(chance: &mut Chance, size: usize) -> (usize, usize) {
    let most = match chance.below(3) {
        0 => size,
        1 => 200,
        _ => 12,
    };
    let from = chance.below(size + 1);
    (from, (from + 1 + chance.below(most)).min(size))
}

/// Writes these over what there is, as far as it goes.
fn put(bytes: &mut [u8], at: usize, new: &[u8]) {
    for (old, new) in bytes.iter_mut().skip(at).zip(new) {
        *old = *new;
    }
}

/// Without knowing what it is. `other` lends some of its bytes.
pub fn anywhere(chance: &mut Chance, bytes: &mut Vec<u8>, other: &[u8]) {
    let size = bytes.len();
    let at = chance.below(size);
    match chance.below(12) {
        0 | 1 if size > 0 => bytes[at] ^= 1 << chance.below(8),
        2 if size > 0 => bytes[at] = *chance.pick(&[0, 1, 0x7F, 0x80, 0xD9, 0xFE, 0xFF]),
        3 if size > 0 => bytes[at] = chance.next() as u8,
        4 => {
            let wide = number(chance);
            let new = match chance.below(4) {
                0 => (wide as u16).to_le_bytes().to_vec(),
                1 => (wide as u16).to_be_bytes().to_vec(),
                2 => wide.to_le_bytes().to_vec(),
                _ => wide.to_be_bytes().to_vec(),
            };
            put(bytes, at, &new);
        }
        5 => bytes.truncate(at),
        6 => {
            let (from, to) = range(chance, size);
            bytes.drain(from..to);
        }
        7 => {
            let (from, to) = range(chance, size);
            let again = bytes[from..to].repeat(1 + chance.below(3));
            let at = chance.below(size + 1);
            bytes.splice(at..at, again);
        }
        8 => {
            let count = 1 + chance.below(40);
            let new = match chance.below(3) {
                0 => vec![0; count],
                1 => vec![0xFF; count],
                _ => chance.bytes(count),
            };
            bytes.splice(at..at, new);
        }
        9 => {
            let (from, to) = range(chance, other.len());
            let new = other[from..to].to_vec();
            match chance.one_in(2) {
                true => put(bytes, at, &new),
                false => drop(bytes.splice(at..at, new)),
            }
        }
        10 => {
            let (from, to) = range(chance, size);
            let new = chance.next() as u8;
            bytes[from..to].fill(new);
        }
        _ if size > 0 => bytes[at] = bytes[at].wrapping_add(*chance.pick(&[1, 0xFF])),
        _ => bytes.push(chance.next() as u8),
    }
}

/// How the data set of a file is written.
#[derive(Clone, Copy)]
struct Written {
    implicit: bool,
    big: bool,
}

impl Written {
    fn short(self, bytes: &[u8], at: usize) -> Option<u16> {
        let two = [*bytes.get(at)?, *bytes.get(at + 1)?];
        Some(match self.big {
            true => u16::from_be_bytes(two),
            false => u16::from_le_bytes(two),
        })
    }

    fn long(self, bytes: &[u8], at: usize) -> Option<usize> {
        let [a, b] = [self.short(bytes, at)?, self.short(bytes, at + 2)?].map(usize::from);
        Some(if self.big { a << 16 | b } else { b << 16 | a })
    }

    fn of_short(self, value: u16) -> [u8; 2] {
        match self.big {
            true => value.to_be_bytes(),
            false => value.to_le_bytes(),
        }
    }

    fn of_long(self, value: u32) -> [u8; 4] {
        match self.big {
            true => value.to_be_bytes(),
            false => value.to_le_bytes(),
        }
    }
}

/// An element, or an item of a sequence.
#[derive(Clone, Copy)]
struct Part {
    tag: Tag,
    at: usize,
    /// If it is written.
    vr: Option<usize>,
    length: usize,
    /// Of how many bytes its length is.
    wide: usize,
    value: usize,
    end: usize,
}

const OPEN: usize = 0xFFFF_FFFF;

/// Those from `at` to `end`, with what is inside them. It stops at what it does not
/// understand.
fn parts(bytes: &[u8], mut at: usize, end: usize, how: Written, depth: usize) -> Vec<Part> {
    let mut all = Vec::new();
    while at + 8 <= end && all.len() < 4000 {
        let head = (how.short(bytes, at), how.short(bytes, at + 2));
        let (Some(group), Some(element)) = head else {
            break;
        };
        let tag = (group, element);
        let how = match group {
            0x0002 => Written {
                implicit: false,
                big: false,
            },
            _ => how,
        };
        let named = group != 0xFFFE && !how.implicit;
        let vr = &bytes[at + 4..at + 6];
        let long = LONG_VRS.iter().any(|one| one.as_bytes() == vr);
        let (length, wide) = match (named, long) {
            (true, true) => (at + 8, 4),
            (true, false) => (at + 6, 2),
            (false, _) => (at + 4, 4),
        };
        let size = match wide {
            2 => how.short(bytes, length).map(usize::from),
            _ => how.long(bytes, length),
        };
        let Some(size) = size else { break };
        let value = length + wide;
        let is_open = size == OPEN;
        let last = if is_open {
            end
        } else {
            value.saturating_add(size)
        };
        if last > end || value > end {
            break;
        }
        let holds = group == 0xFFFE && element == 0xE000 || named && vr == b"SQ" || is_open;
        let mut part = Part {
            tag,
            at,
            vr: named.then_some(at + 4),
            length,
            wide,
            value,
            end: last,
        };
        let place = all.len();
        all.push(part);
        // To look for the end of what goes this deep would use up the stack here.
        if is_open && depth >= 30 {
            break;
        }
        if holds && depth < 8 && tag != TAG_PIXEL_DATA || is_open {
            let inside = parts(bytes, value, last, how, depth + 1);
            if is_open {
                // Up to where it is closed.
                part.end = inside.last().map_or(value, |one| one.end);
                all[place] = part;
            }
            all.extend(inside);
        }
        at = part.end;
        if matches!(tag, TAG_ITEM_DELIM | TAG_SEQ_DELIM) {
            break;
        }
    }
    all
}

/// How this file is written, by its transfer syntax.
fn written(bytes: &[u8]) -> Written {
    let head = &bytes[..bytes.len().min(400)];
    let says = |uid: &str| {
        let uid = pad_even(uid.as_bytes().to_vec(), 0);
        head.windows(uid.len()).any(|one| one == uid)
    };
    Written {
        implicit: says("1.2.840.10008.1.2\0"),
        big: says("1.2.840.10008.1.2.2"),
    }
}

fn wrapped(part: &[u8], how: Written, depth: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..depth {
        out.extend(how.of_short(0x0040));
        out.extend(how.of_short(0xA730));
        if !how.implicit {
            out.extend(b"SQ\0\0");
        }
        out.extend([0xFF; 4]);
        out.extend(how.of_short(0xFFFE));
        out.extend(how.of_short(0xE000));
        out.extend([0xFF; 4]);
    }
    out.extend(part);
    for _ in 0..depth {
        for last in [0xE00D, 0xE0DD] {
            out.extend(how.of_short(0xFFFE));
            out.extend(how.of_short(last));
            out.extend([0; 4]);
        }
    }
    out
}

/// One element of a DICOM file: its tag, its type, its length or its value.
pub fn an_element(chance: &mut Chance, bytes: &mut Vec<u8>) {
    let how = written(bytes);
    let all = match bytes.get(128..132) == Some(b"DICM") {
        true => parts(bytes, 132, bytes.len(), how, 0),
        false => parts(bytes, 0, bytes.len(), how, 0),
    };
    if all.is_empty() {
        return;
    }
    let part = *chance.pick(&all);
    let size = part.end - part.value;
    match chance.below(12) {
        0 => {
            let new = match chance.below(3) {
                0 => number(chance),
                1 => (size as u32)
                    .wrapping_add(chance.below(5) as u32)
                    .wrapping_sub(2),
                _ => (bytes.len() - part.value) as u32,
            };
            match part.wide {
                2 => put(bytes, part.length, &how.of_short(new as u16)),
                _ => put(bytes, part.length, &how.of_long(new)),
            }
        }
        1 => {
            if let Some(at) = part.vr {
                put(bytes, at, chance.pick(&VRS).as_bytes());
            }
        }
        2 => {
            let tag = match chance.one_in(4) {
                true => *chance.pick(&[TAG_ITEM, TAG_ITEM_DELIM, TAG_SEQ_DELIM]),
                false => *chance.pick(&TAGS),
            };
            put(bytes, part.at, &how.of_short(tag.0));
            put(bytes, part.at + 2, &how.of_short(tag.1));
        }
        3 => drop(bytes.drain(part.at..part.end)),
        4 => {
            let again = bytes[part.at..part.end].to_vec();
            let times = match again.len() {
                0..100 if chance.one_in(4) => 1 + chance.below(3000),
                _ => 1,
            };
            let to = chance.pick(&all).at;
            bytes.splice(to..to, again.repeat(times));
        }
        5 => {
            let depth = match chance.below(3) {
                0 => 1 + chance.below(4),
                1 => 1 + chance.below(100),
                _ => 1 + chance.below(6000),
            };
            let new = wrapped(&bytes[part.at..part.end], how, depth);
            bytes.splice(part.at..part.end, new);
        }
        6 if size > 0 => {
            // Of a part that is not there.
            let from = part.value + chance.below(size);
            bytes.drain(from..part.end);
        }
        _ => value(chance, bytes, part, how),
    }
}

/// Another value, and its length says so nearly always.
fn value(chance: &mut Chance, bytes: &mut Vec<u8>, part: Part, how: Written) {
    let vr = part.vr.map(|at| [bytes[at], bytes[at + 1]]);
    let size = part.end - part.value;
    let new = match (vr.as_ref().map(|vr| &vr[..]), size) {
        (Some(b"US" | b"SS" | b"AT"), 2..) => {
            let count = size / 2;
            let one = chance.below(count);
            let mut old = bytes[part.value..part.end].to_vec();
            put(&mut old, 2 * one, &how.of_short(number(chance) as u16));
            old
        }
        (Some(b"UL" | b"SL" | b"FL"), 4..) => how.of_long(number(chance)).to_vec(),
        (Some(b"FD"), 8..) => {
            let wrong = [f64::NAN, f64::INFINITY, 0.0, -1.0, 1e300, 1e-300, 1e15];
            let new = chance.pick(&wrong).to_bits();
            let halves = [(new >> 32) as u32, new as u32].map(|half| how.of_long(half));
            match how.big {
                true => halves.concat(),
                false => [halves[1], halves[0]].concat(),
            }
        }
        (Some(b"OB" | b"OW" | b"UN" | b"SQ"), _) => {
            let mut old = bytes[part.value..part.end].to_vec();
            anywhere(chance, &mut old, bytes);
            old
        }
        (None, 2) => how.of_short(number(chance) as u16).to_vec(),
        (None, 4) if chance.one_in(2) => how.of_long(number(chance)).to_vec(),
        _ if chance.one_in(12) => {
            let one = *chance.pick(&[&b"A"[..], b"9", b"1\\", b"\xE9", b"\\"]);
            one.repeat(1 + chance.below(30_000 / one.len()))
        }
        _ => chance.pick(&TEXTS).to_vec(),
    };
    let new = match chance.one_in(8) {
        true => new,
        false => pad_even(new, b' '),
    };
    let size = new.len();
    bytes.splice(part.value..part.end, new);
    match part.wide {
        2 => put(bytes, part.length, &how.of_short(size as u16)),
        _ => put(bytes, part.length, &how.of_long(size as u32)),
    }
}

/// Where each segment of a JPEG, JPEG-LS or JPEG 2000 stream starts.
fn markers(stream: &[u8]) -> Vec<usize> {
    let known = |byte: u8| matches!(byte, 0x4F..=0x64 | 0x90..=0x93 | 0xC0..=0xFE);
    (0..stream.len().saturating_sub(1))
        .filter(|&at| stream[at] == 0xFF && known(stream[at + 1]))
        .collect()
}

/// Where the data of a stream begin: after the last header, or the table of an RLE one.
fn data_of(stream: &[u8], all: &[usize]) -> Option<usize> {
    if all.first() != Some(&0) {
        return Some(64);
    }
    let last = |marker: u8| all.iter().rfind(|&&at| stream[at + 1] == marker);
    let after_scan = |&at: &usize| Some(at + 2 + usize::from(*stream.get(at + 3)?));
    match last(0x93) {
        Some(at) => Some(at + 2),
        None => last(0xDA).and_then(after_scan),
    }
}

/// A JPEG 2000 stream says how long its last tile is. If it does not any more, it would
/// go no further than that: here it says that it reaches the end.
fn to_the_end(stream: &mut [u8]) {
    let tiles = |at: &usize| stream[*at + 1] == 0x90;
    if let Some(at) = markers(stream).into_iter().rfind(tiles) {
        put(stream, at + 6, &[0; 4]);
    }
}

/// A stream of a codec: its markers, what their segments say, its data or any byte.
pub fn a_stream(chance: &mut Chance, stream: &mut Vec<u8>, other: &[u8]) {
    let all = markers(stream);
    let data = data_of(stream, &all).filter(|&at| at < stream.len());
    if let Some(from) = data.filter(|_| chance.one_in(3)) {
        if chance.one_in(8) {
            // Thousands of times the same byte: little to read that can be much to do.
            let same = *chance.pick(&[0, 0x01, 0x55, 0x80, 0x88, 0xC0, 0xFE, 0xFF]);
            stream.truncate(from);
            stream.resize(from + 1 + chance.below(70_000), same);
            if all.first() == Some(&0) {
                stream.extend([0xFF, 0xD9]);
            }
        }
        for _ in 0..1 + chance.below(6) {
            // The last two are the marker of the end.
            let at = from + chance.below((stream.len() - from).saturating_sub(2).max(1));
            stream[at] = chance.next() as u8 & if chance.one_in(8) { 0xFF } else { 0x7F };
        }
        return to_the_end(stream);
    }
    // An RLE one has a table of 16 numbers.
    if all.first() != Some(&0) && stream.len() > 64 && chance.one_in(3) {
        let new = match chance.one_in(2) {
            true => number(chance),
            false => chance.below(stream.len() + 4) as u32,
        };
        return put(stream, 4 * chance.below(16), &new.to_le_bytes());
    }
    if all.is_empty() || chance.one_in(3) {
        return anywhere(chance, stream, other);
    }
    let at = *chance.pick(&all);
    let length = stream.get(at + 2..at + 4);
    let size = length.map_or(0, |two| usize::from(u16::from_be_bytes([two[0], two[1]])));
    let end = (at + 2 + size).min(stream.len());
    match chance.below(8) {
        0 => {
            let codes = [
                0x4F, 0x51, 0x52, 0x53, 0x55, 0x57, 0x5C, 0x5D, 0x5E, 0x5F, 0x60, 0x90, 0x91, 0x92,
                0x93, 0xC0, 0xC1, 0xC2, 0xC3, 0xC4, 0xCC, 0xD0, 0xD8, 0xD9, 0xDA, 0xDB, 0xDD, 0xEE,
                0xF7, 0xF8, 0xFE,
            ];
            put(stream, at + 1, &[*chance.pick(&codes)]);
        }
        1 => put(stream, at + 2, &(number(chance) as u16).to_be_bytes()),
        2 => drop(stream.drain(at..end)),
        3 => {
            let again = stream[at..end].to_vec();
            let to = *chance.pick(&all);
            stream.splice(to..to, again);
        }
        // Most of what matters is in some bytes of a segment.
        4 | 5 if end > at + 4 => {
            let byte = at + 4 + chance.below(end - at - 4);
            stream[byte] = number(chance) as u8;
        }
        6 if end > at + 6 => {
            let place = at + 4 + chance.below(end - at - 5);
            let new = match chance.one_in(2) {
                true => (number(chance) as u16).to_be_bytes().to_vec(),
                false => number(chance).to_be_bytes().to_vec(),
            };
            put(stream, place, &new);
        }
        _ => anywhere(chance, stream, other),
    }
    if chance.one_in(2) {
        to_the_end(stream);
    }
}

/// The compressed frames of a file, and the rest as it was.
pub fn a_frame(chance: &mut Chance, bytes: &mut Vec<u8>, other: &[u8]) {
    let how = written(bytes);
    let all = parts(bytes, 132, bytes.len(), how, 0);
    let pixels = all.iter().rposition(|part| part.tag == TAG_PIXEL_DATA);
    let frames: Vec<&Part> = all[pixels.unwrap_or(all.len())..]
        .iter()
        .filter(|part| part.tag == TAG_ITEM && part.end > part.value)
        .collect();
    // Where they start may be in the first one.
    let Some(part) = frames.last().filter(|_| !frames.is_empty()) else {
        return anywhere(chance, bytes, other);
    };
    let part = match chance.one_in(12) {
        true => **chance.pick(&frames),
        false => **part,
    };
    let mut stream = bytes[part.value..part.end].to_vec();
    for _ in 0..1 + chance.below(3) {
        a_stream(chance, &mut stream, other);
    }
    if !chance.one_in(12) {
        stream = pad_even(stream, 0);
    }
    if chance.one_in(16) {
        // As if somebody had cut the file there.
        bytes.truncate(part.value);
        bytes.extend(stream);
        return;
    }
    put(bytes, part.length, &how.of_long(stream.len() as u32));
    bytes.splice(part.value..part.end, stream);
}

/// Another size, that the file and its streams agree on: a few bytes that say they are a
/// very large image. If only one of them said it, nothing would be read.
pub fn a_size(chance: &mut Chance, bytes: &mut [u8]) {
    const SIDES: [u16; 14] = [
        1, 2, 7, 9, 17, 64, 255, 256, 1000, 4096, 5000, 8192, 0x7FFF, 0xFFFF,
    ];
    let how = written(bytes);
    let all = parts(bytes, 132, bytes.len(), how, 0);
    let [rows, cols] = [(); 2].map(|()| *chance.pick(&SIDES));
    for part in all.iter().filter(|part| part.end - part.value == 2) {
        match part.tag {
            TAG_ROWS => put(bytes, part.value, &how.of_short(rows)),
            TAG_COLS => put(bytes, part.value, &how.of_short(cols)),
            _ => {}
        }
    }
    let one_tile = !chance.one_in(4);
    for part in all.iter().filter(|part| part.tag == TAG_ITEM) {
        let stream = &mut bytes[part.value..part.end];
        for at in markers(stream) {
            match stream[at + 1] {
                0xC0 | 0xC1 | 0xC3 | 0xF7 => {
                    put(stream, at + 5, &rows.to_be_bytes());
                    put(stream, at + 7, &cols.to_be_bytes());
                }
                // Its place is at 0, and its tiles are as large if there is only one.
                0x51 => {
                    let size = [cols, rows].map(|side| u32::from(side).to_be_bytes());
                    put(stream, at + 6, &size.concat());
                    put(stream, at + 14, &[0; 8]);
                    if one_tile {
                        put(stream, at + 22, &size.concat());
                        put(stream, at + 30, &[0; 8]);
                    }
                }
                _ => {}
            }
        }
    }
}

/// What a ZIP says of its files, and of where it says it.
pub fn a_zip(chance: &mut Chance, bytes: &mut Vec<u8>, other: &[u8]) {
    let is_head = |four: &[u8]| {
        matches!(
            four,
            b"PK\x01\x02" | b"PK\x03\x04" | b"PK\x05\x06" | b"PK\x06\x06" | b"PK\x06\x07"
        )
    };
    let heads: Vec<usize> = (0..bytes.len().saturating_sub(4))
        .filter(|&at| is_head(&bytes[at..at + 4]))
        .collect();
    if heads.is_empty() || chance.one_in(4) {
        return anywhere(chance, bytes, other);
    }
    // The last ones say where all the others are.
    let at = match chance.one_in(3) {
        true => heads[heads.len() - 1],
        false => *chance.pick(&heads),
    };
    let field = at + 4 + 2 * chance.below(21);
    match chance.one_in(2) {
        true => put(bytes, field, &(number(chance) as u16).to_le_bytes()),
        false => {
            let new = match chance.one_in(2) {
                true => number(chance),
                false => *chance.pick(&heads) as u32,
            };
            put(bytes, field, &new.to_le_bytes());
        }
    }
}

/// How many things are done to a file: nearly always few.
pub fn times(chance: &mut Chance) -> usize {
    match chance.below(8) {
        0..4 => 1,
        4..7 => 2 + chance.below(3),
        _ => 5 + chance.below(20),
    }
}

/// A file with something wrong, or with many things.
pub fn a_file(chance: &mut Chance, bytes: &mut Vec<u8>, other: &[u8]) {
    for _ in 0..times(chance) {
        // One that has grown very much has enough.
        if bytes.len() > 4 << 20 {
            break;
        }
        match chance.below(8) {
            0..2 => anywhere(chance, bytes, other),
            2..4 => a_frame(chance, bytes, other),
            _ => an_element(chance, bytes),
        }
    }
}
