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
    pub(crate) unit: Unit,
    /// Of a PET: its files ask for windows that tell little.
    pub(crate) is_pet: bool,
    /// Of a PET that is not in uptake.
    pub(crate) no_uptake: Option<NoUptake>,
    /// Only for who looks at the images in this computer: people write there
    /// what they want, names too.
    pub(crate) description: Option<String>,
    /// Year, month and day of the study.
    pub(crate) date: Option<(u32, u32, u32)>,
    /// In order.
    pub(crate) clips: Vec<Clip>,
    /// In order, and only one in each place.
    pub(crate) gaps: Vec<Gap>,
    pub(crate) overall: Option<Overall>,
    /// Of each of `slices`, if its file says it.
    pub(crate) places: Vec<Option<Place>>,
    /// `FrameOfReferenceUID` of those places. Only to compare them: they say
    /// which copy it is.
    pub(crate) references: Vec<String>,
    /// If it can be cut in other directions. Apart, as most series cannot and
    /// there may be thousands.
    pub(crate) grid: Option<Box<Grid>>,
}

/// Where an image is in the patient, in mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Place {
    /// Of the first pixel, its outer end and not its middle.
    pub(crate) corner: [f64; 3],
    /// From there to the end of the rows, and to that of the columns.
    pub(crate) across: [f64; 3],
    pub(crate) down: [f64; 3],
    /// Which one of the references of its album it is told from.
    pub(crate) reference: Option<usize>,
}

/// In what the values are, as far as the files say it without a doubt.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Unit {
    Unknown,
    Hounsfield,
    /// Bq/ml.
    Activity,
    /// Standardized uptake value by body weight, and what the values of the
    /// files are multiplied by to get it.
    Suv(f64),
}

impl Unit {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Unknown => "",
            Self::Hounsfield => "HU",
            Self::Activity => "Bq/ml",
            Self::Suv(_) => "SUVbw",
        }
    }

    pub(crate) fn factor(self) -> f64 {
        match self {
            Self::Suv(factor) => factor,
            _ => 1.0,
        }
    }
}

/// Something that the files say, or should, to work out the uptake of a PET.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Datum {
    Units,
    Rescale,
    Weight,
    Injection,
    Dose,
    HalfLife,
    InjectionTime,
    DecayCorrection,
    SeriesTime,
    AcquisitionTime,
    PhilipsFactors,
}

/// Why a PET has no uptake: which datum is missing or does not fit the others.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NoUptake {
    /// It is not there, or it cannot be read.
    Missing(Datum),
    /// Nobody weighs that, and no dose is like that.
    Wrong(Datum, f64),
    /// They are in something else.
    OtherUnits(String),
    /// It is an uptake by the surface of the body, or by something else.
    NotByWeight,
    /// By its name in the standard: `ATTN` or `DECY`.
    NotCorrected(&'static str),
    /// `DecayCorrection` is another one than `START` and `ADMIN`.
    OtherMoment(String),
    SeveralInjections,
    /// The two elements that have its hour do not agree.
    TwoInjectionTimes,
    /// The series begins before the injection, or a day later.
    FarApart {
        injection: String,
        series: String,
    },
    /// Some image was made before the series begins, or a day later.
    AcquiredApart,
    /// The decay that the scanner took into account and the one of its hours.
    Decay {
        said: f64,
        expected: f64,
    },
    PhilipsDisagrees,
    SlicesDiffer,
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
    pub(crate) is_person: bool,
}

/// The block that the slices of a series fill, to cut it in other directions.
/// Its points are those of the slices: each one is moved by whole pixels if the
/// scanner was tilted, so no value is made up between two.
#[derive(Debug)]
pub(crate) struct Grid {
    /// Along the rows of a slice, along its columns and from one to another.
    pub(crate) size: [usize; 3],
    /// Between two points in each of those directions.
    pub(crate) mm: [f64; 3],
    /// The middle of the first point.
    pub(crate) origin: [f64; 3],
    pub(crate) directions: [[f64; 3]; 3],
    /// The axis of the patient that each direction is nearest to: from right to
    /// left, from front to back, or from feet to head. Each one once.
    pub(crate) patient_axes: [usize; 3],
    /// Columns and rows of a slice.
    pub(crate) image: [usize; 2],
    /// Which one each image of the album is. Those of missing slices are not
    /// there.
    pub(crate) layers: Vec<usize>,
    /// Where each image begins, in columns and rows.
    pub(crate) shifts: Vec<[usize; 2]>,
    pub(crate) is_person: bool,
}
