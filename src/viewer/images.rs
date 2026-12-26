//! The images as the page draws them: one at a time, read when it asks.

use std::fmt;
use std::sync::{Mutex, OnceLock, PoisonError};

use crate::dicom::{DicomImage, Reading, digest_of, read_frames, whole_file};
use crate::doctor::{Album, MediaInput, slices_to_try, window_of};
use crate::limits::{Gate, Permit};

use super::overall::pictures;

/// Larger sides than this are reduced: no screen shows more, and some
/// browsers do not draw it.
const MAX_SIDE: usize = 4096;
/// The largest image that is sent.
const MAX_PICTURE: usize = 3 * MAX_SIDE * MAX_SIDE;
/// Images that are being sent.
static SENDING: Gate = Gate::new(2 * MAX_PICTURE);

pub(super) struct Images {
    media: MediaInput,
    albums: Vec<Album>,
    /// Those of the series whose images are alike, once one is asked for.
    windows: Vec<OnceLock<Option<(f64, f64)>>>,
    /// The whole body of each series, once it is asked for.
    overalls: Vec<OnceLock<[Vec<u8>; 2]>>,
    /// Its lock also keeps images from being read all at once.
    last: Mutex<Option<Last>>,
}

/// The last file that was read: it may have many images.
struct Last {
    file: usize,
    bytes: Vec<u8>,
}

/// What a route asks for, of a series from 0.
#[derive(Clone, Copy)]
pub(super) enum Place {
    Slice(usize, usize),
    /// The whole body, from the front or from the side.
    Overall(usize, usize),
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
    pub(super) fn new(media: MediaInput, albums: Vec<Album>) -> Self {
        Self {
            media,
            windows: albums.iter().map(|_| OnceLock::new()).collect(),
            overalls: albums.iter().map(|_| OnceLock::new()).collect(),
            albums,
            last: Mutex::new(None),
        }
    }

    /// Waits until there is room for one more.
    pub(super) fn room() -> Permit<'static> {
        SENDING.enter(MAX_PICTURE, usize::MAX)
    }

    /// What `i/<series>/<image>` is, or `i/<series>-all/<image>`: there the
    /// series are numbered from 1, as in the report, and the images from 0.
    pub(super) fn find(&self, route: &str) -> Option<Place> {
        let (series, slice) = route.strip_prefix("i/")?.split_once('/')?;
        let all = series.strip_suffix("-all");
        let series = number(all.unwrap_or(series))?.checked_sub(1)?;
        let slice = number(slice)?;
        let album = self.albums.get(series)?;
        if all.is_some() {
            return (album.overall.is_some() && slice < 2).then_some(Place::Overall(series, slice));
        }
        (slice < album.slices.len()).then_some(Place::Slice(series, slice))
    }

    pub(super) fn picture(&self, place: Place) -> Option<Vec<u8>> {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let (series, slice) = match place {
            Place::Slice(series, slice) => (series, slice),
            Place::Overall(series, view) => {
                return Some(self.overall(series, &mut last)?[view].clone());
            }
        };
        let album = &self.albums[series];
        let shared = self.window(series, &mut last);
        self.read(&mut last, album, slice, |image, frame, samples| {
            let window = match shared {
                Some(window) if !image.is_color() => window,
                _ => window_of(image, frame, samples),
            };
            encode(image, frame, samples, window, album.measurable)
        })
    }

    /// Reads all the slices, only once. If one cannot be read, or is not the
    /// one that was checked, there is no picture.
    fn overall(&self, series: usize, last: &mut Option<Last>) -> Option<&[Vec<u8>; 2]> {
        let made = &self.overalls[series];
        if made.get().is_none() {
            let album = &self.albums[series];
            let overall = album.overall.as_ref()?;
            let made_now = pictures(overall, |slice, work| self.read(last, album, slice, work))?;
            let _ = made.set(made_now);
        }
        made.get()
    }

    /// The same for all the images of a series that are alike, so that the
    /// brightness does not jump: the middle of those of some of them, as one
    /// may ask for something odd.
    fn window(&self, series: usize, last: &mut Option<Last>) -> Option<(f64, f64)> {
        let album = &self.albums[series];
        if !album.alike || album.slices.len() < 2 {
            return None;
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

    /// What `work` makes of an image, if it can be read and is the one that was
    /// checked.
    fn read<T>(
        &self,
        last: &mut Option<Last>,
        album: &Album,
        slice: usize,
        work: impl Fn(&DicomImage, usize, &[u16]) -> T,
    ) -> Option<T> {
        let (file, frame) = album.slices[slice];
        if last.as_ref().is_none_or(|last| last.file != file) {
            // Before, so that there are never two.
            *last = None;
            let bytes = self.media.read_dicom(&self.media.files[file]).ok()?;
            // With another disc in the drive, it may be of another person.
            if album.digests.get(&file) != Some(&digest_of(&bytes)) {
                return None;
            }
            // Otherwise the last of many frames would take much longer.
            let bytes = whole_file(&bytes).unwrap_or(bytes);
            *last = Some(Last { file, bytes });
        }
        let bytes = &last.as_ref()?.bytes;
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

/// What the page needs to draw and measure, as twelve numbers, and then the
/// samples: 16 bits of grey, or 8 of each colour.
fn encode(
    image: &DicomImage,
    frame: usize,
    samples: &[u16],
    (low, high): (f64, f64),
    measurable: bool,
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
    let yes = |yes: bool| f64::from(u8::from(yes));
    let head = [
        width as f64,
        height as f64,
        channels as f64,
        yes(signed),
        slope,
        intercept,
        yes(image.monochrome1),
        low,
        high,
        row_mm,
        col_mm,
        yes(measurable && image.has_geometry),
    ];
    let pixels = width * height;
    let bytes = if channels == 1 {
        2 * pixels
    } else {
        3 * pixels
    };
    let mut out = Vec::with_capacity(size_of_val(&head) + bytes);
    out.extend(head.iter().flat_map(|number| number.to_le_bytes()));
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
