use std::sync::Arc;

use super::jp2::Jp2Header;
use super::{j2k_error, j2k_unsupported};
use crate::error::Error;

pub(crate) const SOC: u8 = 0x4F;
pub(crate) const SIZ: u8 = 0x51;
pub(crate) const COD: u8 = 0x52;
pub(crate) const COC: u8 = 0x53;
pub(crate) const TLM: u8 = 0x55;
pub(crate) const PLM: u8 = 0x57;
pub(crate) const PLT: u8 = 0x58;
pub(crate) const QCD: u8 = 0x5C;
pub(crate) const QCC: u8 = 0x5D;
pub(crate) const RGN: u8 = 0x5E;
pub(crate) const POC: u8 = 0x5F;
pub(crate) const PPM: u8 = 0x60;
pub(crate) const PPT: u8 = 0x61;
pub(crate) const CRG: u8 = 0x63;
pub(crate) const COM: u8 = 0x64;
pub(crate) const SOT: u8 = 0x90;
pub(crate) const SOD: u8 = 0x93;
pub(crate) const EOC: u8 = 0xD9;

pub(crate) const QUANT_NONE: u8 = 0;
/// One LL band plus three detail bands for each of at most 32 decompositions.
const MAX_QUANT_STEPS: usize = 1 + 3 * 32;
const QUANT_DERIVED: u8 = 1;
const QUANT_EXPOUNDED: u8 = 2;

