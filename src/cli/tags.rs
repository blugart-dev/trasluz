//! `trasluz tags`: what a file says, element by element. For who has to know why
//! a file is as it is, and to be pasted in a message: what may say who the
//! patient is, is covered, and so is all that is not known not to.

use std::ffi::OsString;
use std::fmt::{Display, LowerExp, Write as _};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use crate::dicom::{CharacterSet, Content, Element, walk, with_file_header};
use crate::doctor::Language;
use crate::error::Error;
use crate::mcp::privacy_body_part_allowed;

use super::messages::{said, with_help};
use super::options::{parse_flag, shows_free_text, split_option};
use super::tone::harmless;

mod names;
mod words;

use names::{MAKERS, See, known};
use words::are_known;

const CHARACTER_SET: (u16, u16) = (0x0008, 0x0005);
const BODY_PART: (u16, u16) = (0x0018, 0x0015);
/// Longer than this, the rest of a text or of a list is only counted.
const MOST_CHARACTERS: usize = 200;
const MOST_NUMBERS: usize = 16;
/// The largest file that is read whole.
const MOST_BYTES: u64 = 2 << 30;
const COVERED: &str = "<covered>";
/// UIDs of the standard and of nobody: what kind of file and of image it is.
const OF_THE_STANDARD: &str = "1.2.840.10008.";

/// The VR that the file says or, if it does not, that of the standard.
fn vr_of(element: &Element<'_>) -> Option<[u8; 2]> {
    let of_standard = || known(element.tag).map(|(_, vr, ..)| **vr);
    match element.vr {
        // Whoever wrote the file did not know it either.
        None => of_standard(),
        Some(vr) if vr == *b"UN" => of_standard().or(Some(vr)),
        Some(vr) => Some(vr),
    }
}

/// How many bytes a number has, if there are only numbers in it.
fn number_size(vr: [u8; 2]) -> Option<usize> {
    match &vr {
        b"US" | b"SS" => Some(2),
        b"UL" | b"SL" | b"FL" | b"AT" => Some(4),
        b"FD" | b"SV" | b"UV" => Some(8),
        _ => None,
    }
}

/// With an exponent if it would have a long row of zeros.
fn real<T: Into<f64> + Copy + Display + LowerExp>(value: T) -> String {
    match value.into().abs() {
        size if size != 0.0 && size.is_finite() && !(1e-6..1e15).contains(&size) => {
            format!("{value:e}")
        }
        _ => value.to_string(),
    }
}

fn number(vr: [u8; 2], bytes: &[u8], is_big_endian: bool) -> String {
    let mut little = [0; 8];
    let size = bytes.len();
    for (at, byte) in bytes.iter().enumerate() {
        little[if is_big_endian { size - 1 - at } else { at }] = *byte;
    }
    let two = |from: usize| u16::from_le_bytes([little[from], little[from + 1]]);
    let four = [little[0], little[1], little[2], little[3]];
    match &vr {
        b"US" => two(0).to_string(),
        b"SS" => i16::from_le_bytes([little[0], little[1]]).to_string(),
        b"UL" => u32::from_le_bytes(four).to_string(),
        b"SL" => i32::from_le_bytes(four).to_string(),
        b"FL" => real(f32::from_le_bytes(four)),
        b"SV" => i64::from_le_bytes(little).to_string(),
        b"UV" => u64::from_le_bytes(little).to_string(),
        // Two numbers of two bytes, and not one of four.
        b"AT" if is_big_endian => format!("({:04X},{:04X})", two(2), two(0)),
        b"AT" => format!("({:04X},{:04X})", two(0), two(2)),
        _ => real(f64::from_le_bytes(little)),
    }
}

fn numbers(vr: [u8; 2], size: usize, value: &[u8], is_big_endian: bool) -> String {
    let count = value.len() / size;
    let mut out = value
        .chunks_exact(size)
        .take(MOST_NUMBERS)
        .map(|bytes| number(vr, bytes, is_big_endian))
        .collect::<Vec<_>>()
        .join("\\");
    if count > MOST_NUMBERS {
        let _ = write!(out, "\\… <{count} values>");
    }
    out
}

