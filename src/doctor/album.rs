//! What the viewer needs of a series, besides what the report says.

use std::collections::BTreeMap;

/// The images of a series that open, in order.
#[derive(Debug)]
pub(crate) struct Album {
    /// File and frame.
    pub(crate) slices: Vec<(usize, usize)>,
    /// Of each file as it was checked.
    pub(crate) digests: BTreeMap<usize, u128>,
    /// Whether the same brightness and contrast are right for all.
    pub(crate) alike: bool,
    /// Whether the files say how large things are inside the patient.
    pub(crate) measurable: bool,
    pub(crate) ct: bool,
    /// In order.
    pub(crate) clips: Vec<Clip>,
    /// In order, and only one in each place.
    pub(crate) gaps: Vec<Gap>,
    pub(crate) overall: Option<Overall>,
}

/// Images of one file that follow each other in time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Clip {
    pub(crate) start: usize,
    pub(crate) length: usize,
    /// Images per second, if the file says it.
    pub(crate) rate: Option<f64>,
}

/// A place where images are missing. With neither number, the slices are only
/// too far apart, and one may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Gap {
    /// Before which image of the album; after the last one, how many there are.
    pub(crate) at: usize,
    pub(crate) missing: usize,
    /// They are in the copy and do not open.
    pub(crate) unreadable: usize,
}

/// How to put all the slices of a body lying down in one picture of it from
/// the front, and in another from the side.
#[derive(Debug)]
pub(crate) struct Overall {
    /// Row of each image of the album, from the head to the feet.
    pub(crate) rows: Vec<usize>,
    pub(crate) height: usize,
    /// Between two rows.
    pub(crate) row_mm: f64,
    /// Whether the columns of a slice go from the left of the person to the
    /// right, and its rows from the back to the front.
    pub(crate) mirrored: [bool; 2],
}
