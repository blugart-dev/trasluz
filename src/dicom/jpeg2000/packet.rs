use super::geometry::{BandGeometry, ComponentGeometry, ResolutionGeometry, band_precinct_bounds};
use super::j2k_error;
use super::markers::{Tile, TileCoding};
use crate::error::Error;

const MAX_PACKETS: usize = 4_000_000;
const MAX_CODEBLOCKS_PER_TILE: usize = 1_000_000;

use super::packet_bits::{PacketBitReader, TagTree};

#[derive(Debug, Clone)]
pub(crate) struct CodeblockPacketState {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub band_index: usize,
    pub included: bool,
    pub zero_bitplanes: u32,
    pub lblock: u32,
    pub passes_received: usize,
    pub total_passes: usize,
    pub data: Vec<u8>,
    pub segment_lengths: Vec<usize>,
    pub segment_passes: Vec<usize>,
}

impl CodeblockPacketState {
    pub(crate) fn width(&self) -> usize {
        (self.x1 - self.x0).max(0) as usize
    }

    pub(crate) fn height(&self) -> usize {
        (self.y1 - self.y0).max(0) as usize
    }
}

#[derive(Debug, Clone)]
struct BandPrecinctState {
    cols: usize,
    inclusion: TagTree,
    zero_bitplanes: TagTree,
    codeblocks: Vec<CodeblockPacketState>,
}

#[derive(Debug, Clone)]
struct PrecinctState {
    bands: Vec<BandPrecinctState>,
}

fn init_precinct_state(
    resolution: &ResolutionGeometry,
    px: i32,
    py: i32,
) -> Result<PrecinctState, Error> {
    let mut bands = Vec::with_capacity(resolution.bands.len());
    for (band_index, band) in resolution.bands.iter().enumerate() {
        let (bx0, by0, bx1, by1) = band_precinct_bounds(resolution, band, px, py);
        let (cols, rows, grid_x0, grid_y0) = if bx0 >= bx1 || by0 >= by1 {
            (0usize, 0usize, 0i32, 0i32)
        } else {
            let grid_x0 = bx0.div_euclid(band.cbw) * band.cbw;
            let grid_y0 = by0.div_euclid(band.cbh) * band.cbh;
            let grid_x1 = ceil_div(bx1, band.cbw) * band.cbw;
            let grid_y1 = ceil_div(by1, band.cbh) * band.cbh;
            (
                ((grid_x1 - grid_x0) / band.cbw).max(0) as usize,
                ((grid_y1 - grid_y0) / band.cbh).max(0) as usize,
                grid_x0,
                grid_y0,
            )
        };
        let mut codeblocks = Vec::with_capacity(cols.saturating_mul(rows));
        if cols > 0 && rows > 0 {
            for gy in 0..rows as i32 {
                for gx in 0..cols as i32 {
                    let cell_x0 = grid_x0 + gx * band.cbw;
                    let cell_y0 = grid_y0 + gy * band.cbh;
                    let x0 = cell_x0.max(bx0);
                    let y0 = cell_y0.max(by0);
                    let x1 = (cell_x0 + band.cbw).min(bx1);
                    let y1 = (cell_y0 + band.cbh).min(by1);
                    if x0 >= x1 || y0 >= y1 {
                        return Err(j2k_error("empty code-block in packet grid"));
                    }
                    codeblocks.push(CodeblockPacketState {
                        x0,
                        y0,
                        x1,
                        y1,
                        band_index,
                        included: false,
                        zero_bitplanes: 0,
                        lblock: 0,
                        passes_received: 0,
                        total_passes: 0,
                        data: Vec::new(),
                        segment_lengths: Vec::new(),
                        segment_passes: Vec::new(),
                    });
                }
            }
        }
        bands.push(BandPrecinctState {
            cols,
            inclusion: TagTree::new(cols, rows),
            zero_bitplanes: TagTree::new(cols, rows),
            codeblocks,
        });
    }
    Ok(PrecinctState { bands })
}

fn ceil_div(value: i32, divisor: i32) -> i32 {
    value.div_euclid(divisor) + i32::from(value.rem_euclid(divisor) != 0)
}

struct TileDecodeState {
    components: Vec<ComponentDecodeState>,
}

struct ComponentDecodeState {
    precincts: Vec<Vec<Option<PrecinctState>>>,
}

