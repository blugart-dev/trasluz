//! In what order the packets of a tile come (B.12), and how many there can be.
//!
//! A stream of a few KB can say that it has millions of precincts, layers and
//! code-blocks. What it says is held against its bytes and its pixels before
//! any memory is taken for it.

use super::geometry::{ComponentGeometry, ResolutionGeometry, band_precinct_bounds};
use super::j2k_error;
use super::markers::{Tile, TileCoding};
use crate::error::Error;

/// As many precincts and code-blocks are always read, however small the tile.
const ALWAYS: usize = 65_536;
/// Past that, a precinct for each so many samples of the tile.
const SAMPLES_PER_PRECINCT: usize = 64;
/// Past that, a code-block for each so many samples: the smallest has 16, and
/// fewer where a precinct or an edge cuts it.
const SAMPLES_PER_CODEBLOCK: usize = 8;
const MAX_CODEBLOCKS_PER_TILE: usize = 1_000_000;

/// A precinct, and where the position-based progressions visit it.
pub(super) struct Place {
    pub component: usize,
    pub resolution: usize,
    pub precinct: usize,
    x: u64,
    y: u64,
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

/// The precincts of a tile in the order of its progression.
pub(super) fn places(
    geometry: &[ComponentGeometry],
    coding: &TileCoding,
) -> Result<Vec<Place>, Error> {
    let mut places = Vec::new();
    for (component_index, component) in geometry.iter().enumerate() {
        for resolution in &component.resolutions {
            for precinct in 0..resolution.num_precincts() {
                let (px, py) = resolution
                    .precinct_xy(precinct)
                    .ok_or_else(|| j2k_error("precinct index out of range"))?;
                let (x, y) = precinct_reference_origin(component, resolution, px, py);
                places.push(Place {
                    component: component_index,
                    resolution: resolution.level,
                    precinct,
                    x,
                    y,
                });
            }
        }
    }
    match coding.progression {
        0 | 1 => places.sort_by_key(|at| (at.resolution, at.component, at.precinct)),
        2 => places.sort_by_key(|at| (at.resolution, at.y, at.x, at.component)),
        3 => places.sort_by_key(|at| (at.y, at.x, at.component, at.resolution)),
        4 => places.sort_by_key(|at| (at.component, at.y, at.x, at.resolution)),
        other => {
            return Err(j2k_error(format!("unsupported progression order {other}")));
        }
    }
    Ok(places)
}

/// Every packet in its order: `visit` has the precinct and the layer.
pub(super) fn each_packet(
    places: &[Place],
    coding: &TileCoding,
    mut visit: impl FnMut(&Place, usize) -> Result<(), Error>,
) -> Result<(), Error> {
    // The precincts that come one after another in the same layer.
    let together = |one: &Place, next: &Place| match coding.progression {
        0 => true,
        1 => one.resolution == next.resolution,
        _ => false,
    };
    for group in places.chunk_by(together) {
        for layer in 0..coding.layers {
            for place in group {
                visit(place, layer)?;
            }
        }
    }
    Ok(())
}

/// Refuses a tile with more precincts, packets or code-blocks than its bytes
/// and its pixels have room for.
pub(super) fn check_counts(
    geometry: &[ComponentGeometry],
    tile: &Tile,
    tile_bytes: usize,
) -> Result<(), Error> {
    let samples = geometry.iter().fold(0usize, |sum, component| {
        let width = (component.x1 - component.x0).max(0) as usize;
        let height = (component.y1 - component.y0).max(0) as usize;
        sum.saturating_add(width.saturating_mul(height))
    });
    let index = tile.index;
    let precincts = geometry
        .iter()
        .flat_map(|component| &component.resolutions)
        .fold(0usize, |sum, resolution| {
            sum.saturating_add(resolution.num_precincts())
        });
    let most = ALWAYS.saturating_add(samples / SAMPLES_PER_PRECINCT);
    if precincts > most {
        return Err(Error::over_limit(format!(
            "JPEG 2000: tile {index} has {precincts} precincts, over the limit of {most} for its size"
        )));
    }
    let packets = precincts.saturating_mul(tile.coding.layers);
    if packets > tile_bytes {
        return Err(j2k_error(format!(
            "tile {index} should have {packets} packets and has {tile_bytes} byte(s); each packet takes one at least"
        )));
    }
    let most = ALWAYS
        .saturating_add(samples / SAMPLES_PER_CODEBLOCK)
        .min(MAX_CODEBLOCKS_PER_TILE);
    check_codeblocks(geometry, index, most)
}

fn check_codeblocks(
    geometry: &[ComponentGeometry],
    tile_index: usize,
    most: usize,
) -> Result<(), Error> {
    let ceil_div = |value: i32, by: i32| value.div_euclid(by) + i32::from(value % by != 0);
    let mut total = 0usize;
    for component in geometry {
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
                    if total > most {
                        return Err(Error::over_limit(format!(
                            "JPEG 2000: tile {tile_index} has more code-blocks than the limit of {most} for its size"
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}