#[derive(Debug, Clone, Copy)]
pub(crate) struct SizComponent {
    pub bits: u8,
    pub signed: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Siz {
    pub xsiz: u32,
    pub ysiz: u32,
    pub xosiz: u32,
    pub yosiz: u32,
    pub xtsiz: u32,
    pub ytsiz: u32,
    pub xtosiz: u32,
    pub ytosiz: u32,
    pub components: Vec<SizComponent>,
}

#[derive(Debug, Clone)]
pub(crate) struct Quant {
    pub guard_bits: u8,
    pub style: u8,
    /// Signalled `(exponent, mantissa)` pairs: one per subband, or only the
    /// LL pair for the derived style.
    pub steps: Vec<(u8, u16)>,
}

impl Quant {
    /// Step of a subband, numbered LL, then HL/LH/HH from the coarsest level.
    pub(crate) fn step(&self, band: usize) -> Option<(u8, u16)> {
        if self.style != QUANT_DERIVED {
            return self.steps.get(band).copied();
        }
        // T.800 E-5: exponent = LL exponent - N_L + n_b with the mantissa
        // kept. The coarsest detail bands are at the same level as LL.
        let (exponent, mantissa) = *self.steps.first()?;
        let finer_levels = u8::try_from(band.saturating_sub(1) / 3).unwrap_or(u8::MAX);
        Some((exponent.saturating_sub(finer_levels), mantissa))
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ComponentCoding {
    pub decomp: u8,
    pub xcb: u8,
    pub ycb: u8,
    pub cb_style: u8,
    pub transform: u8,
    pub precincts: Vec<(u8, u8)>,
    pub quant: Quant,
}

#[derive(Debug, Clone)]
pub(crate) struct TileCoding {
    pub progression: u8,
    pub layers: usize,
    pub mct: u8,
    pub sop: bool,
    pub eph: bool,
    pub components: Vec<ComponentCoding>,
}

#[derive(Debug, Clone)]
pub(super) struct CodMarker {
    progression: u8,
    layers: usize,
    mct: u8,
    sop: bool,
    eph: bool,
    decomp: u8,
    xcb: u8,
    ycb: u8,
    cb_style: u8,
    transform: u8,
    precincts: Vec<(u8, u8)>,
}

#[derive(Debug, Clone)]
pub(super) struct CocMarker {
    decomp: u8,
    xcb: u8,
    ycb: u8,
    cb_style: u8,
    transform: u8,
    precincts: Vec<(u8, u8)>,
}

#[derive(Debug, Clone)]
pub(super) enum HeaderUpdate {
    Cod(CodMarker),
    Coc(usize, CocMarker),
    Qcd(Quant),
    Qcc(usize, Quant),
}

#[derive(Debug, Clone)]
pub(crate) struct TilePart {
    pub part_index: usize,
    pub tnsot: u8,
    pub data_start: usize,
    pub data_end: usize,
    pub(super) updates: Vec<HeaderUpdate>,
}

#[derive(Debug, Clone)]
pub(crate) struct Tile {
    pub index: usize,
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
    /// Shared with the main header unless the tile restates something.
    pub coding: Arc<TileCoding>,
    pub parts: Vec<TilePart>,
}

#[derive(Debug, Clone)]
pub(crate) struct Codestream {
    pub siz: Siz,
    pub num_tiles_x: usize,
    pub tiles: Vec<Tile>,
    pub jp2: Option<Jp2Header>,
    pub stream_offset: usize,
}

pub(super) fn read_u16(data: &[u8], pos: &mut usize, what: &str) -> Result<u16, Error> {
    let end = pos
        .checked_add(2)
        .ok_or_else(|| j2k_error("offset overflow"))?;
    let bytes = data
        .get(*pos..end)
        .ok_or_else(|| j2k_error(format!("truncated {what}")))?;
    *pos = end;
    Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
}

pub(super) fn read_u32(data: &[u8], pos: &mut usize, what: &str) -> Result<u32, Error> {
    let end = pos
        .checked_add(4)
        .ok_or_else(|| j2k_error("offset overflow"))?;
    let bytes = data
        .get(*pos..end)
        .ok_or_else(|| j2k_error(format!("truncated {what}")))?;
    *pos = end;
    Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}
fn parse_siz(payload: &[u8]) -> Result<Siz, Error> {
    let mut pos = 0usize;
    let rsiz = read_u16(payload, &mut pos, "SIZ Rsiz")?;
    // Other values are Part 1 profiles, which only restrict what a stream may
    // contain. The top two bits announce Part 2 and Part 15 (HTJ2K) syntax.
    if rsiz & 0xC000 != 0 {
        return Err(j2k_unsupported(format!(
            "Rsiz value {rsiz:#06x} requires JPEG 2000 extensions beyond Part 1"
        )));
    }
    let xsiz = read_u32(payload, &mut pos, "SIZ Xsiz")?;
    let ysiz = read_u32(payload, &mut pos, "SIZ Ysiz")?;
    let xosiz = read_u32(payload, &mut pos, "SIZ XOsiz")?;
    let yosiz = read_u32(payload, &mut pos, "SIZ YOsiz")?;
    let xtsiz = read_u32(payload, &mut pos, "SIZ XTsiz")?;
    let ytsiz = read_u32(payload, &mut pos, "SIZ YTsiz")?;
    let xtosiz = read_u32(payload, &mut pos, "SIZ XTOsiz")?;
    let ytosiz = read_u32(payload, &mut pos, "SIZ YTOsiz")?;
    let csiz = read_u16(payload, &mut pos, "SIZ Csiz")?;
    if csiz == 0 || csiz > 3 {
        return Err(j2k_unsupported(format!(
            "Csiz={csiz} components is not supported; 1 and 3 components are supported"
        )));
    }
    if xsiz <= xosiz || ysiz <= yosiz {
        return Err(j2k_error("SIZ image dimensions are empty or invalid"));
    }
    if xtsiz == 0 || ytsiz == 0 {
        return Err(j2k_error("SIZ tile dimensions must be positive"));
    }
    if xtosiz > xosiz || ytosiz > yosiz || xtosiz >= xsiz || ytosiz >= ysiz {
        return Err(j2k_error("SIZ tile origin does not overlap the image"));
    }
    let mut components = Vec::with_capacity(usize::from(csiz));
    for index in 0..usize::from(csiz) {
        let ssiz = *payload
            .get(pos)
            .ok_or_else(|| j2k_error("truncated SIZ component"))?;
        let xrsiz = *payload
            .get(pos + 1)
            .ok_or_else(|| j2k_error("truncated SIZ component"))?;
        let yrsiz = *payload
            .get(pos + 2)
            .ok_or_else(|| j2k_error("truncated SIZ component"))?;
        pos += 3;
        let bits = (ssiz & 0x7F) + 1;
        if bits == 0 || bits > 16 {
            return Err(j2k_unsupported(format!(
                "component {index} precision {bits} bits is not supported; 1..=16 bits are supported"
            )));
        }
        if xrsiz != 1 || yrsiz != 1 {
            return Err(j2k_unsupported(format!(
                "component {index} subsampling {xrsiz}x{yrsiz} is not supported; only 1x1 is supported"
            )));
        }
        components.push(SizComponent {
            bits,
            signed: ssiz & 0x80 != 0,
        });
    }
    if pos != payload.len() {
        return Err(j2k_error("SIZ segment has unexpected trailing bytes"));
    }
    Ok(Siz {
        xsiz,
        ysiz,
        xosiz,
        yosiz,
        xtsiz,
        ytsiz,
        xtosiz,
        ytosiz,
        components,
    })
}

fn parse_precincts(bytes: &[u8], numres: usize) -> Result<Vec<(u8, u8)>, Error> {
    if bytes.len() != numres {
        return Err(j2k_error(format!(
            "precinct size list has {} byte(s), expected {numres}",
            bytes.len()
        )));
    }
    Ok(bytes.iter().map(|&byte| (byte & 0x0F, byte >> 4)).collect())
}

fn parse_cod(payload: &[u8]) -> Result<CodMarker, Error> {
    let mut pos = 0usize;
    let scod = *payload.get(pos).ok_or_else(|| j2k_error("truncated COD"))?;
    pos += 1;
    if scod & 0xF8 != 0 {
        return Err(j2k_error(format!(
            "COD Scod reserved bits are set (0x{scod:02X})"
        )));
    }
    let progression = *payload.get(pos).ok_or_else(|| j2k_error("truncated COD"))?;
    pos += 1;
    if progression > 4 {
        return Err(j2k_error(format!(
            "unsupported progression order {progression}"
        )));
    }
    let layers = usize::from(read_u16(payload, &mut pos, "COD layers")?);
    if layers == 0 {
        return Err(j2k_error("COD layer count must be positive"));
    }
    let mct = *payload.get(pos).ok_or_else(|| j2k_error("truncated COD"))?;
    pos += 1;
    if mct > 1 {
        return Err(j2k_error(format!(
            "COD multiple component transform {mct} is invalid"
        )));
    }
    let decomp = *payload.get(pos).ok_or_else(|| j2k_error("truncated COD"))?;
    pos += 1;
    let xcb = *payload.get(pos).ok_or_else(|| j2k_error("truncated COD"))?;
    pos += 1;
    let ycb = *payload.get(pos).ok_or_else(|| j2k_error("truncated COD"))?;
    pos += 1;
    let cb_style = *payload.get(pos).ok_or_else(|| j2k_error("truncated COD"))?;
    pos += 1;
    let transform = *payload.get(pos).ok_or_else(|| j2k_error("truncated COD"))?;
    pos += 1;
    validate_coding_fields(decomp, xcb, ycb, cb_style, transform)?;
    let numres = usize::from(decomp) + 1;
    if numres > 33 {
        return Err(j2k_error(format!("too many resolution levels: {numres}")));
    }
    let precincts = if scod & 1 != 0 {
        parse_precincts(
            payload
                .get(pos..)
                .ok_or_else(|| j2k_error("truncated COD precinct sizes"))?,
            numres,
        )?
    } else {
        vec![(15, 15); numres]
    };
    if scod & 1 != 0 {
        pos += numres;
    }
    if pos != payload.len() {
        return Err(j2k_error("COD segment has unexpected trailing bytes"));
    }
    Ok(CodMarker {
        progression,
        layers,
        mct,
        sop: scod & 2 != 0,
        eph: scod & 4 != 0,
        decomp,
        xcb,
        ycb,
        cb_style,
        transform,
        precincts,
    })
}

fn validate_coding_fields(
    decomp: u8,
    xcb: u8,
    ycb: u8,
    cb_style: u8,
    transform: u8,
) -> Result<(), Error> {
    if decomp > 32 {
        return Err(j2k_error(format!(
            "decomposition level count {decomp} is invalid"
        )));
    }
    // Stored as log2 minus 2: at most 1024 per side and 4096 samples.
    if xcb > 8 || ycb > 8 || xcb + ycb > 8 {
        return Err(j2k_error(format!(
            "code-block exponents {xcb}+{ycb} are invalid"
        )));
    }
    if cb_style & 0xC0 != 0 {
        return Err(j2k_unsupported(format!(
            "code-block style reserved bits 0x{:02X} are not supported",
            cb_style & 0xC0
        )));
    }
    if transform > 1 {
        return Err(j2k_error(format!(
            "wavelet transform selector {transform} is invalid"
        )));
    }
    Ok(())
}

fn parse_coc(payload: &[u8], csiz: usize) -> Result<(usize, CocMarker), Error> {
    let mut pos = 0usize;
    let comp = if csiz < 257 {
        let d = *payload.get(pos).ok_or_else(|| j2k_error("truncated COC"))?;
        pos += 1;
        usize::from(d)
    } else {
        usize::from(read_u16(payload, &mut pos, "COC component")?)
    };
    if comp >= csiz {
        return Err(j2k_error(format!(
            "COC component index {comp} exceeds component count {csiz}"
        )));
    }
    let scoc = *payload.get(pos).ok_or_else(|| j2k_error("truncated COC"))?;
    pos += 1;
    if scoc & 0xFE != 0 {
        return Err(j2k_error(format!(
            "COC Scoc reserved bits are set (0x{scoc:02X})"
        )));
    }
    let decomp = *payload.get(pos).ok_or_else(|| j2k_error("truncated COC"))?;
    pos += 1;
    let xcb = *payload.get(pos).ok_or_else(|| j2k_error("truncated COC"))?;
    pos += 1;
    let ycb = *payload.get(pos).ok_or_else(|| j2k_error("truncated COC"))?;
    pos += 1;
    let cb_style = *payload.get(pos).ok_or_else(|| j2k_error("truncated COC"))?;
    pos += 1;
    let transform = *payload.get(pos).ok_or_else(|| j2k_error("truncated COC"))?;
    pos += 1;
    validate_coding_fields(decomp, xcb, ycb, cb_style, transform)?;
    let numres = usize::from(decomp) + 1;
    if numres > 33 {
        return Err(j2k_error(format!("too many resolution levels: {numres}")));
    }
    let precincts = if scoc & 1 != 0 {
        parse_precincts(
            payload
                .get(pos..)
                .ok_or_else(|| j2k_error("truncated COC precinct sizes"))?,
            numres,
        )?
    } else {
        vec![(15, 15); numres]
    };
    if scoc & 1 != 0 {
        pos += numres;
    }
    if pos != payload.len() {
        return Err(j2k_error("COC segment has unexpected trailing bytes"));
    }
    Ok((
        comp,
        CocMarker {
            decomp,
            xcb,
            ycb,
            cb_style,
            transform,
            precincts,
        },
    ))
}

/// The number of steps is not checked here: QCD may precede COD, a tile may
/// restate only one of them, and QCD may cover the deepest of several
/// components. A step that is needed but missing is an error in `geometry`.
fn parse_quant_payload(payload: &[u8]) -> Result<Quant, Error> {
    let (&sqcd, body) = payload
        .split_first()
        .ok_or_else(|| j2k_error("truncated quantization marker"))?;
    let style = sqcd & 0x1F;
    let guard_bits = sqcd >> 5;
    let steps: Vec<(u8, u16)> = match style {
        QUANT_NONE => {
            if body.iter().any(|&byte| byte & 0x07 != 0) {
                return Err(j2k_error("no-quantization exponent reserved bits are set"));
            }
            body.iter().map(|&byte| (byte >> 3, 0)).collect()
        }
        QUANT_DERIVED | QUANT_EXPOUNDED => {
            let (pairs, rest) = body.as_chunks::<2>();
            if !rest.is_empty() || (style == QUANT_DERIVED && pairs.len() != 1) {
                return Err(j2k_error("quantization marker has an invalid length"));
            }
            pairs
                .iter()
                .map(|&pair| {
                    let value = u16::from_be_bytes(pair);
                    ((value >> 11) as u8, value & 0x07FF)
                })
                .collect()
        }
        other => {
            return Err(j2k_unsupported(format!(
                "quantization style {other} is not supported"
            )));
        }
    };
    if steps.is_empty() || steps.len() > MAX_QUANT_STEPS {
        return Err(j2k_error(format!(
            "quantization marker has {} step sizes, expected 1 to {MAX_QUANT_STEPS}",
            steps.len()
        )));
    }
    Ok(Quant {
        guard_bits,
        style,
        steps,
    })
}

fn parse_qcc(payload: &[u8], csiz: usize) -> Result<(usize, Quant), Error> {
    let mut pos = 0usize;
    let comp = if csiz < 257 {
        let d = *payload.get(pos).ok_or_else(|| j2k_error("truncated QCC"))?;
        pos += 1;
        usize::from(d)
    } else {
        usize::from(read_u16(payload, &mut pos, "QCC component")?)
    };
    if comp >= csiz {
        return Err(j2k_error(format!(
            "QCC component index {comp} exceeds component count {csiz}"
        )));
    }
    let quant = parse_quant_payload(
        payload
            .get(pos..)
            .ok_or_else(|| j2k_error("truncated QCC"))?,
    )?;
    Ok((comp, quant))
}

/// Apply the markers of one header (main, or all tile-part headers of a tile).
///
/// Within a header the component markers win over the default ones whatever
/// their order, and any marker of a tile header wins over the main header
/// (T.800 A.6.1 to A.6.5). Applying the defaults of each header first, and the
/// main header before the tile's, gives exactly that precedence.
pub(super) fn apply_updates(
    coding: &mut TileCoding,
    updates: &[HeaderUpdate],
) -> Result<(), Error> {
    for update in updates {
        match update {
            HeaderUpdate::Cod(cod) => {
                coding.progression = cod.progression;
                coding.layers = cod.layers;
                coding.mct = cod.mct;
                coding.sop = cod.sop;
                coding.eph = cod.eph;
                for component in &mut coding.components {
                    component.decomp = cod.decomp;
                    component.xcb = cod.xcb;
                    component.ycb = cod.ycb;
                    component.cb_style = cod.cb_style;
                    component.transform = cod.transform;
                    component.precincts = cod.precincts.clone();
                }
            }
            HeaderUpdate::Qcd(quant) => {
                for component in &mut coding.components {
                    component.quant = quant.clone();
                }
            }
            HeaderUpdate::Coc(..) | HeaderUpdate::Qcc(..) => {}
        }
    }
    for update in updates {
        match update {
            HeaderUpdate::Coc(index, coc) => {
                let component = coding
                    .components
                    .get_mut(*index)
                    .ok_or_else(|| j2k_error("internal COC component index out of range"))?;
                component.decomp = coc.decomp;
                component.xcb = coc.xcb;
                component.ycb = coc.ycb;
                component.cb_style = coc.cb_style;
                component.transform = coc.transform;
                component.precincts = coc.precincts.clone();
            }
            HeaderUpdate::Qcc(index, quant) => {
                coding
                    .components
                    .get_mut(*index)
                    .ok_or_else(|| j2k_error("internal QCC component index out of range"))?
                    .quant = quant.clone();
            }
            HeaderUpdate::Cod(_) | HeaderUpdate::Qcd(_) => {}
        }
    }
    Ok(())
}

pub(super) fn parse_main_marker(
    marker: u8,
    payload: &[u8],
    siz: &mut Option<Siz>,
    updates: &mut Vec<HeaderUpdate>,
    csiz: usize,
) -> Result<(), Error> {
    match marker {
        SIZ => {
            if siz.is_some() {
                return Err(j2k_error("duplicate SIZ marker"));
            }
            *siz = Some(parse_siz(payload)?);
        }
        COD => {
            let cod = parse_cod(payload)?;
            updates.push(HeaderUpdate::Cod(cod));
        }
        COC => {
            let (comp, coc) = parse_coc(payload, csiz)?;
            updates.push(HeaderUpdate::Coc(comp, coc));
        }
        QCD => {
            updates.push(HeaderUpdate::Qcd(parse_quant_payload(payload)?));
        }
        QCC => {
            let (comp, quant) = parse_qcc(payload, csiz)?;
            updates.push(HeaderUpdate::Qcc(comp, quant));
        }
        TLM | PLM | PLT | CRG | COM => {}
        RGN => {
            return Err(j2k_unsupported(
                "ROI (RGN) marker / region-of-interest coding is not supported",
            ));
        }
        POC => {
            return Err(j2k_unsupported(
                "progression order change (POC) marker is not supported",
            ));
        }
        PPM | PPT => {
            return Err(j2k_unsupported(
                "packed packet headers (PPM/PPT) are not supported",
            ));
        }
        0x50 => {
            return Err(j2k_unsupported(
                "extended codestream capabilities (CAP) are not supported",
            ));
        }
        0x74 | 0x75 | 0x77 => {
            return Err(j2k_unsupported(
                "JPEG 2000 Part 2 MCT/MCC/MCO markers are not supported",
            ));
        }
        other => {
            return Err(j2k_unsupported(format!(
                "unsupported codestream marker FF{other:02X}"
            )));
        }
    }
    Ok(())
}
