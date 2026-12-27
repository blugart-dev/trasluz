//! `trasluz tags`: all that a file says, in its order, and nothing of the
//! patient unless it is asked for.

mod common;

use std::path::Path;
use std::process::Output;

use common::cli::{dir_arg, trasluz};
use common::doctor::deflate_stored;
use common::pack::Packer;
use common::*;

const NAME: &[u8] = b"GARCIA^JUANA";
const LANGUAGES: [&str; 6] = ["en", "es", "fr", "de", "pt", "it"];

fn tags(path: &Path, more: &[&str]) -> Output {
    let mut args = vec!["tags".to_string(), dir_arg(path)];
    args.extend(more.iter().map(|one| one.to_string()));
    trasluz(&args)
}

fn lines(output: &Output) -> Vec<String> {
    let text = std::str::from_utf8(&output.stdout).expect("UTF-8");
    text.lines().map(str::to_string).collect()
}

/// The ways of writing the elements of a file.
#[derive(Clone, Copy, PartialEq)]
enum Written {
    Explicit,
    Implicit,
    BigEndian,
}

fn element(written: Written, tag: Tag, vr: &str, value: &[u8]) -> Vec<u8> {
    if written == Written::Implicit {
        return implicit_elem(tag, value);
    }
    let mut out = explicit_elem(tag, vr, value);
    if written == Written::BigEndian {
        out[..2].reverse();
        out[2..4].reverse();
        let is_long = matches!(vr, "SQ" | "OW");
        let size = if is_long { 8..12 } else { 6..8 };
        let value_at = size.end;
        out[size].reverse();
        if vr == "US" {
            out[value_at..].reverse();
        }
    }
    out
}

fn data_set(written: Written) -> Vec<u8> {
    let one = |tag, vr, value: &[u8]| element(written, tag, vr, value);
    let inside = [
        one((0x0008, 0x0100), "SH", b"CHEST"),
        one((0x0010, 0x0010), "PN", NAME),
    ]
    .concat();
    let mut item = item_defined(&inside);
    if written == Written::BigEndian {
        item[..2].reverse();
        item[2..4].reverse();
        item[4..8].reverse();
    }
    [
        one((0x0008, 0x0060), "CS", b"CT"),
        one((0x0008, 0x0070), "LO", b"SIEMENS"),
        one((0x0008, 0x1032), "SQ", &item),
        one((0x0010, 0x0010), "PN", NAME),
        one((0x0010, 0x0020), "LO", b""),
        one((0x0020, 0x000E), "UI", b"1.2.826.0.1.7"),
        one((0x0028, 0x0010), "US", &2_u16.to_le_bytes()),
        one((0x0028, 0x0030), "DS", b"0.5\\0.25"),
        one((0x7FE0, 0x0010), "OW", &[0; 8]),
    ]
    .concat()
}

fn file(syntax: &str, data_set: &[u8]) -> Vec<u8> {
    let mut out = file_meta(syntax);
    out.extend(data_set);
    out
}

fn usual() -> Vec<u8> {
    file(TS_EXPLICIT_LE, &data_set(Written::Explicit))
}

/// However the file is written, the same is said of it.
#[test]
fn all_is_listed_and_what_says_who_is_covered() {
    let expected = [
        "(0008,0060) CS Modality: CT",
        "(0008,0070) LO Manufacturer: SIEMENS",
        "(0008,1032) SQ ProcedureCodeSequence:",
        "  1.",
        "    (0008,0100) SH CodeValue: CHEST",
        "    (0010,0010) PN PatientName: GARCIA^JUANA",
        "(0010,0010) PN PatientName: GARCIA^JUANA",
        "(0010,0020) LO PatientID: <empty>",
        "(0020,000E) UI SeriesInstanceUID: 1.2.826.0.1.7",
        "(0028,0010) US Rows: 2",
        "(0028,0030) DS PixelSpacing: 0.5\\0.25",
        "(7FE0,0010) OW PixelData: <8 bytes>",
    ];
    let dir = TempDir::new("tags");
    let implicit = file(TS_IMPLICIT_LE, &data_set(Written::Implicit));
    let big_endian = file("1.2.840.10008.1.2.2", &data_set(Written::BigEndian));
    let deflated = deflate_stored(&data_set(Written::Explicit));
    let deflated = file("1.2.840.10008.1.2.1.99", &deflated);
    for (what, bytes) in [
        ("explicit", usual()),
        ("implicit", implicit),
        ("big endian", big_endian),
        ("deflated", deflated),
    ] {
        let path = dir.write("one.dcm", &bytes);
        let output = tags(&path, &["--show-free-text"]);
        assert!(output.status.success(), "{what}");
        assert!(output.stderr.is_empty(), "{what}");
        // After the two that say how it is written.
        assert_eq!(lines(&output)[2..], expected, "{what}");

        let output = tags(&path, &[]);
        assert!(output.status.success(), "{what}");
        let covered = lines(&output).split_off(2);
        assert_eq!(covered.len(), expected.len(), "{what}");
        let mut count = 0;
        for (got, whole) in covered.iter().zip(expected) {
            if let Some(name) = got.strip_suffix(": <covered>") {
                count += 1;
                assert!(whole.starts_with(name), "{what}: {got}");
            } else {
                assert_eq!(got, whole, "{what}");
            }
        }
        let all = covered.join("\n");
        for private in ["GARCIA", "1.2.826.0.1.7"] {
            assert!(!all.contains(private), "{what}: {all}");
        }
        for open in [
            expected[0],
            expected[1],
            expected[9],
            expected[10],
            expected[11],
        ] {
            assert!(covered.iter().any(|line| line == open), "{what}: {open}");
        }
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(said.contains(&format!(": {count}.")), "{what}: {said}");
        assert!(said.contains("--show-free-text"), "{what}: {said}");
    }
}