impl TileDecodeState {
    fn new(geometry: &[ComponentGeometry]) -> Self {
        let components = geometry
            .iter()
            .map(|component| {
                let precincts = component
                    .resolutions
                    .iter()
                    .map(|resolution| vec![None; resolution.num_precincts()])
                    .collect();
                ComponentDecodeState { precincts }
            })
            .collect();
        Self { components }
    }
}

fn floor_log2(value: usize) -> u32 {
    if value <= 1 {
        0
    } else {
        31 - (value as u32).leading_zeros()
    }
}

fn read_num_passes(reader: &mut PacketBitReader<'_>) -> Result<usize, Error> {
    if reader.bit()? == 0 {
        return Ok(1);
    }
    if reader.bit()? == 0 {
        return Ok(2);
    }
    let v = reader.bits(2)?;
    if v < 3 {
        return Ok(3 + v as usize);
    }
    let v = reader.bits(5)?;
    if v < 31 {
        return Ok(6 + v as usize);
    }
    let v = reader.bits(7)?;
    Ok(37 + v as usize)
}

struct PendingContribution {
    band_index: usize,
    codeblock_index: usize,
    lengths: Vec<usize>,
    passes: usize,
}

fn pass_is_raw(style: u8, pass_index: usize) -> bool {
    style & 0x01 != 0 && pass_index >= 10 && !pass_index.is_multiple_of(3)
}

fn segment_pass_counts(start_pass: usize, passes: usize, style: u8) -> Vec<usize> {
    if style & 0x04 != 0 {
        return vec![1; passes];
    }
    if style & 0x01 == 0 {
        return vec![passes];
    }
    let mut counts = Vec::new();
    let mut remaining = passes;
    let mut pass_index = start_pass;
    while remaining > 0 {
        let raw = pass_is_raw(style, pass_index);
        let mut count = 0usize;
        while remaining > 0 && pass_is_raw(style, pass_index + count) == raw {
            count += 1;
            remaining -= 1;
        }
        counts.push(count);
        pass_index += count;
    }
    counts
}

