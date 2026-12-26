use std::sync::Arc;

use super::tags::{
    ByteOrder, DECODE_MEMORY_ENV_VARS, DEFAULT_DECODE_MEMORY_BUDGET_BYTES, MAX_TEXT_VALUES,
    TAG_CINE_RATE, TAG_FRAME_TIME, TAG_META_TS_UID, TAG_RECOMMENDED_FRAME_RATE, Tag,
    UNDEFINED_LENGTH,
};
use super::types::Header;
use crate::error::Error;

pub(super) fn parse_error(message: impl Into<String>) -> Error {
    Error::Parse(message.into())
}

pub(crate) fn configured_decode_memory_budget() -> Result<usize, Error> {
    for name in DECODE_MEMORY_ENV_VARS {
        let Ok(text) = std::env::var(name) else {
            continue;
        };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let megabytes: u64 = trimmed.parse().map_err(|_| {
            parse_error(format!(
                "invalid {name} value '{trimmed}'; expected a positive integer number of MiB"
            ))
        })?;
        if megabytes == 0 {
            return Err(parse_error(format!(
                "invalid {name} value '{trimmed}'; decode memory budget must be positive"
            )));
        }
        let bytes = megabytes
            .checked_mul(1024 * 1024)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| parse_error(format!("{name} value '{trimmed}' is too large")))?;
        return Ok(bytes);
    }
    Ok(DEFAULT_DECODE_MEMORY_BUDGET_BYTES)
}

pub(super) fn ensure_decode_memory_budget(
    decoded_samples: usize,
    bytes_per_sample: usize,
    budget_bytes: usize,
    what: &str,
) -> Result<(), Error> {
    let required = decoded_samples
        .checked_mul(bytes_per_sample)
        .ok_or_else(|| parse_error("decoded pixel memory requirement overflow"))?;
    if required > budget_bytes {
        return Err(Error::over_limit(format!(
            "decoded pixel memory requirement {required} bytes for {what} exceeds the configured memory budget limit of {budget_bytes} bytes; set TRASLUZ_DECODE_MEMORY_MB to adjust the limit"
        )));
    }
    Ok(())
}

#[inline]
pub(crate) fn pack_raw_sample(value: i32, signed: bool) -> u16 {
    if signed {
        (value as i16) as u16
    } else {
        value as u16
    }
}

pub(super) fn is_long_vr(vr: &[u8; 2]) -> bool {
    matches!(
        vr,
        b"OB"
            | b"OD"
            | b"OF"
            | b"OL"
            | b"OV"
            | b"OW"
            | b"SQ"
            | b"SV"
            | b"UC"
            | b"UN"
            | b"UR"
            | b"UT"
            | b"UV"
    )
}

pub(super) fn is_valid_vr(vr: &[u8; 2]) -> bool {
    matches!(
        vr,
        b"AE"
            | b"AS"
            | b"AT"
            | b"CS"
            | b"DA"
            | b"DS"
            | b"DT"
            | b"FD"
            | b"FL"
            | b"IS"
            | b"LO"
            | b"LT"
            | b"OB"
            | b"OD"
            | b"OF"
            | b"OL"
            | b"OV"
            | b"OW"
            | b"PN"
            | b"SH"
            | b"SL"
            | b"SQ"
            | b"SS"
            | b"ST"
            | b"SV"
            | b"TM"
            | b"UC"
            | b"UI"
            | b"UL"
            | b"UN"
            | b"UR"
            | b"US"
            | b"UT"
            | b"UV"
    )
}

pub(super) fn read_bytes<'a>(
    data: &'a [u8],
    pos: &mut usize,
    len: usize,
    bound: usize,
) -> Result<&'a [u8], Error> {
    let end = pos
        .checked_add(len)
        .ok_or_else(|| parse_error("length overflow"))?;
    if end > bound || end > data.len() {
        return Err(parse_error(
            "unexpected end of DICOM data (truncated element)",
        ));
    }
    let value = data
        .get(*pos..end)
        .ok_or_else(|| parse_error("unexpected end of DICOM data (truncated element)"))?;
    *pos = end;
    Ok(value)
}

pub(super) fn read_tag(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    order: ByteOrder,
) -> Result<Tag, Error> {
    let bytes = read_bytes(data, pos, 4, bound)?;
    let group = order.u16([bytes[0], bytes[1]]);
    let element = order.u16([bytes[2], bytes[3]]);
    Ok((group, element))
}

