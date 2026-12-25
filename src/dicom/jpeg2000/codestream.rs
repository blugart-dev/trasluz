use super::Jpeg2000Info;
use super::jp2::parse_jp2;
use super::markers::{
    Codestream, ComponentCoding, EOC, HeaderUpdate, SIZ, SOC, SOD, SOT, Siz, Tile, TileCoding,
    TilePart, apply_updates, default_quant, parse_main_marker, read_u16, read_u32,
};
use super::{j2k_error, j2k_unsupported};
use crate::error::Error;

fn parse_sot(payload: &[u8]) -> Result<(usize, u32, u8, u8), Error> {
    if payload.len() != 8 {
        return Err(j2k_error(format!(
            "SOT segment has {} payload bytes, expected 8",
            payload.len()
        )));
    }
    let mut pos = 0usize;
    let tile = usize::from(read_u16(payload, &mut pos, "SOT Isot")?);
    let psot = read_u32(payload, &mut pos, "SOT Psot")?;
    let tpsot = *payload.get(pos).ok_or_else(|| j2k_error("truncated SOT"))?;
    let tnsot = *payload
        .get(pos + 1)
        .ok_or_else(|| j2k_error("truncated SOT"))?;
    Ok((tile, psot, tpsot, tnsot))
}

fn read_marker(data: &[u8], pos: &mut usize) -> Result<u8, Error> {
    loop {
        let byte = *data
            .get(*pos)
            .ok_or_else(|| j2k_error("truncated marker"))?;
        if byte != 0xFF {
            return Err(j2k_error(format!(
                "expected marker prefix 0xFF at byte {}",
                *pos
            )));
        }
        *pos += 1;
        let marker = *data
            .get(*pos)
            .ok_or_else(|| j2k_error("truncated marker code"))?;
        *pos += 1;
        if marker == 0xFF {
            *pos -= 1;
            continue;
        }
        if marker == 0x00 {
            return Err(j2k_error(
                "unexpected 0xFF00 stuffed byte outside entropy data",
            ));
        }
        return Ok(marker);
    }
}

fn read_segment<'a>(data: &'a [u8], pos: &mut usize, marker: u8) -> Result<&'a [u8], Error> {
    let length = usize::from(read_u16(data, pos, "marker segment length")?);
    if length < 2 {
        return Err(j2k_error(format!(
            "marker FF{marker:02X} segment length {length} is shorter than 2"
        )));
    }
    let payload_len = length - 2;
    let end = pos
        .checked_add(payload_len)
        .ok_or_else(|| j2k_error("marker segment length overflow"))?;
    let payload = data
        .get(*pos..end)
        .ok_or_else(|| j2k_error(format!("truncated marker FF{marker:02X} segment")))?;
    *pos = end;
    Ok(payload)
}

pub(crate) fn codestream_length(data: &[u8]) -> Result<usize, Error> {
    if data.starts_with(&[0xFF, SOC]) {
        let mut pos = 2usize;
        loop {
            if pos >= data.len() {
                return Err(j2k_error("truncated codestream before EOC"));
            }
            let marker_start = pos;
            if data.get(pos) != Some(&0xFF) {
                return Err(j2k_error("expected marker in codestream"));
            }
            let marker = read_marker(data, &mut pos)?;
            match marker {
                SOT => {
                    let payload = read_segment(data, &mut pos, marker)?;
                    let (_, psot, _, _) = parse_sot(payload)?;
                    let tile_data_start = pos;
                    let header_loop_start = pos;
                    // Advance through tile-part header markers until SOD.
                    loop {
                        if pos >= data.len() {
                            return Err(j2k_error("truncated tile-part header before SOD"));
                        }
                        let m = read_marker(data, &mut pos)?;
                        if m == SOD {
                            break;
                        }
                        if m == EOC || m == SOT {
                            return Err(j2k_error("tile-part header is missing SOD"));
                        }
                        let _ = read_segment(data, &mut pos, m)?;
                    }
                    let _ = (tile_data_start, header_loop_start);
                    if psot == 0 {
                        if data.len() < 2 || data[data.len() - 2..] != [0xFF, EOC] {
                            return Err(j2k_error("tile-part with Psot=0 is not followed by EOC"));
                        }
                        pos = data.len() - 2;
                    } else {
                        let end = marker_start
                            .checked_add(
                                usize::try_from(psot)
                                    .map_err(|_| j2k_error("SOT Psot overflow"))?,
                            )
                            .ok_or_else(|| j2k_error("SOT Psot overflow"))?;
                        if end > data.len() || end < pos {
                            return Err(j2k_error("SOT Psot points outside codestream"));
                        }
                        pos = end;
                    }
                }
                EOC => return Ok(pos),
                SOC => return Err(j2k_error("duplicate SOC marker")),
                _ => {
                    let _ = read_segment(data, &mut pos, marker)?;
                }
            }
        }
    }
    if data.starts_with(&[0, 0, 0, 0x0C, b'j', b'P', b' ', b' ']) {
        let (_header, _start, _end, _) = parse_jp2(data)?;
        return Ok(data.len());
    }
    Err(j2k_error(
        "stream does not start with a raw JPEG 2000 codestream (SOC) or JP2 wrapper",
    ))
}

