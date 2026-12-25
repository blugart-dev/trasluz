use super::markers::{ComponentCoding, Siz, Tile};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Orientation {
    Ll,
    Hl,
    Lh,
    Hh,
}

impl Orientation {
    pub(crate) const fn quant_index_offset(self) -> usize {
        match self {
            Orientation::Ll => 0,
            Orientation::Hl => 0,
            Orientation::Lh => 1,
            Orientation::Hh => 2,
        }
    }
}

fn ceil_div2(value: i32) -> i32 {
    value.div_euclid(2) + value.rem_euclid(2)
}

fn floor_div2(value: i32) -> i32 {
    value.div_euclid(2)
}

fn ceil_div(value: i32, divisor: i32) -> i32 {
    value.div_euclid(divisor) + i32::from(value.rem_euclid(divisor) != 0)
}

#[derive(Debug, Clone)]
pub(crate) struct BandGeometry {
    pub orientation: Orientation,
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub cbw: i32,
    pub cbh: i32,
    pub quant_exp: u8,
    pub quant_mant: u16,
    pub numbps: u32,
}

impl BandGeometry {
    pub(crate) fn is_empty(&self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }

    pub(crate) fn width(&self) -> usize {
        (self.x1 - self.x0).max(0) as usize
    }

    pub(crate) fn height(&self) -> usize {
        (self.y1 - self.y0).max(0) as usize
    }
}

#[derive(Debug, Clone)]
pub(crate) struct PrecinctGrid {
    pub pw: i32,
    pub ph: i32,
    pub px0: i32,
    pub py0: i32,
    pub nx: i32,
    pub ny: i32,
}

#[derive(Debug, Clone)]
pub(crate) struct ResolutionGeometry {
    pub level: usize,
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub precinct: PrecinctGrid,
    pub bands: Vec<BandGeometry>,
}

impl ResolutionGeometry {
    pub(crate) fn num_precincts(&self) -> usize {
        (self.precinct.nx.max(0) as usize).saturating_mul(self.precinct.ny.max(0) as usize)
    }