pub(super) fn read_header(
    data: &[u8],
    pos: &mut usize,
    bound: usize,
    explicit: bool,
    order: ByteOrder,
) -> Result<Header, Error> {
    let tag = read_tag(data, pos, bound, order)?;
    if !explicit {
        let len_bytes = read_bytes(data, pos, 4, bound)?;
        let length = order.u32([len_bytes[0], len_bytes[1], len_bytes[2], len_bytes[3]]);
        return Ok(Header {
            tag,
            vr: None,
            length,
            order,
        });
    }
    let vr_bytes = read_bytes(data, pos, 2, bound)?;
    let vr = [vr_bytes[0], vr_bytes[1]];
    if !is_valid_vr(&vr) {
        return Err(parse_error(format!(
            "invalid explicit VR bytes {:?} for tag ({:04X},{:04X})",
            vr, tag.0, tag.1
        )));
    }
    let length = if is_long_vr(&vr) {
        let _reserved = read_bytes(data, pos, 2, bound)?;
        let len_bytes = read_bytes(data, pos, 4, bound)?;
        order.u32([len_bytes[0], len_bytes[1], len_bytes[2], len_bytes[3]])
    } else {
        let len_bytes = read_bytes(data, pos, 2, bound)?;
        u32::from(order.u16([len_bytes[0], len_bytes[1]]))
    };
    Ok(Header {
        tag,
        vr: Some(vr),
        length,
        order,
    })
}

pub(super) fn decode_text(value: &[u8]) -> Result<String, Error> {
    let text = std::str::from_utf8(value)
        .map_err(|_| parse_error("text value is not valid UTF-8/ASCII"))?;
    Ok(text
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace())
        .to_string())
}

pub(super) fn decode_ds_list(
    value: &[u8],
    expected_len: usize,
    name: &str,
) -> Result<Vec<f64>, Error> {
    let text =
        std::str::from_utf8(value).map_err(|_| parse_error(format!("{name} is not valid text")))?;
    let trimmed = text.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if trimmed.is_empty() {
        return Err(parse_error(format!("{name} is empty")));
    }
    let mut values = Vec::with_capacity(expected_len);
    let mut found = 0;
    for part in trimmed.split('\\') {
        let part = part.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
        let value: f64 = part
            .parse()
            .map_err(|_| parse_error(format!("{name} contains invalid decimal string '{part}'")))?;
        if !value.is_finite() {
            return Err(parse_error(format!("{name} contains a non-finite number")));
        }
        found += 1;
        if found <= expected_len {
            values.push(value);
        }
    }
    if found != expected_len {
        return Err(parse_error(format!(
            "{name} must contain {expected_len} value(s), found {found}"
        )));
    }
    Ok(values)
}

/// Height and width of the pixels, or `None` if they say nothing useful.
pub(super) fn decode_pixel_shape(value: &[u8], name: &str) -> Result<Option<[f64; 2]>, Error> {
    if is_blank(value) {
        return Ok(None);
    }
    let values = decode_ds_list(value, 2, name)?;
    Ok(Some([values[0], values[1]]).filter(|shape| is_pixel_shape(*shape)))
}

/// Whether an image with such pixels could be seen on a screen.
pub(super) fn is_pixel_shape([height, width]: [f64; 2]) -> bool {
    height > 0.0 && width > 0.0 && (0.01..=100.0).contains(&(height / width))
}

/// Images per second of a clip, or `None` if the element says nothing useful:
/// they are a rate, the milliseconds of every image, or those of each one.
pub(super) fn decode_frame_rate(tag: Tag, value: &[u8]) -> Result<Option<f64>, Error> {
    const NAME: &str = "frame rate";
    let rate = match tag {
        TAG_RECOMMENDED_FRAME_RATE | TAG_CINE_RATE => decode_optional_ds(value, NAME)?,
        TAG_FRAME_TIME => decode_optional_ds(value, NAME)?.map(|ms| 1000.0 / ms),
        _ if is_blank(value) => None,
        _ => {
            let text = decode_text(value)?;
            // The first image comes after no other.
            let times = text.split('\\').skip(1).map(|ms| ms.trim().parse::<f64>());
            let times = times.collect::<Result<Vec<f64>, _>>();
            let times = times.map_err(|_| parse_error(format!("{NAME} is not a list of times")))?;
            Some(1000.0 * times.len() as f64 / times.iter().sum::<f64>())
        }
    };
    Ok(rate.filter(|rate| (0.1..=1000.0).contains(rate)))
}

/// An element without a value says the same as an absent one.
pub(super) fn is_blank(value: &[u8]) -> bool {
    value
        .iter()
        .all(|byte| *byte == 0 || byte.is_ascii_whitespace())
}

