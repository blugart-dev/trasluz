//! Where the pixel data lie in a file, as they were written.

use super::api::{parse_part10_fields, part10_syntax};
use super::primitives::configured_decode_memory_budget;
use super::types::{PixelDataRaw, TransferSyntax};

/// Byte positions are from the start of the file.
#[derive(Debug)]
pub(crate) enum StoredPixels {
    /// Samples as they are, one frame after another.
    Plain {
        start: usize,
        frames: usize,
        frame_bytes: usize,
        row_bytes: usize,
        sample_bytes: usize,
    },
    Compressed {
        frames: usize,
        /// Start and length of each fragment.
        fragments: Vec<(usize, usize)>,
        /// JPEG with Huffman codes, which may write flat areas as zeros.
        huffman: bool,
    },
}

/// `None` if the file cannot be read, or keeps its pixels in a way that says
/// nothing about where they were on the disc (deflated).
pub(crate) fn stored_pixels(data: &[u8]) -> Option<StoredPixels> {
    if part10_syntax(data).ok()?.0.is_deflated() {
        return None;
    }
    let budget = configured_decode_memory_budget().ok()?;
    let parsed = parse_part10_fields(data, budget, true).ok()?;
    let fields = &parsed.fields;
    let frames = fields.number_of_frames.unwrap_or(1).max(1);
    match (parsed.transfer_syntax, fields.pixel_data.as_ref()?) {
        (TransferSyntax::EncapsulatedUncompressedExplicitVrLittleEndian, _) => None,
        (_, PixelDataRaw::Defined { offset, len }) => {
            let sample_bytes = usize::from(fields.bits_allocated? / 8).max(1);
            let rows = fields.rows.filter(|rows| *rows > 0)?;
            let frame_bytes = [
                fields.cols?,
                fields.samples_per_pixel.unwrap_or(1),
                sample_bytes,
            ]
            .into_iter()
            .try_fold(rows, usize::checked_mul)?
            // Colours may be stored at half the size.
            .min(len / frames / sample_bytes * sample_bytes);
            (frame_bytes > 0).then_some(StoredPixels::Plain {
                start: *offset,
                frames,
                frame_bytes,
                row_bytes: (frame_bytes / rows).max(1),
                sample_bytes,
            })
        }
        (syntax, PixelDataRaw::Encapsulated { fragments, .. }) => Some(StoredPixels::Compressed {
            frames,
            fragments: fragments
                .iter()
                .map(|fragment| (fragment.position, fragment.data.len()))
                .collect(),
            huffman: matches!(
                syntax,
                TransferSyntax::JpegBaseline
                    | TransferSyntax::JpegExtended
                    | TransferSyntax::JpegLosslessProcess14
                    | TransferSyntax::JpegLosslessSv1
            ),
        }),
    }
}
