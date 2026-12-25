//! Files like those of ultrasound machines: colour, one or many frames, no
//! position in the body.

use super::doctor::{
    TAG_IMAGE_TYPE, TAG_PATIENT_BIRTH_DATE, TAG_PATIENT_ID, TAG_PATIENT_NAME, TAG_STUDY_UID,
};
use super::*;

const TAG_SOP_CLASS: Tag = (0x0008, 0x0016);
const TAG_PHOTOMETRIC: Tag = (0x0028, 0x0004);
const TAG_PLANAR: Tag = (0x0028, 0x0006);

#[derive(Clone, Debug)]
pub enum Stored {
    Native(Vec<u8>),
    /// Offsets of the frames (may be empty) and the fragments.
    Fragments(Vec<u32>, Vec<Vec<u8>>),
}

#[derive(Clone, Debug)]
pub struct ColorSpec {
    pub series: String,
    pub modality: String,
    pub sop_class: String,
    pub number: i32,
    pub rows: u16,
    pub cols: u16,
    pub frames: usize,
    pub photometric: String,
    pub planar: u16,
    pub samples_per_pixel: u16,
    pub bits: u16,
    pub bits_stored: u16,
    pub syntax: String,
    pub stored: Stored,
    /// Encoded elements placed before the pixels.
    pub extra: Vec<Vec<u8>>,
}

impl ColorSpec {
    pub fn new(rows: usize, cols: usize, pixels: Vec<u8>) -> Self {
        Self {
            series: "1.2.3.800.1".to_string(),
            modality: "US".to_string(),
            sop_class: "1.2.840.10008.5.1.4.1.1.3.1".to_string(),
            number: 1,
            rows: rows as u16,
            cols: cols as u16,
            frames: 1,
            photometric: "RGB".to_string(),
            planar: 0,
            samples_per_pixel: 3,
            bits: 8,
            bits_stored: 8,
            syntax: TS_EXPLICIT_LE.to_string(),
            stored: Stored::Native(pixels),
            extra: Vec::new(),
        }
    }

    /// `frames` encoded frames, one fragment each, with their offsets.
    pub fn encapsulated(rows: usize, cols: usize, syntax: &str, frames: Vec<Vec<u8>>) -> Self {
        let frames: Vec<Vec<u8>> = frames.into_iter().map(|f| pad_even(f, 0)).collect();
        let mut spec = Self::new(rows, cols, Vec::new());
        spec.syntax = syntax.to_string();
        spec.frames = frames.len();
        spec.stored = Stored::Fragments(offsets(&frames), frames);
        spec
    }

    pub fn photometric(mut self, photometric: &str) -> Self {
        self.photometric = photometric.to_string();
        self
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut out = file_meta(&self.syntax);
        let mut text = |tag, vr: &str, value: &str| {
            out.extend(explicit_elem(tag, vr, value.as_bytes()));
        };
        text(TAG_SOP_CLASS, "UI", &self.sop_class);
        text(TAG_STUDY_UID, "UI", "1.2.3.800");
        text(TAG_IMAGE_TYPE, "CS", "ORIGINAL\\PRIMARY");
        text(TAG_PATIENT_NAME, "PN", "DOE^JANE");
        text(TAG_PATIENT_ID, "LO", "SECRET-ID");
        text(TAG_PATIENT_BIRTH_DATE, "DA", "19800101");
        text(TAG_SERIES_UID, "UI", &self.series);
        text(TAG_MODALITY, "CS", &self.modality);
        text(TAG_INSTANCE_NUMBER, "IS", &self.number.to_string());
        text(TAG_PHOTOMETRIC, "CS", &self.photometric);
        text(TAG_NUMBER_OF_FRAMES, "IS", &self.frames.to_string());
        for (tag, value) in [
            (TAG_SAMPLES_PER_PIXEL, self.samples_per_pixel),
            (TAG_PLANAR, self.planar),
            (TAG_ROWS, self.rows),
            (TAG_COLS, self.cols),
            (TAG_BITS_ALLOCATED, self.bits),
            (TAG_BITS_STORED, self.bits_stored),
            (TAG_HIGH_BIT, self.bits_stored - 1),
            (TAG_PIXEL_REPRESENTATION, 0),
        ] {
            out.extend(explicit_elem(tag, "US", &value.to_le_bytes()));
        }
        out.extend(self.extra.iter().flatten());
        match &self.stored {
            Stored::Native(pixels) => out.extend(explicit_elem(TAG_PIXEL_DATA, "OB", pixels)),
            Stored::Fragments(bot, fragments) => {
                out.extend(encapsulated_pixel_data(bot, fragments));
            }
        }
        out
    }
}

/// Basic offset table of fragments that are one frame each.
pub fn offsets(fragments: &[Vec<u8>]) -> Vec<u32> {
    let mut at = 0;
    fragments
        .iter()
        .map(|fragment| {
            let start = at;
            at += 8 + fragment.len() as u32;
            start
        })
        .collect()
}

/// Descriptors and data of a palette with these colours, 16 bits per entry.
pub fn palette(colors: &[[u8; 3]]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for channel in 0..3u16 {
        let descriptor: Vec<u8> = [colors.len() as u16, 0, 16]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        out.push(explicit_elem((0x0028, 0x1101 + channel), "US", &descriptor));
    }
    for channel in 0..3usize {
        let data: Vec<u8> = colors
            .iter()
            .flat_map(|color| (u16::from(color[channel]) * 257).to_le_bytes())
            .collect();
        out.push(explicit_elem(
            (0x0028, 0x1201 + channel as u16),
            "OW",
            &data,
        ));
    }
    out
}

/// A picture with something in every pixel, different for each `seed`.
pub fn picture(rows: usize, cols: usize, seed: usize) -> Vec<u8> {
    let mut state = seed as u32 ^ 0x9E37_79B9;
    let mut out = Vec::with_capacity(rows * cols * 3);
    for row in 0..rows {
        for col in 0..cols {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (state >> 28) as usize;
            out.push((40 + row * 90 / rows + noise) as u8);
            out.push((60 + col * 90 / cols + noise) as u8);
            out.push((90 + (row + col + seed * 7) % 80 + noise) as u8);
        }
    }
    out
}