pub(super) fn decode_optional_ds(value: &[u8], name: &str) -> Result<Option<f64>, Error> {
    let text =
        std::str::from_utf8(value).map_err(|_| parse_error(format!("{name} is not valid text")))?;
    if text
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace())
        .is_empty()
    {
        return Ok(None);
    }
    let values = decode_ds_list(value, 1, name)?;
    Ok(Some(values[0]))
}

/// Decode a DS element with VM 1-n, taking only the first value (DICOM allows
/// multiple window center/width pairs; the first pair is used).
pub(super) fn decode_optional_ds_first(value: &[u8], name: &str) -> Result<Option<f64>, Error> {
    let text =
        std::str::from_utf8(value).map_err(|_| parse_error(format!("{name} is not valid text")))?;
    let trimmed = text.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if trimmed.is_empty() {
        return Ok(None);
    }
    let first = trimmed
        .split('\\')
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    let number: f64 = first
        .parse()
        .map_err(|_| parse_error(format!("{name} contains invalid decimal string '{first}'")))?;
    if !number.is_finite() {
        return Err(parse_error(format!("{name} contains a non-finite number")));
    }
    Ok(Some(number))
}

pub(super) fn optional_warning(name: &str, err: &Error) -> String {
    format!("ignoring malformed optional {name}: {err}")
}

pub(super) fn decode_optional_text(value: &[u8], _name: &str) -> Result<Option<String>, Error> {
    let text = decode_text(value)?;
    if text.is_empty() {
        return Ok(None);
    }
    Ok(Some(text))
}

pub(super) fn decode_multi_text(value: &[u8], name: &str) -> Result<Vec<String>, Error> {
    let text = decode_text(value)?;
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let mut values = Vec::new();
    for part in text.split('\\') {
        let part = part.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
        if part.is_empty() {
            return Err(parse_error(format!("{name} contains an empty value")));
        }
        if values.len() == MAX_TEXT_VALUES {
            return Err(Error::over_limit(format!(
                "{name} has more than {MAX_TEXT_VALUES} values"
            )));
        }
        values.push(part.to_string());
    }
    Ok(values)
}

pub(super) fn decode_at(value: &[u8], name: &str, order: ByteOrder) -> Result<(u16, u16), Error> {
    if value.len() != 4 {
        return Err(parse_error(format!(
            "{name} must have length 4 bytes, found {}",
            value.len()
        )));
    }
    Ok((
        order.u16([value[0], value[1]]),
        order.u16([value[2], value[3]]),
    ))
}

pub(super) fn decode_u32_list(
    value: &[u8],
    name: &str,
    order: ByteOrder,
) -> Result<Arc<[u32]>, Error> {
    if !value.len().is_multiple_of(4) {
        return Err(parse_error(format!(
            "{name} length {} is not a multiple of 4",
            value.len()
        )));
    }
    let (chunks, _) = value.as_chunks::<4>();
    Ok(chunks.iter().map(|chunk| order.u32(*chunk)).collect())
}

pub(super) fn decode_single_u32(value: &[u8], name: &str, order: ByteOrder) -> Result<u32, Error> {
    if value.len() != 4 {
        return Err(parse_error(format!(
            "{name} has VR UL and must contain 4 bytes, found {}",
            value.len()
        )));
    }
    Ok(order.u32([value[0], value[1], value[2], value[3]]))
}

pub(super) fn decode_optional_fd(
    value: &[u8],
    name: &str,
    order: ByteOrder,
) -> Result<Option<f64>, Error> {
    if value.is_empty() {
        return Ok(None);
    }
    if value.len() != 8 {
        return Err(parse_error(format!(
            "{name} has VR FD and must contain 8 bytes, found {}",
            value.len()
        )));
    }
    let number = order.f64([
        value[0], value[1], value[2], value[3], value[4], value[5], value[6], value[7],
    ]);
    if !number.is_finite() {
        return Err(parse_error(format!("{name} contains a non-finite number")));
    }
    Ok(Some(number))
}

pub(super) fn decode_optional_fd_vec3(
    value: &[u8],
    name: &str,
    order: ByteOrder,
) -> Result<Option<[f64; 3]>, Error> {
    if value.is_empty() {
        return Ok(None);
    }
    if value.len() != 24 {
        return Err(parse_error(format!(
            "{name} has VR FD (VM 3) and must contain 24 bytes, found {}",
            value.len()
        )));
    }
    let mut out = [0.0_f64; 3];
    let (chunks, _) = value.as_chunks::<8>();
    for (index, chunk) in chunks.iter().enumerate() {
        let number = order.f64([
            chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
        ]);
        if !number.is_finite() {
            return Err(parse_error(format!("{name} contains a non-finite number")));
        }
        out[index] = number;
    }
    Ok(Some(out))
}

