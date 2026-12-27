//! The images as the page draws them: one at a time, read when it asks.

use std::fmt;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};

use crate::dicom::{
    DicomImage, Reading, Region, Scale, configured_decode_memory_budget, digest_of, read_frames,
    whole_file,
};
use crate::doctor::{Album, Checked, Grid, MediaInput, Unit, slices_to_try, window_of};
use crate::limits::{Gate, Permit};

use super::cuts::Cut;
use super::fusion::{self, Canvas};
use super::overall::pictures;
use super::places::Places;
use super::sides::{position, sides};
use super::solid::Solid;
use super::voi::{self, Ball, Rule};

/// Larger sides than this are reduced: no screen shows more, and some
/// browsers do not draw it.
const MAX_SIDE: usize = 4096;
/// The largest image that is sent.
const MAX_PICTURE: usize = 3 * MAX_SIDE * MAX_SIDE;
/// Of a PET, from air to where most of what stands out is. The liver has
/// about 2 and is not white.
pub(super) const SUV_WINDOW: (f64, f64) = (0.0, 7.0);
/// Of a PET, the part of the light values above which it is the body.
const BODY: f64 = 0.1;
/// Images that are being sent.
static SENDING: Gate = Gate::new(2 * MAX_PICTURE);

pub(super) struct Images {
    media: MediaInput,
    albums: Vec<Album>,
    places: Places,
    /// Those of the series whose images are alike, once one is asked for.
    windows: Vec<OnceLock<Option<(f64, f64)>>>,
    /// The whole body of each series, once it is asked for.
    overalls: Vec<OnceLock<[Vec<u8>; 2]>>,
    /// Its lock also keeps images from being read all at once.
    last: Mutex<Last>,
    /// The series that are whole in memory, the one that was used last at the
    /// end. It is locked after `last`.
    solids: Mutex<Vec<(usize, Arc<Solid>)>>,
    /// One ball is measured at a time. It is locked before `solids`.
    measuring: Mutex<()>,
}

/// The last file that was read, as it may have many images, and the one before:
/// two series may be side by side.
#[derive(Default)]
pub(super) struct Last(Vec<(usize, Vec<u8>)>);

impl Last {
    /// Larger than this, a file is kept alone.
    const MOST: usize = 128 << 20;

    fn has(&mut self, file: usize) -> bool {
        // The last one goes at the end.
        self.0.sort_by_key(|(kept, _)| *kept == file);
        self.0.last().is_some_and(|(kept, _)| *kept == file)
    }

    /// Makes room for another one, before it is read.
    fn forget(&mut self) {
        self.0.drain(..self.0.len().saturating_sub(1));
        self.0.retain(|(_, bytes)| bytes.len() <= Self::MOST);
    }

    fn keep(&mut self, file: usize, bytes: Vec<u8>) {
        if bytes.len() > Self::MOST {
            self.0.clear();
        }
        self.0.push((file, bytes));
    }
}

/// What a route asks for, of a series from 0.
#[derive(Clone, Copy)]
pub(super) enum Place {
    Slice(usize, usize),
    /// The whole body, from the front or from the side.
    Overall(usize, usize),
    /// Across the slices.
    Cut(usize, Cut, usize),
    /// A PET at the points of a slice or of a cut of another series.
    Over(usize, usize, Option<Cut>, usize),
}

impl fmt::Debug for Images {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Images of {} series", self.albums.len())
    }
}

/// A number as this program writes it: `7`, and not `07` or `+7`.
fn number(text: &str) -> Option<usize> {
    let number: usize = text.parse().ok()?;
    (number.to_string() == text).then_some(number)
}

impl Images {
    pub(super) fn new(checked: Checked, places: Places) -> Self {
        let Checked { media, albums, .. } = checked;
        Self {
            media,
            places,
            windows: albums.iter().map(|_| OnceLock::new()).collect(),
            overalls: albums.iter().map(|_| OnceLock::new()).collect(),
            albums,
            last: Mutex::default(),
            solids: Mutex::default(),
            measuring: Mutex::default(),
        }
    }