pub(crate) fn parse_codestream(data: &[u8]) -> Result<Codestream, Error> {
    let (jp2_header, codestream) = if data.starts_with(&[0xFF, SOC]) {
        (None, data)
    } else {
        let (header, start, end, _) = parse_jp2(data)?;
        (Some((header, start)), &data[start..end])
    };
    let stream_offset = jp2_header.as_ref().map(|(_, start)| *start).unwrap_or(0);
    let jp2_header = jp2_header.map(|(header, _)| header);
    if !codestream.starts_with(&[0xFF, SOC]) {
        return Err(j2k_error("JP2 codestream box does not start with SOC"));
    }
    let mut pos = 2usize;
    let mut siz: Option<Siz> = None;
    let mut main_updates: Vec<HeaderUpdate> = Vec::new();
    let mut first_marker = true;
    let first_sot = loop {
        if pos >= codestream.len() {
            return Err(j2k_error("truncated codestream main header before SOT"));
        }
        let marker_start = pos;
        let marker = read_marker(codestream, &mut pos)?;
        if marker == SOT {
            let payload = read_segment(codestream, &mut pos, SOT)?;
            let (tile, psot, tpsot, tnsot) = parse_sot(payload)?;
            break (marker_start, tile, psot, tpsot, tnsot);
        }
        if marker == EOC || marker == SOD || marker == SOC {
            return Err(j2k_error(format!(
                "unexpected marker FF{marker:02X} in main header"
            )));
        }
        if first_marker && marker != SIZ {
            return Err(j2k_error("SIZ marker must immediately follow SOC"));
        }
        first_marker = false;
        let payload = read_segment(codestream, &mut pos, marker)?;
        let csiz_hint = siz.as_ref().map(|s| s.components.len()).unwrap_or(0);
        parse_main_marker(marker, payload, &mut siz, &mut main_updates, csiz_hint)?;
        if let Some(ref s) = siz {
            // Re-parse layout-dependent markers already handled; component
            // count is only needed for COC/QCC which follow SIZ.
            let _ = s;
        }
    };
    let siz = siz.ok_or_else(|| j2k_error("codestream is missing SIZ marker"))?;
    let csiz = siz.components.len();
    // Validate COC/QCC markers that were parsed before SIZ (only SIZ first is
    // required, so this is defensive).
    let num_tiles_x = usize::try_from(
        (u64::from(siz.xsiz) - u64::from(siz.xtosiz)).div_ceil(u64::from(siz.xtsiz)),
    )
    .map_err(|_| j2k_error("tile grid width overflow"))?;
    let num_tiles_y = usize::try_from(
        (u64::from(siz.ysiz) - u64::from(siz.ytosiz)).div_ceil(u64::from(siz.ytsiz)),
    )
    .map_err(|_| j2k_error("tile grid height overflow"))?;
    if num_tiles_x == 0 || num_tiles_y == 0 {
        return Err(j2k_error("tile grid is empty"));
    }
    let num_tiles = num_tiles_x
        .checked_mul(num_tiles_y)
        .ok_or_else(|| j2k_error("tile count overflow"))?;
    if num_tiles > 65_536 {
        return Err(j2k_unsupported(format!(
            "tile count {num_tiles} exceeds the supported limit of 65536"
        )));
    }
    let mut base_coding = TileCoding {
        progression: 0,
        layers: 1,
        mct: 0,
        sop: false,
        eph: false,
        coc_overrides: vec![false; csiz],
        qcc_overrides: vec![false; csiz],
        components: (0..csiz)
            .map(|_| ComponentCoding {
                decomp: 0,
                xcb: 4,
                ycb: 4,
                cb_style: 0,
                transform: 0,
                precincts: vec![(15, 15)],
                quant: default_quant(),
            })
            .collect(),
    };
    apply_updates(&mut base_coding, main_updates, csiz)?;
    // QCD parsing in main header uses the COD decomp; re-parse quant if needed
    // is avoided because QCD follows COD in valid codestreams. Ensure each
    // component quantization list matches its decomposition level.
    for component in &mut base_coding.components {
        let bands = 1 + 3 * usize::from(component.decomp);
        if component.quant.exponents.len() != bands {
            return Err(j2k_error(
                "quantization subband count does not match decomposition level",
            ));
        }
        if component.precincts.len() != usize::from(component.decomp) + 1 {
            component
                .precincts
                .resize(usize::from(component.decomp) + 1, (15, 15));
        }
    }
    let mut tiles: Vec<Tile> = (0..num_tiles)
        .map(|index| {
            let tx = index % num_tiles_x;
            let ty = index / num_tiles_x;
            let raw_x0 = u64::from(siz.xtosiz) + tx as u64 * u64::from(siz.xtsiz);
            let raw_y0 = u64::from(siz.ytosiz) + ty as u64 * u64::from(siz.ytsiz);
            let raw_x1 = raw_x0 + u64::from(siz.xtsiz);
            let raw_y1 = raw_y0 + u64::from(siz.ytsiz);
            let x0 = raw_x0.max(u64::from(siz.xosiz)).min(u64::from(siz.xsiz));
            let y0 = raw_y0.max(u64::from(siz.yosiz)).min(u64::from(siz.ysiz));
            let x1 = raw_x1.min(u64::from(siz.xsiz));
            let y1 = raw_y1.min(u64::from(siz.ysiz));
            Tile {
                index,
                x0: x0 as u32,
                y0: y0 as u32,
                x1: x1 as u32,
                y1: y1 as u32,
                coding: base_coding.clone(),
                parts: Vec::new(),
            }
        })
        .collect();
    let mut current_sot = first_sot;
    loop {
        let (marker_start, tile_index, psot, tpsot, tnsot) = current_sot;
        if tile_index >= tiles.len() {
            return Err(j2k_error(format!(
                "SOT tile index {tile_index} exceeds tile count {}",
                tiles.len()
            )));
        }
        let mut updates = Vec::new();
        loop {
            if pos >= codestream.len() {
                return Err(j2k_error("truncated tile-part header before SOD"));
            }
            let m = read_marker(codestream, &mut pos)?;
            if m == SOD {
                break;
            }
            if m == SOT || m == EOC || m == SOC {
                return Err(j2k_error("tile-part header is missing SOD"));
            }
            let payload = read_segment(codestream, &mut pos, m)?;
            parse_main_marker(m, payload, &mut None, &mut updates, csiz)?;
        }
        let data_start = pos;
        let data_end = if psot == 0 {
            if codestream.len() < 2 || codestream[codestream.len() - 2..] != [0xFF, EOC] {
                return Err(j2k_error("tile-part with Psot=0 is not followed by EOC"));
            }
            codestream.len() - 2
        } else {
            let end = marker_start
                .checked_add(usize::try_from(psot).map_err(|_| j2k_error("SOT Psot overflow"))?)
                .ok_or_else(|| j2k_error("SOT Psot overflow"))?;
            if end > codestream.len() || end < data_start {
                return Err(j2k_error("SOT Psot points outside codestream"));
            }
            end
        };
        tiles[tile_index].parts.push(TilePart {
            part_index: usize::from(tpsot),
            tnsot,
            data_start,
            data_end,
            updates,
        });
        pos = data_end;
        if pos >= codestream.len() {
            return Err(j2k_error("truncated codestream before EOC"));
        }
        let marker_start = pos;
        let marker = read_marker(codestream, &mut pos)?;
        if marker == EOC {
            break;
        }
        if marker != SOT {
            return Err(j2k_error(format!(
                "expected SOT marker after tile-part, found FF{marker:02X}"
            )));
        }
        let sot_payload = read_segment(codestream, &mut pos, SOT)?;
        let (tile_index, psot, tpsot, tnsot) = parse_sot(sot_payload)?;
        current_sot = (marker_start, tile_index, psot, tpsot, tnsot);
    }
    if codestream.get(pos..).is_some_and(|rest| !rest.is_empty()) {
        // Allow DICOM/JP2 zero padding after EOC; non-zero trailing bytes are
        // rejected here.
        if codestream[pos..].iter().any(|&byte| byte != 0) {
            return Err(j2k_error("trailing data after EOC marker"));
        }
    }
    for tile in &mut tiles {
        if tile.parts.is_empty() {
            return Err(j2k_error(format!("tile {} has no tile-part", tile.index)));
        }
        tile.parts.sort_by_key(|part| part.part_index);
        for (expected, part) in tile.parts.iter().enumerate() {
            if part.part_index != expected {
                return Err(j2k_error(format!(
                    "tile {} tile-part indices are not consecutive from 0",
                    tile.index
                )));
            }
            if part.tnsot != 0 && usize::from(part.tnsot) != tile.parts.len() {
                return Err(j2k_error(format!(
                    "tile {} TNsot={} does not match the {} tile-part(s)",
                    tile.index,
                    part.tnsot,
                    tile.parts.len()
                )));
            }
        }
        let mut coding = base_coding.clone();
        // coding was cloned from base before updates below; collect updates in
        // tile-part order and apply them.
        let mut all_updates = Vec::new();
        for part in &tile.parts {
            all_updates.extend(part.updates.iter().cloned());
        }
        apply_updates(&mut coding, all_updates, csiz)?;
        for component in &mut coding.components {
            let bands = 1 + 3 * usize::from(component.decomp);
            if component.quant.exponents.len() != bands {
                return Err(j2k_error(
                    "tile quantization subband count does not match decomposition level",
                ));
            }
            if component.precincts.len() != usize::from(component.decomp) + 1 {
                component
                    .precincts
                    .resize(usize::from(component.decomp) + 1, (15, 15));
            }
        }
        tile.coding = coding;
    }
    Ok(Codestream {
        siz,
        num_tiles_x,
        tiles,
        jp2: jp2_header,
        stream_offset,
    })
}