pub(super) fn decode_us(value: &[u8], name: &str, order: ByteOrder) -> Result<u16, Error> {
    if value.len() != 2 {
        return Err(parse_error(format!(
            "{name} must have length 2 bytes, found {}",
            value.len()
        )));
    }
    Ok(order.u16([value[0], value[1]]))
}

pub(super) fn decode_mosaic_count(header: &Header, value: &[u8]) -> Result<Option<usize>, Error> {
    if value.is_empty() {
        return Ok(None);
    }
    if header.vr == Some(*b"US") {
        if value.len() != 2 {
            return Err(parse_error(format!(
                "NumberOfImagesInMosaic has VR US and must contain 2 bytes, found {}",
                value.len()
            )));
        }
        let count = usize::from(decode_us(value, "NumberOfImagesInMosaic", header.order)?);
        return Ok((count > 0).then_some(count));
    }
    let textual_vr = matches!(
        header.vr,
        Some([b'I', b'S'])
            | Some([b'D', b'S'])
            | Some([b'L', b'O'])
            | Some([b'S', b'H'])
            | Some([b'C', b'S'])
            | Some([b'U', b'T'])
            | Some([b'S', b'T'])
            | Some([b'L', b'T'])
    );
    let text = std::str::from_utf8(value)
        .ok()
        .map(|text| {
            text.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace())
                .to_string()
        })
        .unwrap_or_default();
    if !text.is_empty() {
        if text.chars().all(|c| c.is_ascii_digit()) {
            let count: usize = text
                .parse()
                .map_err(|_| parse_error(format!("invalid NumberOfImagesInMosaic '{text}'")))?;
            return Ok((count > 0).then_some(count));
        }
        if textual_vr {
            return Err(parse_error(format!(
                "invalid NumberOfImagesInMosaic '{text}'"
            )));
        }
    }
    match value.len() {
        2 => {
            let count = usize::from(header.order.u16([value[0], value[1]]));
            Ok((count > 0).then_some(count))
        }
        4 => {
            let count = header.order.u32([value[0], value[1], value[2], value[3]]) as usize;
            Ok((count > 0).then_some(count))
        }
        _ => Err(parse_error(format!(
            "NumberOfImagesInMosaic has unsupported value length {}",
            value.len()
        ))),
    }
}

pub(super) fn expect_vr(header: &Header, allowed: &[[u8; 2]]) -> Result<(), Error> {
    if let Some(vr) = header.vr
        && !allowed.contains(&vr)
        && vr != *b"UN"
    {
        return Err(parse_error(format!(
            "unexpected VR {} for tag ({:04X},{:04X})",
            String::from_utf8_lossy(&vr),
            header.tag.0,
            header.tag.1
        )));
    }
    Ok(())
}

pub(super) fn parse_transfer_syntax_uid(data: &[u8], pos: &mut usize) -> Result<String, Error> {
    let mut found: Option<String> = None;
    while *pos < data.len() {
        let remaining = data.len().saturating_sub(*pos);
        if remaining < 4 {
            return Err(parse_error(
                "truncated File Meta Information: trailing bytes without a complete tag",
            ));
        }
        let group = u16::from_le_bytes([data[*pos], data[*pos + 1]]);
        if group != 0x0002 {
            break;
        }
        let header = read_header(data, pos, data.len(), true, ByteOrder::Little)?;
        if header.length == UNDEFINED_LENGTH {
            return Err(parse_error(
                "undefined length is not allowed in File Meta Information",
            ));
        }
        let value_len = usize::try_from(header.length)
            .map_err(|_| parse_error("File Meta element length does not fit in memory"))?;
        let value = read_bytes(data, pos, value_len, data.len())?;
        if header.tag == TAG_META_TS_UID {
            if found.is_some() {
                return Err(parse_error("duplicate Transfer Syntax UID (0002,0010)"));
            }
            expect_vr(&header, &[*b"UI"])?;
            let uid = decode_text(value)?;
            if uid.is_empty() {
                return Err(parse_error("empty Transfer Syntax UID (0002,0010)"));
            }
            found = Some(uid);
        }
    }
    found.ok_or_else(|| {
        parse_error("missing Transfer Syntax UID (0002,0010) in File Meta Information")
    })
}