#[test]
fn a_broken_file_tells_what_is_before() {
    let dir = TempDir::new("tags-broken");
    let mut bytes = usual();
    bytes.truncate(bytes.len() - 5);
    let output = tags(&dir.write("cut.dcm", &bytes), &[]);
    assert_eq!(output.status.code(), Some(1));
    let all = lines(&output);
    assert!(all.last().unwrap().starts_with("(0028,0030)"), "{all:?}");
    assert!(!output.stderr.is_empty());
}

/// A deflated file is read in pieces: what is large is counted, what comes after
/// it is there, and so is what comes before any damage.
#[test]
fn a_deflated_file_is_read_to_its_end_or_to_where_it_is_broken() {
    const DEFLATED: &str = "1.2.840.10008.1.2.1.99";
    const SIZE: usize = 5 << 20;
    let dir = TempDir::new("tags-deflated");
    let large = |tag: Tag, vr: &str| {
        let mut out = tag_bytes(tag).to_vec();
        out.extend(vr.as_bytes());
        out.extend([0, 0]);
        out.extend((SIZE as u32).to_le_bytes());
        out
    };
    let whole = |after: &[u8]| {
        let mut data = Packer::new();
        data.bytes(&explicit_elem((0x0008, 0x0060), "CS", b"CT"));
        data.bytes(&large((0x0009, 0x1001), "OB")).fill(&[0], SIZE);
        data.bytes(&large((0x0020, 0x4000), "UT")).fill(b"A", SIZE);
        data.bytes(&explicit_elem((0x0028, 0x0010), "US", &[2, 0]));
        data.bytes(after);
        file(DEFLATED, &data.finish())
    };
    let expected = [
        "(0008,0060) CS Modality: CT",
        "(0009,1001) OB Private: <5242880 bytes>",
        "(0020,4000) UT ImageComments: <covered>",
        "(0028,0010) US Rows: 2",
    ];
    // After the two elements of the header.
    let told = |output: &Output| lines(output).split_off(2);

    // Some copies end with zeros.
    for after in [&[][..], &[0; 6], &[0; 9000]] {
        let output = tags(&dir.write("whole.dcm", &whole(after)), &[]);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(told(&output), expected);
    }
    let output = tags(&dir.write("a.dcm", &whole(&[])), &["--show-free-text"]);
    assert_eq!(
        told(&output)[2],
        "(0020,4000) UT ImageComments: <5242880 bytes>"
    );

    let mut zeros_and_more = [0; 9000];
    zeros_and_more[8999] = 1;
    let half = [&tag_bytes((0x0028, 0x0011))[..], b"US"].concat();
    for after in [&zeros_and_more[..], &half] {
        let output = tags(&dir.write("odd.dcm", &whole(after)), &[]);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(told(&output), expected);
        assert!(!output.stderr.is_empty());
    }
    // In the middle of the text.
    let mut cut = whole(&[]);
    cut.truncate(cut.len() * 3 / 4);
    let output = tags(&dir.write("cut.dcm", &cut), &[]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(told(&output), expected[..2]);
    assert!(!output.stderr.is_empty());
}

/// A text may have orders for the terminal in it.
#[test]
fn a_text_does_not_reach_the_terminal_as_an_order() {
    let dir = TempDir::new("tags-harmless");
    let evil = b"\x1b[2J\x1b]0;owned\x07 a\r\n(0010,0010) PN PatientName: OTHER";
    let evil = explicit_elem((0x0008, 0x103E), "LO", evil);
    let path = dir.write("evil.dcm", &file(TS_EXPLICIT_LE, &evil));
    let output = tags(&path, &["--show-free-text"]);
    assert!(output.status.success());
    let all = lines(&output);
    assert_eq!(all.len(), 3, "{all:?}");
    assert!(!all[2].chars().any(char::is_control), "{all:?}");
}

#[test]
fn it_needs_one_file() {
    let dir = TempDir::new("tags-needs");
    let folder = tags(dir.path(), &[]);
    let said = String::from_utf8_lossy(&folder.stderr);
    assert_eq!(folder.status.code(), Some(1));
    assert!(said.contains("needs one DICOM file"), "{said}");
    let none = trasluz(&["tags".to_string()]);
    assert_eq!(none.status.code(), Some(1));
    let notes = dir.write("notes.txt", b"these are only notes");
    let nowhere = dir.path().join("nowhere.dcm");
    let good = dir.write("one.dcm", &usual());
    for (path, more) in [
        (notes, &[][..]),
        (nowhere, &[]),
        (good, &["--show-everything"]),
    ] {
        let output = tags(&path, more);
        assert_eq!(output.status.code(), Some(1), "{}", path.display());
        assert!(output.stdout.is_empty() && !output.stderr.is_empty());
    }
}

#[test]
fn what_is_covered_is_said_in_each_language() {
    let dir = TempDir::new("tags-languages");
    let path = dir.write("one.dcm", &usual());
    let mut all: Vec<String> = LANGUAGES
        .map(|lang| String::from_utf8(tags(&path, &["--lang", lang]).stderr).unwrap())
        .to_vec();
    assert!(all.iter().all(|said| said.contains("--show-free-text")));
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 6);
}
