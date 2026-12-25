use crate::error::Error;

use super::api::parse_part10_fields;
use super::primitives::*;
use super::sequences::{checked_item_len, peek_tag, read_u32, skip_value_after_header};
use super::tags::*;
use super::types::Header;

const TAG_DIRECTORY_RECORD_SEQUENCE: Tag = (0x0004, 0x1220);
const TAG_REFERENCED_FILE_ID: Tag = (0x0004, 0x1500);
const TAG_RECORD_IN_USE: Tag = (0x0004, 0x1410);
const TAG_RECORD_TYPE: Tag = (0x0004, 0x1430);
const MAX_DIRECTORY_RECORDS: usize = 100_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DicomDirRecord {
    pub(crate) record_type: Option<String>,
    pub(crate) referenced_file_id: Option<Vec<String>>,
    pub(crate) in_use: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DicomDir {
    pub(crate) records: Vec<DicomDirRecord>,
}

fn parse_record_value(
    record: &mut DicomDirRecord,
    header: &Header,
    value: &[u8],
) -> Result<(), Error> {
    match header.tag {
        TAG_RECORD_TYPE => {
            let text = decode_text(value)?;
            let record_type = text
                .split('\\')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_uppercase();
            if !record_type.is_empty() {
                record.record_type = Some(record_type);
            }
        }
        TAG_REFERENCED_FILE_ID => {
            let text = decode_text(value)?;
            let components: Vec<String> = text
                .split('\\')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(ToOwned::to_owned)
                .collect();
            if !components.is_empty() {
                record.referenced_file_id = Some(components);
            }
        }
        TAG_RECORD_IN_USE if value.len() == 2 => {
            record.in_use = header.order.u16([value[0], value[1]]) != 0;
        }
        _ => {}
    }
    Ok(())
}

fn parse_item_defined(
    data: &[u8],
    start: usize,
    end: usize,
    implicit: bool,
    order: ByteOrder,
    depth: usize,
) -> Result<DicomDirRecord, Error> {
    let mut record = DicomDirRecord {
        record_type: None,
        referenced_file_id: None,
        in_use: true,
    };
    let mut pos = start;
    while pos < end {
        let header = read_header(data, &mut pos, end, !implicit, order)?;
        if header.tag.0 == 0xFFFE {
            return Err(parse_error(
                "unexpected delimiter item inside a defined-length DICOMDIR record",
            ));
        }
        if header.length == UNDEFINED_LENGTH {
            skip_value_after_header(data, &mut pos, end, implicit, depth + 1, &header)?;
            continue;
        }
        let len = checked_item_len(header.length, "DICOMDIR element")?;
        let value = read_bytes(data, &mut pos, len, end)?;
        parse_record_value(&mut record, &header, value)?;
    }
    if pos != end {
        return Err(parse_error(
            "DICOMDIR record elements do not fill the declared item length",
        ));
    }
    Ok(record)
}

fn parse_item_undefined(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    implicit: bool,
    order: ByteOrder,
    depth: usize,
) -> Result<DicomDirRecord, Error> {
    let mut record = DicomDirRecord {
        record_type: None,
        referenced_file_id: None,
        in_use: true,
    };
    loop {
        if *pos >= bound {
            return Err(parse_error(
                "unterminated undefined-length DICOMDIR record: missing item delimiter",
            ));
        }
        if bound.saturating_sub(*pos) < 8 {
            return Err(parse_error("truncated undefined-length DICOMDIR record"));
        }
        let tag = peek_tag(data, *pos, bound, order)?;
        if tag == TAG_ITEM_DELIM {
            let _ = read_tag(data, pos, bound, order)?;
            let length = read_u32(data, pos, bound, order)?;
            if length != 0 {
                return Err(parse_error(
                    "DICOMDIR item delimiter (FFFE,E00D) must have length 0",
                ));
            }
            return Ok(record);
        }
        if tag == TAG_ITEM {
            return Err(parse_error(
                "unexpected item tag inside an undefined-length DICOMDIR record",
            ));
        }
        if tag == TAG_SEQ_DELIM {
            return Err(parse_error(
                "unexpected sequence delimiter inside a DICOMDIR record",
            ));
        }
        let header = read_header(data, pos, bound, !implicit, order)?;
        if header.tag.0 == 0xFFFE {
            return Err(parse_error("unexpected delimiter inside DICOMDIR record"));
        }
        if header.length == UNDEFINED_LENGTH {
            skip_value_after_header(data, pos, bound, implicit, depth + 1, &header)?;
            continue;
        }
        let len = checked_item_len(header.length, "DICOMDIR element")?;
        let value = read_bytes(data, pos, len, bound)?;
        parse_record_value(&mut record, &header, value)?;
    }
}

fn parse_records(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    header: &Header,
    implicit: bool,
    order: ByteOrder,
) -> Result<Vec<DicomDirRecord>, Error> {
    let undefined = header.length == UNDEFINED_LENGTH;
    let seq_end = if undefined {
        bound
    } else {
        let len = checked_item_len(header.length, "Directory Record Sequence")?;
        let end = pos
            .checked_add(len)
            .ok_or_else(|| parse_error("Directory Record Sequence length overflow"))?;
        if end > bound {
            return Err(parse_error(
                "Directory Record Sequence exceeds enclosing dataset bounds",
            ));
        }
        end
    };
    let mut records = Vec::new();
    loop {
        if *pos == seq_end && !undefined {
            break;
        }
        if *pos > seq_end || seq_end.saturating_sub(*pos) < 8 {
            return Err(parse_error(
                "truncated DICOMDIR Directory Record Sequence item header",
            ));
        }
        let tag = peek_tag(data, *pos, seq_end, order)?;
        if tag == TAG_SEQ_DELIM {
            let _ = read_tag(data, pos, seq_end, order)?;
            let length = read_u32(data, pos, seq_end, order)?;
            if !undefined {
                return Err(parse_error(
                    "sequence delimiter inside defined-length Directory Record Sequence",
                ));
            }
            if length != 0 {
                return Err(parse_error(
                    "Directory Record Sequence delimiter must have length 0",
                ));
            }
            break;
        }
        if tag != TAG_ITEM {
            return Err(parse_error(
                "expected DICOMDIR directory record item (FFFE,E000)",
            ));
        }
        let _ = read_tag(data, pos, seq_end, order)?;
        let item_len = read_u32(data, pos, seq_end, order)?;
        if records.len() >= MAX_DIRECTORY_RECORDS {
            return Err(Error::over_limit(
                "DICOMDIR directory record count exceeds the safety limit",
            ));
        }
        let record = if item_len == UNDEFINED_LENGTH {
            parse_item_undefined(data, pos, seq_end, implicit, order, 1)?
        } else {
            let len = checked_item_len(item_len, "DICOMDIR record")?;
            let end = pos
                .checked_add(len)
                .ok_or_else(|| parse_error("DICOMDIR record length overflow"))?;
            if end > seq_end {
                return Err(parse_error(
                    "DICOMDIR record exceeds enclosing sequence bounds",
                ));
            }
            let record = parse_item_defined(data, *pos, end, implicit, order, 1)?;
            *pos = end;
            record
        };
        records.push(record);
        if undefined && *pos == seq_end {
            return Err(parse_error(
                "unterminated undefined-length Directory Record Sequence",
            ));
        }
    }
    if !undefined && *pos != seq_end {
        return Err(parse_error(
            "DICOMDIR sequence items do not fill the declared length",
        ));
    }
    Ok(records)
}

/// Parse the DICOMDIR directory record sequence and return referenced file
/// identifiers. Patient identity fields are intentionally ignored.
pub(crate) fn parse_dicomdir(data: &[u8]) -> Result<DicomDir, Error> {
    let budget = configured_decode_memory_budget()?;
    let parsed = parse_part10_fields(data, budget)?;
    let implicit = parsed.transfer_syntax == super::types::TransferSyntax::ImplicitVrLittleEndian;
    let order = parsed.transfer_syntax.byte_order();
    let dataset = parsed.dataset.as_ref();
    let mut pos = parsed.dataset_start;
    let bound = dataset.len();
    let mut records = None;
    while pos < bound {
        let header = read_header(dataset, &mut pos, bound, !implicit, order)?;
        if header.tag.0 == 0xFFFE {
            return Err(parse_error("unexpected delimiter at top level of DICOMDIR"));
        }
        if header.tag == TAG_DIRECTORY_RECORD_SEQUENCE {
            if records.is_some() {
                return Err(parse_error(
                    "duplicate Directory Record Sequence in DICOMDIR",
                ));
            }
            records = Some(parse_records(
                dataset, &mut pos, bound, &header, implicit, order,
            )?);
            continue;
        }
        skip_value_after_header(dataset, &mut pos, bound, implicit, 1, &header)?;
    }
    let records =
        records.ok_or_else(|| parse_error("DICOMDIR has no Directory Record Sequence"))?;
    Ok(DicomDir { records })
}