#[allow(clippy::too_many_arguments)]
fn parse_packet_band(
    resolution: &ResolutionGeometry,
    band_index: usize,
    band: &BandGeometry,
    coding: &super::markers::ComponentCoding,
    state: &mut BandPrecinctState,
    reader: &mut PacketBitReader<'_>,
    layer: usize,
    pending: &mut Vec<PendingContribution>,
) -> Result<(), Error> {
    let _ = resolution;
    let _ = band_index;
    if band.is_empty() || state.codeblocks.is_empty() {
        return Ok(());
    }
    let cb_style = coding.cb_style;
    let _ = band;
    for index in 0..state.codeblocks.len() {
        let cb_x = index % state.cols.max(1);
        let cb_y = index / state.cols.max(1);
        let first_inclusion = !state.codeblocks[index].included;
        let included = if first_inclusion {
            let included_value =
                state
                    .inclusion
                    .decode(cb_x, cb_y, (layer as u32).saturating_add(1), reader)?;
            included_value <= layer as u32
        } else {
            reader.bit()? != 0
        };
        if !included {
            continue;
        }
        let cb = &mut state.codeblocks[index];
        if first_inclusion {
            cb.included = true;
            let numbps = band.numbps;
            if numbps == 0 {
                return Err(j2k_error("included code-block has zero bitplanes"));
            }
            let threshold = numbps;
            let zbp = state.zero_bitplanes.decode(cb_x, cb_y, threshold, reader)?;
            if zbp >= numbps {
                return Err(j2k_error(
                    "code-block zero-bitplane count is not smaller than its bitplane count",
                ));
            }
            cb.zero_bitplanes = zbp;
            let bitplanes = numbps - zbp;
            cb.total_passes = (3 * bitplanes).saturating_sub(2) as usize;
            cb.lblock = 3;
        }
        if cb.passes_received >= cb.total_passes {
            return Err(j2k_error(
                "packet includes a code-block with no remaining coding passes",
            ));
        }
        let numpasses = read_num_passes(reader)?;
        if numpasses == 0
            || cb
                .passes_received
                .checked_add(numpasses)
                .is_none_or(|total| total > cb.total_passes)
        {
            return Err(j2k_error(
                "packet header coding pass count exceeds code-block bitplanes",
            ));
        }
        let mut increment = 0u32;
        while reader.bit()? == 1 {
            increment += 1;
            if increment > 31 {
                return Err(j2k_error("code-block length increment is too large"));
            }
        }
        cb.lblock = cb
            .lblock
            .checked_add(increment)
            .filter(|&value| value <= 32)
            .ok_or_else(|| j2k_error("code-block length indicator is too large"))?;
        let segment_passes = segment_pass_counts(cb.passes_received, numpasses, cb_style);
        let mut lengths = Vec::with_capacity(segment_passes.len());
        for &passes in &segment_passes {
            let length_bits = cb.lblock + floor_log2(passes);
            if length_bits == 0 || length_bits > 32 {
                return Err(j2k_error("code-block length field width is invalid"));
            }
            let length = reader.bits(length_bits)? as usize;
            cb.segment_lengths.push(length);
            cb.segment_passes.push(passes);
            lengths.push(length);
        }
        cb.passes_received += numpasses;
        pending.push(PendingContribution {
            band_index,
            codeblock_index: index,
            lengths,
            passes: numpasses,
        });
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn parse_one_packet(
    geometry: &ComponentGeometry,
    resolution: &ResolutionGeometry,
    coding: &super::markers::ComponentCoding,
    tile_coding: &TileCoding,
    state: &mut PrecinctState,
    tile_data: &[u8],
    cursor: &mut usize,
    layer: usize,
    px: i32,
    py: i32,
) -> Result<(), Error> {
    let _ = (px, py);
    if *cursor >= tile_data.len() {
        return Err(j2k_error("truncated tile-part data before packet"));
    }
    if tile_data.get(*cursor..cursor.saturating_add(2)) == Some(&[0xFF, 0x91]) {
        if !tile_coding.sop {
            return Err(j2k_error(
                "SOP marker appears although SOP markers are not allowed by Scod",
            ));
        }
        *cursor += 2;
        let lsop = u16::from_be_bytes([
            *tile_data
                .get(*cursor)
                .ok_or_else(|| j2k_error("truncated SOP marker"))?,
            *tile_data
                .get(*cursor + 1)
                .ok_or_else(|| j2k_error("truncated SOP marker"))?,
        ]);
        if lsop != 4 {
            return Err(j2k_error(format!("SOP marker length {lsop} is not 4")));
        }
        *cursor = cursor
            .checked_add(4)
            .ok_or_else(|| j2k_error("SOP offset overflow"))?;
        if *cursor > tile_data.len() {
            return Err(j2k_error("truncated SOP marker segment"));
        }
    }
    let mut reader = PacketBitReader::new_at(tile_data, *cursor, 0)?;
    let mut pending = Vec::new();
    if reader.bit()? == 0 {
        let header_end = reader.finish_align()?;
        if tile_coding.eph {
            if tile_data.get(header_end..header_end.saturating_add(2)) != Some(&[0xFF, 0x92]) {
                return Err(j2k_error(
                    "EPH marker is missing after packet header although EPH is allowed",
                ));
            }
            *cursor = header_end
                .checked_add(2)
                .ok_or_else(|| j2k_error("packet header offset overflow"))?;
        } else {
            *cursor = header_end;
            if tile_data.get(*cursor..cursor.saturating_add(2)) == Some(&[0xFF, 0x92]) {
                return Err(j2k_error(
                    "EPH marker appears although EPH markers are not allowed by Scod",
                ));
            }
        }
        return Ok(());
    }
    for (band_index, band) in resolution.bands.iter().enumerate() {
        let band_state = state
            .bands
            .get_mut(band_index)
            .ok_or_else(|| j2k_error("internal packet band state mismatch"))?;
        parse_packet_band(
            resolution,
            band_index,
            band,
            coding,
            band_state,
            &mut reader,
            layer,
            &mut pending,
        )?;
    }
    let mut body_start = reader.finish_align()?;
    if body_start > tile_data.len() {
        return Err(j2k_error("packet header extends past tile data"));
    }
    if tile_coding.eph {
        if tile_data.get(body_start..body_start.saturating_add(2)) != Some(&[0xFF, 0x92]) {
            return Err(j2k_error(
                "EPH marker is missing after packet header although EPH is allowed",
            ));
        }
        body_start = body_start
            .checked_add(2)
            .ok_or_else(|| j2k_error("packet header offset overflow"))?;
    } else if tile_data.get(body_start..body_start.saturating_add(2)) == Some(&[0xFF, 0x92]) {
        return Err(j2k_error(
            "EPH marker appears although EPH markers are not allowed by Scod",
        ));
    }
    let total_body: usize = pending.iter().try_fold(0usize, |acc, item| {
        let item_len = item
            .lengths
            .iter()
            .try_fold(0usize, |sum, &length| sum.checked_add(length))
            .ok_or_else(|| j2k_error("packet body length overflow"))?;
        acc.checked_add(item_len)
            .ok_or_else(|| j2k_error("packet body length overflow"))
    })?;
    let end = body_start
        .checked_add(total_body)
        .ok_or_else(|| j2k_error("packet body offset overflow"))?;
    if end > tile_data.len() {
        return Err(j2k_error("packet body extends past tile data"));
    }
    let mut body_pos = body_start;
    for item in pending {
        let band_state = &mut state.bands[item.band_index];
        let cb = &mut band_state.codeblocks[item.codeblock_index];
        for length in item.lengths {
            let bytes = tile_data
                .get(body_pos..body_pos + length)
                .ok_or_else(|| j2k_error("packet body slice out of range"))?;
            cb.data.extend_from_slice(bytes);
            body_pos += length;
        }
        let _ = item.passes;
    }
    *cursor = end;
    let _ = geometry;
    Ok(())
}

struct PacketEntry {
    layer: usize,
    resolution: usize,
    component: usize,
    precinct: usize,
    key: PacketKey,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct PacketKey {
    a: u64,
    b: u64,
    c: u64,
    d: u64,
    e: u64,
}

/// Position at which the position-based progressions (B.12.1.3 to B.12.1.5)
/// visit a precinct. One that starts before the tile is visited at the tile
/// edge, together with those of other resolutions that do the same.
fn precinct_reference_origin(
    component: &ComponentGeometry,
    resolution: &ResolutionGeometry,
    px: i32,
    py: i32,
) -> (u64, u64) {
    let scale = (component.resolutions.len() - 1 - resolution.level).min(32) as u32;
    let x = (i64::from(px) * i64::from(resolution.precinct.pw)).max(0) as u64;
    let y = (i64::from(py) * i64::from(resolution.precinct.ph)).max(0) as u64;
    (
        (x << scale).max(component.x0.max(0) as u64),
        (y << scale).max(component.y0.max(0) as u64),
    )
}

fn build_packet_order(
    geometry: &[ComponentGeometry],
    coding: &TileCoding,
    tile_index: usize,
) -> Result<Vec<PacketEntry>, Error> {
    let layers = coding.layers;
    let mut packets = Vec::new();
    for (component_index, component) in geometry.iter().enumerate() {
        for resolution in &component.resolutions {
            for precinct in 0..resolution.num_precincts() {
                let (px, py) = resolution
                    .precinct_xy(precinct)
                    .ok_or_else(|| j2k_error("precinct index out of range"))?;
                let (ref_x, ref_y) = precinct_reference_origin(component, resolution, px, py);
                for layer in 0..layers {
                    let (a, b, c, d, e) = match coding.progression {
                        0 => (
                            layer as u64,
                            resolution.level as u64,
                            component_index as u64,
                            precinct as u64,
                            0,
                        ),
                        1 => (
                            resolution.level as u64,
                            layer as u64,
                            component_index as u64,
                            precinct as u64,
                            0,
                        ),
                        2 => (
                            resolution.level as u64,
                            ref_y,
                            ref_x,
                            component_index as u64,
                            layer as u64,
                        ),
                        3 => (
                            ref_y,
                            ref_x,
                            component_index as u64,
                            resolution.level as u64,
                            layer as u64,
                        ),
                        4 => (
                            component_index as u64,
                            ref_y,
                            ref_x,
                            resolution.level as u64,
                            layer as u64,
                        ),
                        _ => {
                            return Err(j2k_error(format!(
                                "unsupported progression order {}",
                                coding.progression
                            )));
                        }
                    };
                    packets.push(PacketEntry {
                        layer,
                        resolution: resolution.level,
                        component: component_index,
                        precinct,
                        key: PacketKey { a, b, c, d, e },
                    });
                    if packets.len() > MAX_PACKETS {
                        return Err(Error::over_limit(format!(
                            "JPEG 2000: tile {tile_index} packet count exceeds the limit of {MAX_PACKETS}"
                        )));
                    }
                }
            }
        }
    }
    packets.sort_by_key(|entry| entry.key);
    Ok(packets)
}

fn validate_codeblock_count(geometry: &[ComponentGeometry]) -> Result<(), Error> {
    let mut total = 0usize;
    for (component_index, component) in geometry.iter().enumerate() {
        for resolution in &component.resolutions {
            for precinct in 0..resolution.num_precincts() {
                let (px, py) = resolution
                    .precinct_xy(precinct)
                    .ok_or_else(|| j2k_error("precinct index out of range"))?;
                for band in &resolution.bands {
                    let (bx0, by0, bx1, by1) = band_precinct_bounds(resolution, band, px, py);
                    if bx0 >= bx1 || by0 >= by1 {
                        continue;
                    }
                    let cols = (ceil_div(bx1, band.cbw) - bx0.div_euclid(band.cbw)).max(0) as usize;
                    let rows = (ceil_div(by1, band.cbh) - by0.div_euclid(band.cbh)).max(0) as usize;
                    total = total.saturating_add(cols.saturating_mul(rows));
                    if total > MAX_CODEBLOCKS_PER_TILE {
                        return Err(Error::over_limit(format!(
                            "JPEG 2000: tile code-block count exceeds the limit of {MAX_CODEBLOCKS_PER_TILE} (component {component_index})"
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn parse_tile_packets(
    geometry: &[ComponentGeometry],
    tile: &Tile,
    tile_data: &[u8],
) -> Result<Vec<CodeblockRef>, Error> {
    validate_codeblock_count(geometry)?;
    let entries = build_packet_order(geometry, &tile.coding, tile.index)?;
    let mut state = TileDecodeState::new(geometry);
    let mut cursor = 0usize;
    let mut explicit_packet_count = 0usize;
    for entry in entries {
        let component_geom = geometry
            .get(entry.component)
            .ok_or_else(|| j2k_error("packet component out of range"))?;
        let resolution = component_geom
            .resolutions
            .get(entry.resolution)
            .ok_or_else(|| j2k_error("packet resolution out of range"))?;
        let precinct_slots = state
            .components
            .get_mut(entry.component)
            .and_then(|component| component.precincts.get_mut(entry.resolution))
            .ok_or_else(|| j2k_error("packet precinct table out of range"))?;
        let slot = precinct_slots
            .get_mut(entry.precinct)
            .ok_or_else(|| j2k_error("packet precinct index out of range"))?;
        if slot.is_none() {
            let (px, py) = resolution
                .precinct_xy(entry.precinct)
                .ok_or_else(|| j2k_error("precinct coordinates out of range"))?;
            *slot = Some(init_precinct_state(resolution, px, py)?);
        }
        let precinct_state = slot
            .as_mut()
            .ok_or_else(|| j2k_error("internal precinct state missing"))?;
        let (px, py) = resolution
            .precinct_xy(entry.precinct)
            .ok_or_else(|| j2k_error("precinct coordinates out of range"))?;
        parse_one_packet(
            component_geom,
            resolution,
            &component_geom.coding,
            &tile.coding,
            precinct_state,
            tile_data,
            &mut cursor,
            entry.layer,
            px,
            py,
        )?;
        explicit_packet_count += 1;
    }
    let _ = explicit_packet_count;
    if cursor != tile_data.len() {
        return Err(j2k_error(format!(
            "tile {} has {} trailing byte(s) after its last packet",
            tile.index,
            tile_data.len().saturating_sub(cursor)
        )));
    }
    let mut refs = Vec::new();
    for (component_index, component_state) in state.components.iter().enumerate() {
        let component_geom = &geometry[component_index];
        for (resolution_index, slots) in component_state.precincts.iter().enumerate() {
            let resolution_geom = &component_geom.resolutions[resolution_index];
            for (precinct_index, slot) in slots.iter().enumerate() {
                let Some(precinct_state) = slot else {
                    continue;
                };
                let (px, py) = resolution_geom
                    .precinct_xy(precinct_index)
                    .ok_or_else(|| j2k_error("precinct coordinates out of range"))?;
                let _ = (px, py);
                for band_state in &precinct_state.bands {
                    for cb in &band_state.codeblocks {
                        refs.push(CodeblockRef {
                            component: component_index,
                            resolution: resolution_index,
                            band: cb.band_index,
                            codeblock: cb.clone(),
                        });
                    }
                }
            }
        }
    }
    Ok(refs)
}

#[derive(Debug, Clone)]
pub(crate) struct CodeblockRef {
    pub component: usize,
    pub resolution: usize,
    pub band: usize,
    pub codeblock: CodeblockPacketState,
}
