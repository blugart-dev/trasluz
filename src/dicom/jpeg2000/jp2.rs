use super::{j2k_error, j2k_unsupported};
use crate::error::Error;

#[derive(Debug, Clone)]
pub(crate) struct Jp2Header {
    pub width: u32,
    pub height: u32,
    pub components: u16,
    pub bits_minus_one: u8,
    pub signed: bool,
}

fn read_u32(data: &[u8], pos: &mut usize, what: &str) -> Result<u32, Error> {
    let end = pos
        .checked_add(4)
        .ok_or_else(|| j2k_error("offset overflow"))?;
    let bytes = data
        .get(*pos..end)
        .ok_or_else(|| j2k_error(format!("truncated {what}")))?;
    *pos = end;
    Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_u64(data: &[u8], pos: &mut usize, what: &str) -> Result<u64, Error> {
    let end = pos
        .checked_add(8)
        .ok_or_else(|| j2k_error("offset overflow"))?;
    let bytes = data
        .get(*pos..end)
        .ok_or_else(|| j2k_error(format!("truncated {what}")))?;
    *pos = end;
    Ok(u64::from_be_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

fn parse_jp2_header(payload: &[u8]) -> Result<(Jp2Header, u32), Error> {
    let mut pos = 0usize;
    let mut ihdr: Option<(u32, u32, u16, u8, u8, bool)> = None;
    let mut colr: Option<u32> = None;
    while pos < payload.len() {
        let start = pos;
        let lbox = read_u32(payload, &mut pos, "JP2 jp2h box length")?;
        let box_type_end = pos + 4;
        let box_type = payload
            .get(pos..box_type_end)
            .ok_or_else(|| j2k_error("truncated JP2 jp2h box type"))?;
        pos = box_type_end;
        let (length, header_len) = match lbox {
            0 => (payload.len() - start, 8usize),
            1 => {
                let xlen = read_u64(payload, &mut pos, "JP2 XLBox")?;
                let length = usize::try_from(xlen)
                    .map_err(|_| j2k_error("JP2 box length does not fit in memory"))?;
                if length < 16 {
                    return Err(j2k_error("JP2 XLBox length is smaller than its header"));
                }
                (length, 16usize)
            }
            other => {
                let length =
                    usize::try_from(other).map_err(|_| j2k_error("JP2 box length overflow"))?;
                if length < 8 {
                    return Err(j2k_error("JP2 box length is smaller than 8"));
                }
                (length, 8usize)
            }
        };
        let end = start
            .checked_add(length)
            .ok_or_else(|| j2k_error("JP2 box length overflow"))?;
        if end > payload.len() {
            return Err(j2k_error("JP2 box extends past its parent box"));
        }
        let child = payload
            .get(start + header_len..end)
            .ok_or_else(|| j2k_error("invalid JP2 child box bounds"))?;
        match box_type {
            b"ihdr" => {
                if ihdr.is_some() || child.len() != 14 {
                    return Err(j2k_error("invalid duplicate or malformed JP2 ihdr box"));
                }
                let height = u32::from_be_bytes([child[0], child[1], child[2], child[3]]);
                let width = u32::from_be_bytes([child[4], child[5], child[6], child[7]]);
                let components = u16::from_be_bytes([child[8], child[9]]);
                let bpc = child[10];
                let compression = child[11];
                if compression != 7 {
                    return Err(j2k_unsupported(format!(
                        "JP2 ihdr compression type {compression} is not JPEG 2000"
                    )));
                }
                if bpc == 255 {
                    return Err(j2k_unsupported(
                        "JP2 bpcc (per-component bit depths) is not supported",
                    ));
                }
                if components == 0 {
                    return Err(j2k_error("JP2 ihdr component count is zero"));
                }
                ihdr = Some((
                    width,
                    height,
                    components,
                    bpc & 0x7F,
                    child[12],
                    bpc & 0x80 != 0,
                ));
            }
            b"colr" => {
                if colr.is_some() || child.len() < 3 {
                    return Err(j2k_error("invalid duplicate or malformed JP2 colr box"));
                }
                let method = child[0];
                if method != 1 {
                    return Err(j2k_unsupported(format!(
                        "JP2 colr method {method} (such as ICC/embedded profiles) is not supported; only enumerated colour spaces are supported"
                    )));
                }
                if child.len() != 7 {
                    return Err(j2k_error("malformed JP2 enumerated colr box"));
                }
                let enum_cs = u32::from_be_bytes([child[3], child[4], child[5], child[6]]);
                colr = Some(enum_cs);
            }
            b"pclr" | b"cmap" | b"cdef" | b"bpcc" | b"pclb" => {
                return Err(j2k_unsupported(format!(
                    "JP2 box '{}' is not supported",
                    String::from_utf8_lossy(box_type)
                )));
            }
            _ => {}
        }
        pos = end;
    }
    let (width, height, components, bits_minus_one, _unkc, signed) =
        ihdr.ok_or_else(|| j2k_error("JP2 header is missing ihdr"))?;
    let cs = colr.ok_or_else(|| j2k_error("JP2 header is missing colr"))?;
    if !(16..=18).contains(&cs) {
        return Err(j2k_unsupported(format!(
            "JP2 enumerated colour space {cs} is not supported"
        )));
    }
    Ok((
        Jp2Header {
            width,
            height,
            components,
            bits_minus_one,
            signed,
        },
        cs,
    ))
}

pub(super) fn parse_jp2(data: &[u8]) -> Result<(Jp2Header, usize, usize, u8), Error> {
    let mut pos = 0usize;
    let mut signature_ok = false;
    let mut ftyp_ok = false;
    let mut jp2_header: Option<Jp2Header> = None;
    let mut codestream: Option<(usize, usize)> = None;
    while pos < data.len() {
        if codestream.is_some() && data[pos..].iter().all(|&byte| byte == 0) {
            break;
        }
        let start = pos;
        let lbox = read_u32(data, &mut pos, "JP2 top-level box length")?;
        let type_end = pos
            .checked_add(4)
            .ok_or_else(|| j2k_error("JP2 box offset overflow"))?;
        let box_type = data
            .get(pos..type_end)
            .ok_or_else(|| j2k_error("truncated JP2 box type"))?;
        pos = type_end;
        let (length, _header_len) = match lbox {
            0 => (data.len() - start, 8usize),
            1 => {
                let xlen = read_u64(data, &mut pos, "JP2 XLBox")?;
                let length = usize::try_from(xlen)
                    .map_err(|_| j2k_error("JP2 box length does not fit in memory"))?;
                if length < 16 {
                    return Err(j2k_error("JP2 XLBox length is smaller than its header"));
                }
                (length, 16usize)
            }
            other => {
                let length =
                    usize::try_from(other).map_err(|_| j2k_error("JP2 box length overflow"))?;
                if length < 8 {
                    return Err(j2k_error("JP2 box length is smaller than 8"));
                }
                (length, 8usize)
            }
        };
        let end = start
            .checked_add(length)
            .ok_or_else(|| j2k_error("JP2 box length overflow"))?;
        if end > data.len() {
            return Err(j2k_error("JP2 box extends past the end of the data"));
        }
        if pos > end {
            return Err(j2k_error("JP2 box header exceeds its box length"));
        }
        let payload = data
            .get(pos..end)
            .ok_or_else(|| j2k_error("invalid JP2 box payload bounds"))?;
        match box_type {
            b"jP  " => {
                if start != 0 || payload != [0x0D, 0x0A, 0x87, 0x0A] {
                    return Err(j2k_error("invalid JP2 signature box"));
                }
                signature_ok = true;
            }
            b"ftyp" => {
                if !signature_ok || payload.len() < 8 {
                    return Err(j2k_error("invalid JP2 file type box"));
                }
                if &payload[..4] != b"jp2 " {
                    return Err(j2k_unsupported(format!(
                        "JP2 brand '{}' is not supported",
                        String::from_utf8_lossy(&payload[..4])
                    )));
                }
                let (brands, _) = payload[8..].as_chunks::<4>();
                if !brands.iter().any(|brand| brand == b"jp2 ") {
                    return Err(j2k_unsupported(
                        "JP2 compatibility list does not include 'jp2 '",
                    ));
                }
                ftyp_ok = true;
            }
            b"jp2h" => {
                if !ftyp_ok || jp2_header.is_some() {
                    return Err(j2k_error("invalid JP2 header box placement or duplicate"));
                }
                let (header, _) = parse_jp2_header(payload)?;
                jp2_header = Some(header);
            }
            b"jp2c" => {
                if !ftyp_ok || jp2_header.is_none() || codestream.is_some() {
                    return Err(j2k_error(
                        "invalid JP2 codestream box placement or duplicate",
                    ));
                }
                codestream = Some((pos, end));
            }
            _ => {}
        }
        pos = end;
    }
    if !signature_ok || !ftyp_ok {
        return Err(j2k_error(
            "JP2 wrapper is missing signature or file type box",
        ));
    }
    let header = jp2_header.ok_or_else(|| j2k_error("JP2 wrapper is missing jp2h"))?;
    let (cs_start, cs_end) =
        codestream.ok_or_else(|| j2k_error("JP2 wrapper is missing jp2c codestream box"))?;
    Ok((header, cs_start, cs_end, 0))
}
