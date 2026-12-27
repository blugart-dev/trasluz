use super::geometry::{BandGeometry, ComponentGeometry, ResolutionGeometry, band_precinct_bounds};
use super::j2k_error;
use super::markers::{Tile, TileCoding};
use super::order::{check_counts, each_packet, places};
use super::packet_bits::{PacketBitReader, TagTree};
use crate::error::Error;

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

/// What the packet of a layer says of the code-blocks of a band.
///
/// It looks only at those it can change. A stream can have 65,535 layers of one
/// byte each, and to look at a million code-blocks in all of them would never
/// end. Those left out read no bit, as they rest under a node of the tag tree
/// that is already past this layer.
fn parse_packet_band(
    band_index: usize,
    band: &BandGeometry,
    coding: &super::markers::ComponentCoding,
    state: &mut BandPrecinctState,
    reader: &mut PacketBitReader<'_>,
    layer: usize,
    pending: &mut Vec<PendingContribution>,
) -> Result<(), Error> {
    if band.is_empty() || state.codeblocks.is_empty() {
        return Ok(());
    }
    let cols = state.cols;
    let rows = state.codeblocks.len() / cols;
    let mut cb_y = 0;
    while cb_y < rows {
        // The next row where not all rest under the same nodes as in this one.
        let mut least = usize::MAX;
        let mut cb_x = 0;
        while cb_x < cols {
            let included = state.codeblocks[cb_y * cols + cb_x].included;
            let resting = match included {
                true => None,
                false => state.inclusion.rests(cb_x, cb_y, layer as u32 + 1),
            };
            if let Some(level) = resting {
                cb_x = ((cb_x >> level) + 1) << level;
                least = least.min(level);
                continue;
            }
            let at = (band_index, cb_x, cb_y);
            parse_codeblock(at, band, coding, state, reader, layer, pending)?;
            cb_x += 1;
            least = 0;
        }
        cb_y = ((cb_y >> least) + 1) << least;
    }
    Ok(())
}

fn parse_codeblock(
    (band_index, cb_x, cb_y): (usize, usize, usize),
    band: &BandGeometry,
    coding: &super::markers::ComponentCoding,
    state: &mut BandPrecinctState,
    reader: &mut PacketBitReader<'_>,
    layer: usize,
    pending: &mut Vec<PendingContribution>,
) -> Result<(), Error> {
    let cb_style = coding.cb_style;
    let index = cb_y * state.cols + cb_x;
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
        return Ok(());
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

pub(crate) fn parse_tile_packets(
    geometry: &[ComponentGeometry],
    tile: &Tile,
    tile_data: &[u8],
) -> Result<Vec<CodeblockRef>, Error> {
    check_counts(geometry, tile, tile_data.len())?;
    let places = places(geometry, &tile.coding)?;
    let mut state = TileDecodeState::new(geometry);
    let mut cursor = 0usize;
    each_packet(&places, &tile.coding, |entry, layer| {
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
            layer,
            px,
            py,
        )
    })?;
    if cursor != tile_data.len() {
        return Err(j2k_error(format!(
            "tile {} has {} trailing byte(s) after its last packet",
            tile.index,
            tile_data.len().saturating_sub(cursor)
        )));
    }
    let mut refs = Vec::new();
    for (component, component_state) in state.components.into_iter().enumerate() {
        for (resolution, slots) in component_state.precincts.into_iter().enumerate() {
            for band_state in slots.into_iter().flatten().flat_map(|slot| slot.bands) {
                for codeblock in band_state.codeblocks {
                    refs.push(CodeblockRef {
                        component,
                        resolution,
                        band: codeblock.band_index,
                        codeblock,
                    });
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