fn is_text(vr: [u8; 2]) -> bool {
    !matches!(
        &vr,
        b"OB" | b"OW" | b"OF" | b"OD" | b"OL" | b"OV" | b"UN" | b"SQ"
    )
}

fn shortened(text: &str) -> String {
    let text = harmless(text);
    let count = text.chars().count();
    if count <= MOST_CHARACTERS {
        return text;
    }
    let start: String = text.chars().take(MOST_CHARACTERS).collect();
    format!("{start}… <{count} characters>")
}

/// Whether the values of an element may be seen without asking for them.
fn is_open(element: &Element<'_>, vr: [u8; 2]) -> bool {
    matches!(known(element.tag), Some((_, theirs, _, See::Yes)) if **theirs == vr || number_size(vr).is_some())
}

/// Whether one value of a text may be. That it is of an element for codes is not
/// enough, as nobody knows what somebody has written there.
fn may_be_seen(element: &Element<'_>, vr: [u8; 2], value: &str) -> bool {
    let tag = element.tag;
    let all = |fits: fn(char) -> bool| value.chars().all(fits);
    if vr == *b"UI" {
        return value.starts_with(OF_THE_STANDARD) && all(|ch| ch.is_ascii_digit() || ch == '.');
    }
    // Whose the private elements of a block are.
    if tag.0 % 2 == 1 && matches!(tag.1, 0x0010..=0x00FF) {
        let value = value.to_ascii_uppercase();
        return are_known(&value) && MAKERS.iter().any(|maker| value.starts_with(maker));
    }
    if !is_open(element, vr) {
        return false;
    }
    match &vr {
        b"DS" | b"IS" => all(|ch| ch.is_ascii_digit() || " +-.eE".contains(ch)),
        _ if tag == BODY_PART => privacy_body_part_allowed(value),
        _ => are_known(value),
    }
}

struct Page<'a, W> {
    out: W,
    show_all: bool,
    covered: &'a mut usize,
    /// The one in force, and those of the items inside.
    sets: Vec<CharacterSet>,
}

impl<W: Write> Page<'_, W> {
    /// Of a value that is too long to be held, how much there is, if so much may
    /// be said of one that is not.
    fn long(&mut self, element: &Element<'_>, length: usize) -> String {
        let is_seen = match vr_of(element) {
            Some(vr) => !is_text(vr) || number_size(vr).is_some() && is_open(element, vr),
            None => false,
        };
        if self.show_all || is_seen {
            return format!("<{length} bytes>");
        }
        *self.covered += 1;
        COVERED.to_string()
    }

    fn value(&mut self, element: &Element<'_>, value: &[u8]) -> String {
        let bytes = || format!("<{} bytes>", value.len());
        if value.is_empty() {
            return "<empty>".to_string();
        }
        let mut cover = || {
            *self.covered += 1;
            COVERED.to_string()
        };
        let Some(vr) = vr_of(element) else {
            // Neither the file nor the standard say what it is.
            return if self.show_all { bytes() } else { cover() };
        };
        if let Some(size) = number_size(vr) {
            return match self.show_all || is_open(element, vr) {
                true => numbers(vr, size, value, element.is_big_endian),
                false => cover(),
            };
        }
        // Of images and of what is only for a program, how much there is.
        if !is_text(vr) {
            return bytes();
        }
        let set = self.sets.last().copied().unwrap_or_default();
        let text = set.decode_readable(value);
        if self.show_all {
            return shortened(&text);
        }
        // Each one of a list apart, as many have only one that is not known.
        let one = |value: &str| match may_be_seen(element, vr, value.trim()) {
            true => value.to_string(),
            false => COVERED.to_string(),
        };
        let seen: Vec<String> = text.split('\\').map(one).collect();
        if seen.iter().all(|value| value == COVERED) {
            return cover();
        }
        if seen.iter().any(|value| value == COVERED) {
            cover();
        }
        shortened(&seen.join("\\"))
    }

    fn line(&mut self, element: &Element<'_>) -> Result<(), Error> {
        let depth = element.depth;
        if self.sets.len() <= depth {
            let last = self.sets.last().copied().unwrap_or_default();
            self.sets.resize(depth + 1, last);
        }
        self.sets.truncate(depth + 1);
        let content = match element.content {
            Content::Item(number) => {
                // Each item begins with what is in force outside.
                if let Some(outside) = depth.checked_sub(1) {
                    self.sets[depth] = self.sets[outside];
                }
                let space = "  ".repeat(2 * depth - 1);
                return writeln!(self.out, "{space}{number}.").map_err(Error::Io);
            }
            Content::Value(value) => {
                if element.tag == CHARACTER_SET {
                    self.sets[depth] = CharacterSet::from_value(value);
                }
                self.value(element, value)
            }
            Content::Long(length) => self.long(element, length),
            Content::Sequence => String::new(),
            Content::Pieces { count, bytes } => format!("<{bytes} bytes in {count} pieces>"),
        };
        let (group, number) = element.tag;
        let vr = vr_of(element).unwrap_or(*b"--");
        let name = match known(element.tag) {
            Some((_, _, name, _)) => name,
            None if group % 2 == 1 => "Private",
            None => "Unknown",
        };
        let space = "    ".repeat(depth);
        let line = format!(
            "{space}({group:04X},{number:04X}) {} {name}: {content}",
            String::from_utf8_lossy(&vr)
        );
        writeln!(self.out, "{}", line.trim_end()).map_err(Error::Io)
    }
}