    /// Waits until there is room for one more.
    pub(super) fn room() -> Permit<'static> {
        SENDING.enter(MAX_PICTURE, usize::MAX)
    }

    /// Forgets the series that are whole in memory: nobody is looking at them.
    pub(super) fn rest(&self) {
        let mut solids = self.solids.lock().unwrap_or_else(PoisonError::into_inner);
        solids.clear();
    }

    /// `<series>` or `<series>-<cut>`.
    fn cut(&self, text: &str) -> Option<(usize, Option<Cut>)> {
        let (series, name) = match text.split_once('-') {
            Some((series, name)) => (series, Some(name)),
            None => (text, None),
        };
        let series = number(series)?.checked_sub(1)?;
        let album = self.albums.get(series)?;
        let cut = match name {
            Some(name) => Some(Cut::named(usable_grid(album)?, name)?),
            None => None,
        };
        Some((series, cut))
    }

    /// Where the images of `p/<series>` are in the body, or its cuts.
    pub(super) fn planes(&self, route: &str) -> Option<Vec<u8>> {
        let (series, cut) = self.cut(route.strip_prefix("p/")?)?;
        Some(self.places.of(series, &self.albums[series], cut))
    }

    /// What `i/<series>/<image>` is, `i/<series>-all/<image>` or
    /// `i/<series>-<cut>/<image>`: there the series are numbered from 1, as in
    /// the report, and the images from 0. In `f/<series>/<series>/<image>`, the
    /// first one is over an image of the other.
    pub(super) fn find(&self, route: &str) -> Option<Place> {
        if let Some(route) = route.strip_prefix("f/") {
            let (pet, under) = route.split_once('/')?;
            let pet = number(pet)?.checked_sub(1)?;
            let (series, cut, at) = match self.find(&format!("i/{under}"))? {
                Place::Slice(series, at) => (series, None, at),
                Place::Cut(series, cut, at) => (series, Some(cut), at),
                _ => return None,
            };
            let fits = goes_over(self.albums.get(pet)?, &self.albums[series])
                && self.places.together(pet, series);
            return fits.then_some(Place::Over(pet, series, cut, at));
        }
        let (series, slice) = route.strip_prefix("i/")?.split_once('/')?;
        let slice = number(slice)?;
        if let Some(series) = series.strip_suffix("-all") {
            let series = number(series)?.checked_sub(1)?;
            let there = self.albums.get(series)?.overall.is_some() && slice < 2;
            return there.then_some(Place::Overall(series, slice));
        }
        let (series, cut) = self.cut(series)?;
        let album = &self.albums[series];
        match cut {
            Some(cut) => {
                (slice < cut.count(album.grid.as_ref()?)).then_some(Place::Cut(series, cut, slice))
            }
            None => (slice < album.slices.len()).then_some(Place::Slice(series, slice)),
        }
    }

    /// What `v/<series>/<image>/<x>/<y>/<radius>/<rule>` asks for: a ball of a PET
    /// with its middle in a point of an image of it, in pixels, and its radius in
    /// mm. Only of one with SUV.
    pub(super) fn ball(&self, route: &str) -> Option<(usize, Ball, Rule)> {
        let mut parts = route.strip_prefix("v/")?.split('/');
        let mut next = || parts.next();
        let place = self.find(&format!("i/{}/{}", next()?, next()?))?;
        let [x, y, radius] = [next()?, next()?, next()?].map(voi::decimal);
        let rule = Rule::named(next()?)?;
        if next().is_some() {
            return None;
        }
        let (series, cut, at) = match place {
            Place::Slice(series, at) => (series, None, at),
            Place::Cut(series, cut, at) => (series, Some(cut), at),
            _ => return None,
        };
        let is_known = matches!(self.albums[series].unit, Unit::Suv(_));
        let canvas = self.canvas(series, cut, at).filter(|_| is_known)?;
        let [u, v] = [x? / canvas.size[0] as f64, y? / canvas.size[1] as f64];
        let ball = Ball {
            center: std::array::from_fn(|axis| {
                canvas.corner[axis] + u * canvas.across[axis] + v * canvas.down[axis]
            }),
            radius: radius?,
        };
        let is_in = u <= 1.0 && v <= 1.0 && ball.is_sensible();
        is_in.then_some((series, ball, rule))
    }

    /// What there is inside it, as JSON. It may take a second, and the images do
    /// not wait for it.
    pub(super) fn uptake(&self, (series, ball, rule): (usize, Ball, Rule)) -> Option<Vec<u8>> {
        let _alone = self
            .measuring
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let factor = self.albums[series].unit.factor();
        let (solid, grid) = self.solid(series)?;
        Some(voi::answer(&solid, grid, factor, ball, rule))
    }

    /// A whole series, which stays in memory with the one that was used before: a PET
    /// may be over a CT.
    fn solid(&self, series: usize) -> Option<(Arc<Solid>, &Grid)> {
        let album = &self.albums[series];
        let grid = usable_grid(album)?;
        let mut solids = self.solids.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(at) = solids.iter().position(|(one, _)| *one == series) {
            solids[at..].rotate_left(1);
        } else {
            // Room for it before it is read.
            let bytes = Solid::bytes(album, grid);
            let fits = solids.last().is_some_and(|(other, _)| {
                let other = &self.albums[*other];
                let theirs = other.grid.as_ref().map(|grid| Solid::bytes(other, grid));
                theirs.is_some_and(|theirs| theirs.saturating_add(bytes) <= most_bytes())
            });
            let rest = solids.len() - usize::from(fits);
            solids.drain(..rest).for_each(|(_, old)| wait_for(old));
            solids.push((series, Arc::new(Solid::load(self, album, grid)?)));
        }
        let (_, solid) = solids.last()?;
        Some((Arc::clone(solid), grid))
    }

    pub(super) fn picture(&self, place: Place) -> Option<Vec<u8>> {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let (series, slice) = match place {
            Place::Slice(series, slice) => (series, slice),
            Place::Overall(series, view) => {
                return Some(self.overall(series, &mut last)?[view].clone());
            }
            Place::Cut(series, cut, at) => {
                let window = self.window(series, &mut last).unwrap_or((0.0, 1.0));
                let album = &self.albums[series];
                let (solid, grid) = self.solid(series)?;
                return Some(cut.picture(grid, at, &solid, album, window));
            }
            Place::Over(pet, series, cut, at) => {
                let window = self.window(pet, &mut last).unwrap_or((0.0, 1.0));
                let unit = self.albums[pet].unit;
                let canvas = self.canvas(series, cut, at)?;
                let (solid, grid) = self.solid(pet)?;
                return Some(fusion::picture(&solid, grid, unit, window, &canvas));
            }
        };
        let album = &self.albums[series];
        let shared = self.window(series, &mut last);
        self.read(&mut last, album, slice, |image, frame, samples| {
            let window = match shared {
                Some(window) if !image.is_color() => window,
                _ => window_of(image, frame, samples),
            };
            encode(image, frame, samples, window, album)
        })
    }

    /// Where the pixels of an image are.
    fn canvas(&self, series: usize, cut: Option<Cut>, at: usize) -> Option<Canvas> {
        let album = &self.albums[series];
        let grid = usable_grid(album)?;
        let ([corner, across, down], size) = match cut {
            Some(cut) => (cut.place(grid, at), cut.size(grid)),
            None => {
                let place = album.places[at]?;
                ([place.corner, place.across, place.down], grid.image)
            }
        };
        Some(Canvas {
            corner,
            across,
            down,
            size,
        })
    }

    /// Reads all the slices, only once. If one cannot be read, or is not the
    /// one that was checked, there is no picture.
    fn overall(&self, series: usize, last: &mut Last) -> Option<&[Vec<u8>; 2]> {
        let made = &self.overalls[series];
        if made.get().is_none() {
            let album = &self.albums[series];
            let overall = album.overall.as_ref()?;
            let made_now = pictures(overall, album.unit, |slice, work| {
                self.read(last, album, slice, work)
            })?;
            let _ = made.set(made_now);
        }
        made.get()
    }

    /// The same for all the images of a series that are alike, so that the
    /// brightness does not jump: the middle of those of some of them, as one
    /// may ask for something odd.
    fn window(&self, series: usize, last: &mut Last) -> Option<(f64, f64)> {
        let album = &self.albums[series];
        if !album.alike || album.slices.len() < 2 && !album.is_pet {
            return None;
        }
        if let Unit::Suv(factor) = album.unit {
            return Some((SUV_WINDOW.0 / factor, SUV_WINDOW.1 / factor));
        }
        if album.is_pet {
            return *self.windows[series].get_or_init(|| self.pet_window(album, last));
        }
        *self.windows[series].get_or_init(|| {
            let mut lows = Vec::new();
            let mut highs = Vec::new();
            for slice in slices_to_try(album.slices.len()) {
                let window = self.read(last, album, slice, |image, frame, samples| {
                    (!image.is_color()).then(|| window_of(image, frame, samples))
                });
                if let Some((low, high)) = window.flatten() {
                    lows.push(low);
                    highs.push(high);
                }
            }
            lows.sort_unstable_by(f64::total_cmp);
            highs.sort_unstable_by(f64::total_cmp);
            let middle = lows.len() / 2;
            Some((*lows.get(middle)?, *highs.get(middle)?))
        })
    }

    /// Of a PET without SUV, nearly the same. The mean of a body is about 1; of
    /// a head alone it is more, and there is nothing much lighter than it.
    fn pet_window(&self, album: &Album, last: &mut Last) -> Option<(f64, f64)> {
        let mut values = Vec::new();
        for slice in slices_to_try(album.slices.len()) {
            let some = self.read(last, album, slice, |image, frame, samples| {
                let every = samples.len().div_ceil(1 << 18).max(1);
                let some = samples.iter().step_by(every);
                let scale = Scale::of(image, frame)?;
                Some(some.map(|&one| scale.value(one)).collect::<Vec<_>>())
            });
            values.extend(some.flatten().unwrap_or_default());
        }
        values.sort_unstable_by(f64::total_cmp);
        let part = |part: f64| values.get((values.len() as f64 * part) as usize).copied();
        let (light, lightest) = (part(0.99)?, part(0.999)?);
        let body = &values[values.partition_point(|value| *value <= light * BODY)..];
        let mean = body.iter().sum::<f64>() / body.len() as f64;
        let white = (mean * SUV_WINDOW.1).min(lightest);
        (white > 0.0 && white.is_finite()).then_some((0.0, white))
    }

    /// What `work` makes of an image, if it can be read and is the one that was
    /// checked.
    pub(super) fn read<T>(
        &self,
        last: &mut Last,
        album: &Album,
        slice: usize,
        work: impl Fn(&DicomImage, usize, &[u16]) -> T,
    ) -> Option<T> {
        let (file, frame) = album.slices[slice];
        if !last.has(file) {
            last.forget();
            let bytes = self.media.read_dicom(&self.media.files[file]).ok()?;
            // With another disc in the drive, it may be of another person.
            if album.digests.get(&file) != Some(&digest_of(&bytes)) {
                return None;
            }
            // Otherwise the last of many frames would take much longer.
            let bytes = whole_file(&bytes).unwrap_or(bytes);
            last.keep(file, bytes);
        }
        let (_, bytes) = last.0.last()?;
        Reading::ALL.into_iter().find_map(|reading| {
            let mut made = None;
            let read = read_frames(bytes, &[frame], reading, |image, frame, samples| {
                made = Some(work(image, frame, &samples?));
                Ok(())
            });
            made.filter(|_| read.is_ok())
        })
    }
}

