//! From what the pixels of a file say to what they mean.

use super::types::DicomImage;

/// How the stored samples of a frame of greys become its real values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Scale {
    pub(crate) signed: bool,
    pub(crate) slope: f64,
    pub(crate) intercept: f64,
}

impl Scale {
    /// If the image has that frame.
    pub(crate) fn of(image: &DicomImage, frame: usize) -> Option<Self> {
        let metadata = image.frame_metadata.get(frame)?;
        Some(Self {
            signed: image.pixel_representation == 1,
            slope: metadata.rescale_slope,
            intercept: metadata.rescale_intercept,
        })
    }

    pub(crate) fn value(self, sample: u16) -> f64 {
        let stored = match self.signed {
            true => f64::from(sample as i16),
            false => f64::from(sample),
        };
        stored * self.slope + self.intercept
    }
}