    pub(crate) fn precinct_xy(&self, index: usize) -> Option<(i32, i32)> {
        let nx = self.precinct.nx.max(0) as usize;
        if index >= self.num_precincts() || nx == 0 {
            return None;
        }
        Some((
            self.precinct.px0 + (index % nx) as i32,
            self.precinct.py0 + (index / nx) as i32,
        ))
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ComponentGeometry {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub coding: ComponentCoding,
    pub resolutions: Vec<ResolutionGeometry>,
}

impl ComponentGeometry {
    pub(crate) fn new(tile: &Tile, coding: &ComponentCoding) -> Result<Self, crate::error::Error> {
        let x0 =
            i32::try_from(tile.x0).map_err(|_| super::j2k_error("tile coordinate overflow"))?;
        let y0 =
            i32::try_from(tile.y0).map_err(|_| super::j2k_error("tile coordinate overflow"))?;
        let x1 =
            i32::try_from(tile.x1).map_err(|_| super::j2k_error("tile coordinate overflow"))?;
        let y1 =
            i32::try_from(tile.y1).map_err(|_| super::j2k_error("tile coordinate overflow"))?;
        if x0 >= x1 || y0 >= y1 {
            return Err(super::j2k_error("tile has an empty component region"));
        }
        let numres = usize::from(coding.decomp) + 1;
        if coding.precincts.len() != numres {
            return Err(super::j2k_error(
                "precinct list length does not match resolution levels",
            ));
        }
        let mut res_bounds = vec![(x0, y0, x1, y1); numres];
        for level in (0..numres.saturating_sub(1)).rev() {
            let (nx0, ny0, nx1, ny1) = res_bounds[level + 1];
            res_bounds[level] = (
                ceil_div2(nx0),
                ceil_div2(ny0),
                ceil_div2(nx1),
                ceil_div2(ny1),
            );
        }
        let mut resolutions = Vec::with_capacity(numres);
        for level in 0..numres {
            let (rx0, ry0, rx1, ry1) = res_bounds[level];
            let (ppx, ppy) = coding.precincts[level];
            if level > 0 && (ppx == 0 || ppy == 0) {
                return Err(super::j2k_error(
                    "precinct exponent must be positive for detail resolutions",
                ));
            }
            let cell_exp_x = if level == 0 { ppx } else { ppx - 1 };
            let cell_exp_y = if level == 0 { ppy } else { ppy - 1 };
            let cbw_exp = (coding.xcb + 2).min(cell_exp_x);
            let cbh_exp = (coding.ycb + 2).min(cell_exp_y);
            let cbw = 1i32
                .checked_shl(u32::from(cbw_exp))
                .ok_or_else(|| super::j2k_error("code-block width exponent overflow"))?;
            let cbh = 1i32
                .checked_shl(u32::from(cbh_exp))
                .ok_or_else(|| super::j2k_error("code-block height exponent overflow"))?;
            let pw = 1i32
                .checked_shl(u32::from(ppx))
                .ok_or_else(|| super::j2k_error("precinct width exponent overflow"))?;
            let ph = 1i32
                .checked_shl(u32::from(ppy))
                .ok_or_else(|| super::j2k_error("precinct height exponent overflow"))?;
            let (px0, py0, nx, ny) = if rx0 >= rx1 || ry0 >= ry1 {
                (0, 0, 0, 0)
            } else {
                let px0 = rx0.div_euclid(pw);
                let py0 = ry0.div_euclid(ph);
                let px1 = ceil_div(rx1, pw);
                let py1 = ceil_div(ry1, ph);
                if px1 <= px0 || py1 <= py0 {
                    return Err(super::j2k_error("resolution has no precincts"));
                }
                (px0, py0, px1 - px0, py1 - py0)
            };
            let precinct = PrecinctGrid {
                pw,
                ph,
                px0,
                py0,
                nx,
                ny,
            };
            let mut bands = Vec::new();
            if level == 0 {
                let quant_index = 0usize;
                let quant_exp = *coding
                    .quant
                    .exponents
                    .get(quant_index)
                    .ok_or_else(|| super::j2k_error("missing LL quantization exponent"))?;
                let quant_mant = *coding
                    .quant
                    .mantissas
                    .get(quant_index)
                    .ok_or_else(|| super::j2k_error("missing LL quantization mantissa"))?;
                bands.push(make_band(
                    Orientation::Ll,
                    rx0,
                    ry0,
                    rx1,
                    ry1,
                    coding,
                    cbw,
                    cbh,
                    quant_exp,
                    quant_mant,
                ));
            } else {
                let (lx0, ly0, lx1, ly1) = res_bounds[level - 1];
                let hx0 = floor_div2(rx0);
                let hy0 = floor_div2(ry0);
                let hx1 = floor_div2(rx1);
                let hy1 = floor_div2(ry1);
                let base_quant = 1 + 3 * (level - 1);
                for (orientation, bx0, by0, bx1, by1) in [
                    (Orientation::Hl, hx0, ly0, hx1, ly1),
                    (Orientation::Lh, lx0, hy0, lx1, hy1),
                    (Orientation::Hh, hx0, hy0, hx1, hy1),
                ] {
                    let quant_index = base_quant + orientation.quant_index_offset();
                    let quant_exp =
                        *coding.quant.exponents.get(quant_index).ok_or_else(|| {
                            super::j2k_error("missing subband quantization exponent")
                        })?;
                    let quant_mant =
                        *coding.quant.mantissas.get(quant_index).ok_or_else(|| {
                            super::j2k_error("missing subband quantization mantissa")
                        })?;
                    bands.push(make_band(
                        orientation,
                        bx0,
                        by0,
                        bx1,
                        by1,
                        coding,
                        cbw,
                        cbh,
                        quant_exp,
                        quant_mant,
                    ));
                }
            }
            resolutions.push(ResolutionGeometry {
                level,
                x0: rx0,
                y0: ry0,
                x1: rx1,
                y1: ry1,
                precinct,
                bands,
            });
        }
        Ok(Self {
            x0,
            y0,
            x1,
            y1,
            coding: coding.clone(),
            resolutions,
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn make_band(
    orientation: Orientation,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    coding: &ComponentCoding,
    cbw: i32,
    cbh: i32,
    quant_exp: u8,
    quant_mant: u16,
) -> BandGeometry {
    let guard_bits = coding.quant.guard_bits;
    let numbps = u32::from(guard_bits) + u32::from(quant_exp);
    let numbps = numbps.saturating_sub(1);
    BandGeometry {
        orientation,
        x0,
        y0,
        x1,
        y1,
        cbw,
        cbh,
        quant_exp,
        quant_mant,
        numbps,
    }
}

pub(crate) fn band_precinct_bounds(
    resolution: &ResolutionGeometry,
    band: &BandGeometry,
    px: i32,
    py: i32,
) -> (i32, i32, i32, i32) {
    let pw = i64::from(resolution.precinct.pw);
    let ph = i64::from(resolution.precinct.ph);
    let rel_x = i64::from(px - resolution.precinct.px0);
    let rel_y = i64::from(py - resolution.precinct.py0);
    let tl_prc_x = i64::from(resolution.precinct.px0) * pw;
    let tl_prc_y = i64::from(resolution.precinct.py0) * ph;
    let (group_x0, cell_w) = if resolution.level == 0 {
        (tl_prc_x, pw)
    } else {
        ((tl_prc_x + 1) >> 1, pw >> 1)
    };
    let (group_y0, cell_h) = if resolution.level == 0 {
        (tl_prc_y, ph)
    } else {
        ((tl_prc_y + 1) >> 1, ph >> 1)
    };
    let clamp =
        |value: i64| -> i32 { value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32 };
    let x0 = clamp(group_x0 + rel_x * cell_w);
    let y0 = clamp(group_y0 + rel_y * cell_h);
    let x1 = clamp(group_x0 + (rel_x + 1) * cell_w);
    let y1 = clamp(group_y0 + (rel_y + 1) * cell_h);
    (
        x0.max(band.x0),
        y0.max(band.y0),
        x1.min(band.x1),
        y1.min(band.y1),
    )
}

pub(crate) fn tile_components(
    tile: &Tile,
    siz: &Siz,
) -> Result<Vec<ComponentGeometry>, crate::error::Error> {
    if tile.coding.components.len() != siz.components.len() {
        return Err(super::j2k_error(
            "tile component coding count does not match SIZ component count",
        ));
    }
    tile.coding
        .components
        .iter()
        .map(|coding| ComponentGeometry::new(tile, coding))
        .collect()
}