/// Until nobody else uses a series, which is then forgotten: who does needs nothing
/// more to end.
fn wait_for(old: Arc<Solid>) {
    while Arc::strong_count(&old) > 1 {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The most that whole series may take in memory.
fn most_bytes() -> usize {
    configured_decode_memory_budget().unwrap_or_default()
}

/// The grid of a series that fits in memory.
pub(super) fn usable_grid(album: &Album) -> Option<&Grid> {
    let grid = album.grid.as_deref()?;
    (Solid::bytes(album, grid) <= most_bytes()).then_some(grid)
}

/// Whether the values of a series mean something in colour over the images of
/// another: a PET over a scan that shows where things are.
pub(super) fn goes_over(pet: &Album, under: &Album) -> bool {
    pet.is_pet && usable_grid(pet).is_some() && !under.is_pet && usable_grid(under).is_some()
}

/// Mean of each block of `factor` by `factor` samples of one channel.
fn reduce(
    [width, height]: [usize; 2],
    factor: usize,
    value: impl Fn(usize) -> i32,
) -> impl Iterator<Item = i32> {
    let span = move |at: usize, side: usize| at * factor..((at + 1) * factor).min(side);
    (0..height.div_ceil(factor)).flat_map(move |y| {
        (0..width.div_ceil(factor))
            .map(|x| {
                let (rows, cols) = (span(y, height), span(x, width));
                let count = (rows.len() * cols.len()) as f64;
                let sum: i64 = rows
                    .flat_map(|row| cols.clone().map(move |col| row * width + col))
                    .map(|pixel| i64::from(value(pixel)))
                    .sum();
                (sum as f64 / count).round() as i32
            })
            .collect::<Vec<_>>()
    })
}

/// What goes before the samples: thirteen numbers, and what cannot be a number
/// as JSON. The last of them is the length of that, with the spaces that the
/// browser needs so that the samples begin at a multiple of 8.
pub(super) fn begin(head: &[f64; 12], more: &Value, samples: usize) -> Vec<u8> {
    let mut more = more.to_string();
    let length = more.len().next_multiple_of(8);
    more.extend(std::iter::repeat_n(' ', length - more.len()));
    let mut out = Vec::with_capacity(13 * 8 + length + samples);
    let numbers = head.iter().copied().chain([length as f64]);
    out.extend(numbers.flat_map(|number| number.to_le_bytes()));
    out.extend(more.as_bytes());
    out
}

/// The parts of an ultrasound picture, with where they begin and end and the
/// height and width of a pixel in each one: 0 if there it is not of the body.
/// None if one goes out of the picture: it was made smaller after it was
/// calibrated, and the size of the pixels is that of before. Some count the last
/// row and column from one.
fn regions(image: &DicomImage, factor: usize) -> Vec<[f64; 6]> {
    let fits = |region: &Region| {
        let [_, _, right, bottom] = region.bounds.map(|end| end as usize);
        right <= image.cols && bottom <= image.rows
    };
    if !image.details.regions.iter().all(fits) {
        return Vec::new();
    }
    let factor = factor as f64;
    let part = |region: &Region| {
        let [left, top, right, bottom] = region.bounds.map(f64::from);
        let mm = region.pixel_mm.filter(|_| region.is_tissue);
        let [row_mm, col_mm] = mm.unwrap_or_default().map(|mm| mm * factor);
        let ends = [left, top, right + 1.0, bottom + 1.0].map(|end| end / factor);
        [ends[0], ends[1], ends[2], ends[3], row_mm, col_mm]
    };
    image.details.regions.iter().map(part).collect()
}

/// What the page needs to draw, measure and say of an image, and then the
/// samples: 16 bits of grey, or 8 of each colour.
fn encode(
    image: &DicomImage,
    frame: usize,
    samples: &[u16],
    (low, high): (f64, f64),
    album: &Album,
) -> Vec<u8> {
    let size = [image.cols, image.rows];
    let channels = if image.is_color() { 3 } else { 1 };
    let factor = size.map(|side| side.div_ceil(MAX_SIDE));
    let factor = factor[0].max(factor[1]).max(1);
    let [width, height] = size.map(|side| side.div_ceil(factor));
    let signed = image.pixel_representation == 1 && channels == 1;
    let metadata = image.frame_metadata.get(frame);
    let (slope, intercept) = metadata.map_or((1.0, 0.0), |frame| {
        (frame.rescale_slope, frame.rescale_intercept)
    });
    let [row_mm, col_mm] = image.pixel_shape(frame).map(|mm| mm * factor as f64);
    let measurable = album.measurable && image.has_geometry;
    let unit = if channels == 1 {
        album.unit.factor()
    } else {
        1.0
    };
    let yes = |yes: bool| f64::from(u8::from(yes));
    let thickness = metadata
        .filter(|_| image.has_geometry)
        .and_then(|frame| frame.slice_thickness_mm)
        .filter(|mm| *mm > 0.0);
    let head = [
        width as f64,
        height as f64,
        channels as f64,
        yes(signed),
        slope * unit,
        intercept * unit,
        yes(image.monochrome1),
        low * unit,
        high * unit,
        row_mm,
        col_mm,
        yes(measurable),
    ];
    let more = json!({
        "unit": if channels == 1 { album.unit.name() } else { "" },
        "sides": sides(image, frame),
        // With a scale for all of the image, no part needs its own.
        "regions": if measurable { Vec::new() } else { regions(image, factor) },
        "reduced": factor > 1,
        // Whether its pixels are those of the file: otherwise the page cannot
        // say what there is inside an area.
        "areas": factor == 1,
        "position": position(image, frame),
        "thickness": thickness,
    });
    let pixels = width * height;
    let bytes = if channels == 1 {
        2 * pixels
    } else {
        3 * pixels
    };
    let mut out = begin(&head, &more, bytes);
    if factor == 1 {
        // Almost all of them, and a clip needs many in a second.
        match channels {
            1 => out.extend(samples.iter().flat_map(|sample| sample.to_le_bytes())),
            _ => {
                let samples = samples.iter().map(|&sample| i32::from(sample));
                out.extend(samples.map(|sample| image.color_byte(sample)));
            }
        }
        return out;
    }
    if channels == 1 {
        let value = |pixel: usize| match signed {
            true => i32::from(samples[pixel] as i16),
            false => i32::from(samples[pixel]),
        };
        out.extend(reduce(size, factor, value).flat_map(|value| (value as u16).to_le_bytes()));
        return out;
    }
    let planes = [0, 1, 2].map(|channel| {
        let value = move |pixel: usize| {
            i32::from(image.color_byte(i32::from(samples[pixel * 3 + channel])))
        };
        reduce(size, factor, value)
    });
    let [red, green, blue] = planes;
    out.extend(
        red.zip(green)
            .zip(blue)
            .flat_map(|((red, green), blue)| [red, green, blue].map(|value| value as u8)),
    );
    out
}
