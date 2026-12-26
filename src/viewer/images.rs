//! The images as the page draws them: one at a time, read when it asks.

use std::fmt;
use std::sync::{Mutex, PoisonError};

use crate::dicom::{DicomImage, Reading, read_frames};
use crate::doctor::{Album, MediaInput, window_of};
use crate::limits::{Gate, Permit};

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
    /// The last file that was read: it may have many images. Its lock also
    /// keeps them from being read all at once.
    last: Mutex<Option<(usize, Vec<u8>)>>,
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
            albums,
            last: Mutex::new(None),
        }
    }

    /// Waits until there is room for one more.
    pub(super) fn room() -> Permit<'static> {
        SENDING.enter(MAX_PICTURE, usize::MAX)
    }

    /// The image of `i/<series>/<image>`: series from 1, as in the report,
    /// and images from 0.
    pub(super) fn find(&self, route: &str) -> Option<(&Album, usize)> {
        let (series, slice) = route.strip_prefix("i/")?.split_once('/')?;
        let album = self.albums.get(number(series)?.checked_sub(1)?)?;
        let slice = number(slice)?;
        (slice < album.slices.len()).then_some((album, slice))
    }

    pub(super) fn picture(&self, album: &Album, slice: usize) -> Option<Vec<u8>> {
        let (file, frame) = album.slices[slice];
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if last.as_ref().is_none_or(|(kept, _)| *kept != file) {
            // Before, so that there are never two.
            *last = None;
            *last = Some((file, self.media.read_dicom(&self.media.files[file]).ok()?));
        }
        let (_, bytes) = last.as_ref()?;
        Reading::ALL.into_iter().find_map(|reading| {
            let mut picture = None;
            let read = read_frames(bytes, &[frame], reading, |image, frame, samples| {
                picture = Some(encode(image, frame, &samples?, album.measurable));
                Ok(())
            });
            picture.filter(|_| read.is_ok())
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
fn encode(image: &DicomImage, frame: usize, samples: &[u16], measurable: bool) -> Vec<u8> {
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
    let scale = metadata
        .filter(|_| image.has_geometry)
        .map(|frame| frame.pixel_spacing_mm);
    let [row_mm, col_mm] = scale.unwrap_or([1.0, 1.0]).map(|mm| mm * factor as f64);
    let (low, high) = window_of(image, frame, samples);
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
        yes(measurable && scale.is_some()),
    ];
    let pixels = width * height;
    let bytes = if channels == 1 {
        2 * pixels
    } else {
        3 * pixels
    };
    let mut out = Vec::with_capacity(size_of_val(&head) + bytes);
    out.extend(head.iter().flat_map(|number| number.to_le_bytes()));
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