pub(crate) fn validate_against_dicom(
    parsed: &Codestream,
    info: &Jpeg2000Info,
) -> Result<(), Error> {
    const MAX_COORDINATE: u32 = 1 << 28;
    for (name, value) in [
        ("Xsiz", parsed.siz.xsiz),
        ("Ysiz", parsed.siz.ysiz),
        ("XOsiz", parsed.siz.xosiz),
        ("YOsiz", parsed.siz.yosiz),
        ("XTsiz", parsed.siz.xtsiz),
        ("YTsiz", parsed.siz.ytsiz),
        ("XTOsiz", parsed.siz.xtosiz),
        ("YTOsiz", parsed.siz.ytosiz),
    ] {
        if value > MAX_COORDINATE {
            return Err(j2k_unsupported(format!(
                "SIZ {name}={value} exceeds the supported coordinate range"
            )));
        }
    }
    let width = usize::try_from(parsed.siz.xsiz - parsed.siz.xosiz)
        .map_err(|_| j2k_error("image width overflow"))?;
    let height = usize::try_from(parsed.siz.ysiz - parsed.siz.yosiz)
        .map_err(|_| j2k_error("image height overflow"))?;
    if width != info.cols || height != info.rows {
        return Err(j2k_error(format!(
            "codestream image dimensions {width}x{height} do not match DICOM Columns x Rows {}x{}",
            info.cols, info.rows
        )));
    }
    if parsed.siz.components.len() != info.samples_per_pixel {
        return Err(j2k_error(format!(
            "codestream component count {} does not match DICOM SamplesPerPixel {}",
            parsed.siz.components.len(),
            info.samples_per_pixel
        )));
    }
    for (index, component) in parsed.siz.components.iter().enumerate() {
        if u16::from(component.bits) > info.bits_allocated {
            return Err(j2k_error(format!(
                "codestream component {index} precision {} bits exceeds DICOM BitsAllocated {}",
                component.bits, info.bits_allocated
            )));
        }
        if component.signed != info.signed {
            return Err(j2k_error(format!(
                "codestream component {index} signedness does not match DICOM PixelRepresentation"
            )));
        }
    }
    if let Some(header) = &parsed.jp2 {
        if header.width != parsed.siz.xsiz || header.height != parsed.siz.ysiz {
            return Err(j2k_error("JP2 ihdr dimensions do not match codestream SIZ"));
        }
        if usize::from(header.components) != parsed.siz.components.len() {
            return Err(j2k_error(
                "JP2 ihdr component count does not match codestream SIZ",
            ));
        }
        for component in &parsed.siz.components {
            if header.bits_minus_one + 1 != component.bits || header.signed != component.signed {
                return Err(j2k_error(
                    "JP2 ihdr component bit depth does not match codestream SIZ",
                ));
            }
        }
    }
    if info.lossless_syntax {
        for (index, component) in parsed.tiles[0].coding.components.iter().enumerate() {
            if component.transform != 1 {
                return Err(j2k_unsupported(format!(
                    "lossless transfer syntax requires the reversible 5/3 wavelet, but component {index} uses transform selector {}",
                    component.transform
                )));
            }
            if component.quant.style != 0 {
                return Err(j2k_unsupported(format!(
                    "lossless transfer syntax requires no quantization, but component {index} uses quantization style {}",
                    component.quant.style
                )));
            }
        }
    }
    if parsed.tiles.len() > 1 {
        for tile in passed_tile_codings(parsed) {
            for (index, component) in tile.iter().enumerate() {
                if info.lossless_syntax && (component.transform != 1 || component.quant.style != 0)
                {
                    return Err(j2k_unsupported(format!(
                        "lossless transfer syntax requires reversible unquantized 5/3 for all tiles; tile component {index} differs"
                    )));
                }
            }
        }
    }
    let tile = parsed
        .tiles
        .first()
        .ok_or_else(|| j2k_error("codestream contains no tiles"))?;
    for (index, component) in tile.coding.components.iter().enumerate() {
        let max_decomp = usize::try_from(
            u64::from(parsed.siz.xsiz - parsed.siz.xosiz)
                .max(u64::from(parsed.siz.ysiz - parsed.siz.yosiz))
                .saturating_sub(1)
                .max(1)
                .ilog2(),
        )
        .unwrap_or(0)
        .max(1);
        if usize::from(component.decomp) > max_decomp + 32 {
            return Err(j2k_unsupported(format!(
                "component {index} decomposition depth {} is not supported",
                component.decomp
            )));
        }
    }
    let _ = parsed.num_tiles_x;
    Ok(())
}

fn passed_tile_codings(parsed: &Codestream) -> impl Iterator<Item = &Vec<ComponentCoding>> {
    parsed.tiles.iter().map(|tile| &tile.coding.components)
}

pub(crate) fn decode_codestream(
    data: &[u8],
    parsed: &Codestream,
    _info: &Jpeg2000Info,
) -> Result<Vec<i32>, Error> {
    super::decoder::decode_codestream(data, parsed, _info)
}