/// Writes them in `out`, and gives how many are covered.
fn write_tags(file: &[u8], show_all: bool, out: impl Write) -> (usize, Result<(), Error>) {
    let mut covered = 0;
    let mut page = Page {
        out,
        show_all,
        covered: &mut covered,
        sets: Vec::new(),
    };
    let is_sequence = |tag| matches!(known(tag), Some((_, b"SQ", ..)));
    let result = walk(file, &is_sequence, &mut |element| page.line(element));
    let result = page.out.flush().map_err(Error::Io).and(result);
    (covered, result)
}

/// `trasluz tags <file> [--show-free-text]`.
pub(super) fn command(args: &[OsString], lang: Language) -> Result<(), Error> {
    let texts = &lang.texts().cli;
    let needs_a_file = || with_help(lang, (texts.needs_a_file)("tags"));
    let (path, rest) = match args {
        [path, rest @ ..] if !path.to_string_lossy().starts_with("--") => (Path::new(path), rest),
        _ => return Err(needs_a_file()),
    };
    let mut show_all = false;
    for arg in rest {
        let (name, inline) = split_option(lang, &arg.to_string_lossy())?;
        if !shows_free_text(&name) {
            return Err(said((texts.no_such_option)(&format!("--{name}"))));
        }
        show_all = parse_flag(lang, &name, inline.as_deref())?;
    }
    if path.is_dir() {
        return Err(needs_a_file());
    }
    let lost = |error| Error::Io(error).with_path(path);
    if std::fs::metadata(path).map_err(lost)?.len() > MOST_BYTES {
        let too_large = io::Error::from(io::ErrorKind::FileTooLarge);
        return Err(lost(too_large));
    }
    let file = with_file_header(std::fs::read(path).map_err(lost)?);
    let (covered, result) = write_tags(&file, show_all, BufWriter::new(io::stdout().lock()));
    if covered > 0 {
        super::doctor::tell(&(texts.covered)(&lang.integer(covered)));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(tag: (u16, u16), vr: &[u8; 2], value: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(tag.0.to_le_bytes());
        out.extend(tag.1.to_le_bytes());
        out.extend(vr);
        if matches!(
            vr,
            b"SQ" | b"OB" | b"OW" | b"UN" | b"UT" | b"UC" | b"UR" | b"UV" | b"SV"
        ) {
            out.extend([0, 0]);
            out.extend((value.len() as u32).to_le_bytes());
        } else {
            out.extend((value.len() as u16).to_le_bytes());
        }
        out.extend(value);
        out
    }

    fn file(elements: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![0; 128];
        out.extend(b"DICM");
        out.extend(element((2, 0x10), b"UI", b"1.2.840.10008.1.2.1\0"));
        out.extend(elements.concat());
        out
    }

    fn lines(file: &[u8], show_all: bool) -> (usize, Vec<String>) {
        let mut out = Vec::new();
        let (covered, result) = write_tags(file, show_all, &mut out);
        result.unwrap();
        let text = String::from_utf8(out).unwrap();
        (covered, text.lines().map(str::to_string).collect())
    }

    /// Whatever the VR and the element are, a name is not seen unless it is
    /// known to be of the machine.
    #[test]
    fn a_name_is_never_seen_without_asking() {
        let vrs = [
            b"PN", b"LO", b"SH", b"CS", b"LT", b"ST", b"UT", b"UC", b"UR", b"AE", b"UN", b"DS",
            b"IS", b"DA", b"TM", b"DT", b"AS", b"UI", b"OB",
        ];
        let others = [(0x0009, 0x0010), (0x0009, 0x1001), (0x0077, 0x0077)];
        let tags: Vec<(u16, u16)> = (names::KNOWN.iter())
            .map(|(number, ..)| ((number >> 16) as u16, *number as u16))
            // Those of the header are read before.
            .filter(|tag| tag.0 > 2)
            .chain(others)
            .collect();
        for vr in vrs {
            for tag in &tags {
                for text in ["GARCIA JUANA", "GARCIA", "CT\\GARCIA "] {
                    let plain = element(*tag, vr, text.as_bytes());
                    let mut item = b"\xFE\xFF\x00\xE0".to_vec();
                    item.extend((plain.len() as u32).to_le_bytes());
                    item.extend(&plain);
                    let nested = element((0x0008, 0x1115), b"SQ", &item);
                    let (_, all) = lines(&file(&[plain, nested]), false);
                    assert!(
                        !all.iter().any(|line| line.contains("GARCIA")),
                        "{tag:04x?} {vr:?}: {all:?}"
                    );
                }
            }
        }
    }

    /// The rest of a list is still of use.
    #[test]
    fn only_what_is_not_known_of_a_list_is_covered() {
        let (covered, all) = lines(
            &file(&[element((8, 8), b"CS", b"ORIGINAL\\GARCIA\\M")]),
            false,
        );
        assert_eq!(all[1], "(0008,0008) CS ImageType: ORIGINAL\\<covered>\\M");
        assert_eq!(covered, 1);
    }

    #[test]
    fn numbers_are_read_as_their_vr_says() {
        for (vr, bytes, expected) in [
            (b"US", &[1, 2][..], "513"),
            (b"SS", &[0xFE, 0xFF], "-2"),
            (b"UL", &[1, 0, 1, 0], "65537"),
            (b"SL", &[0xFF, 0xFF, 0xFF, 0xFF], "-1"),
            (b"FL", &[0, 0, 0x20, 0x40], "2.5"),
            (b"FD", &[0, 0, 0, 0, 0, 0, 4, 0xC0], "-2.5"),
            (b"FL", &[1, 0, 0, 0], "1e-45"),
            (b"FL", &[0; 4], "0"),
            (b"AT", &[0x28, 0, 0x30, 0], "(0028,0030)"),
            (b"UV", &[1, 0, 0, 0, 1, 0, 0, 0], "4294967297"),
            (b"SV", &[0xFF; 8], "-1"),
        ] {
            assert_eq!(number(*vr, bytes, false), expected);
            let size = if vr == b"AT" { 2 } else { bytes.len() };
            let big: Vec<u8> = bytes
                .chunks(size)
                .flat_map(|part| part.iter().rev().copied())
                .collect();
            assert_eq!(number(*vr, &big, true), expected, "big");
        }
    }

    #[test]
    fn what_is_long_is_counted() {
        let many = [7, 0].repeat(300);
        let long = "CT ".repeat(166) + "CT";
        let (_, all) = lines(
            &file(&[
                element((0x0018, 0x1310), b"US", &many),
                element((0x0008, 0x0070), b"LO", long.as_bytes()),
                element((0x0028, 0x1055), b"LO", b""),
                element((0x7FE0, 0x0010), b"OW", &[0; 64]),
            ]),
            false,
        );
        assert!(all[1].ends_with("7\\… <300 values>"), "{}", all[1]);
        assert!(all[2].ends_with("CT… <500 characters>"), "{}", all[2]);
        assert_eq!(
            all[3..],
            [
                "(0028,1055) LO WindowCenterWidthExplanation: <empty>",
                "(7FE0,0010) OW PixelData: <64 bytes>"
            ]
        );
    }
}
