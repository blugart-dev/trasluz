use std::borrow::Cow;

use crate::dicom::jpeg_frames::{JpegInfo, JpegProcess};
use crate::dicom::jpeg2000::{Jpeg2000Info, decode_jpeg2000_frames};
use crate::dicom::rle::{EncapsulatedFragment, RleInfo, decode_rle_frames, decode_sample};
use crate::dicom::uncompressed_encap::decode_uncompressed_encapsulated_frames;
use crate::error::Error;

use super::elements::defined_pixel_bytes;
use super::primitives::{pack_raw_sample, parse_error};
use super::types::{
    Frame, PaletteChannel, PhotometricInterpretation, PixelDataRaw, TransferSyntax, ValidatedImage,
};

fn palette_byte(channel: &PaletteChannel, index: i64) -> u8 {
    let offset = index - i64::from(channel.first_mapped_value);
    if offset < 0 {
        return 0;
    }
    let Some(&value) = channel.values.get(offset as usize) else {
        return 0;
    };
    if channel.bits_per_entry <= 8 {
        if value <= 255 {
            value as u8
        } else if value & 0x00FF == 0 {
            // Many 8-bit palette LUTs store the 8-bit entry in the high byte
            // of each 16-bit OW word.
            (value >> 8) as u8
        } else {
            ((u32::from(value) * 255 + 32_767) / 65_535) as u8
        }
    } else {
        ((u32::from(value) * 255 + 32_767) / 65_535) as u8
    }
}

fn ybr_to_rgb(y: u8, cb: u8, cr: u8) -> [u8; 3] {
    let y = f64::from(y);
    let cb = f64::from(cb) - 128.0;
    let cr = f64::from(cr) - 128.0;
    let clamp = |value: f64| value.round().clamp(0.0, 255.0) as u8;
    [
        clamp(y + 1.402 * cr),
        clamp(y - 0.344_136 * cb - 0.714_136 * cr),
        clamp(y + 1.772 * cb),
    ]
}

fn decode_color_rgb(frame: &[u8], validated: &ValidatedImage) -> Result<Vec<u8>, Error> {
    let pixel_count = validated.samples_per_frame;
    let mut rgb = Vec::with_capacity(pixel_count * 3);
    let mask_byte = |value: u8| -> u8 {
        if validated.bits_stored >= 8 {
            value
        } else {
            value & ((1u8 << validated.bits_stored) - 1)
        }
    };
    match validated.photometric {
        PhotometricInterpretation::PaletteColor => {
            let palette = validated
                .palette_color
                .as_ref()
                .ok_or_else(|| parse_error("internal error: missing palette LUT"))?;
            let order = validated.transfer_syntax.byte_order();
            let indices: Vec<u16> = match validated.bits_allocated {
                8 => frame
                    .iter()
                    .map(|&byte| u16::from(mask_byte(byte)))
                    .collect(),
                16 => {
                    let (words, _) = frame.as_chunks::<2>();
                    words
                        .iter()
                        .map(|word| {
                            let raw = order.u16(*word);
                            if validated.bits_stored >= 16 {
                                raw
                            } else {
                                raw & ((1u16 << validated.bits_stored) - 1)
                            }
                        })
                        .collect()
                }
                _ => return Err(parse_error("BitsAllocated must be 8 or 16")),
            };
            if indices.len() != pixel_count {
                return Err(parse_error(format!(
                    "PALETTE COLOR frame has {} palette indices, expected {pixel_count}",
                    indices.len()
                )));
            }
            for index in indices {
                let index = i64::from(index);
                rgb.push(palette_byte(&palette.red, index));
                rgb.push(palette_byte(&palette.green, index));
                rgb.push(palette_byte(&palette.blue, index));
            }
        }
        PhotometricInterpretation::Rgb
        | PhotometricInterpretation::YbrFull
        | PhotometricInterpretation::YbrFull422 => {
            let rows = validated.rows;
            let cols = validated.cols;
            let expected = validated.expected_frame_bytes;
            if frame.len() != expected {
                return Err(parse_error(format!(
                    "color frame has {} bytes, expected {expected}",
                    frame.len()
                )));
            }
            let push = |rgb: &mut Vec<u8>, [r, g, b]: [u8; 3]| {
                rgb.push(r);
                rgb.push(g);
                rgb.push(b);
            };
            match validated.photometric {
                PhotometricInterpretation::Rgb | PhotometricInterpretation::YbrFull => {
                    let planar = validated.planar_configuration == 1;
                    let sample = |channel: usize, pixel: usize| -> u8 {
                        let offset = if planar {
                            channel * pixel_count + pixel
                        } else {
                            pixel * 3 + channel
                        };
                        mask_byte(frame[offset])
                    };
                    for pixel in 0..pixel_count {
                        let c0 = sample(0, pixel);
                        let c1 = sample(1, pixel);
                        let c2 = sample(2, pixel);
                        if validated.photometric == PhotometricInterpretation::Rgb {
                            push(&mut rgb, [c0, c1, c2]);
                        } else {
                            push(&mut rgb, ybr_to_rgb(c0, c1, c2));
                        }
                    }
                }
                PhotometricInterpretation::YbrFull422 => {
                    let pairs = cols.div_ceil(2);
                    let planar = validated.planar_configuration == 1;
                    for row in 0..rows {
                        for col in 0..cols {
                            let pair = col / 2;
                            let (y, cb, cr) = if planar {
                                let y = frame[row * cols + col];
                                let chroma = row * pairs + pair;
                                let cb = frame[pixel_count + chroma];
                                let cr = frame[pixel_count + rows * pairs + chroma];
                                (y, cb, cr)
                            } else {
                                let base = (row * pairs + pair) * 4;
                                let y = frame[base + col % 2];
                                (y, frame[base + 2], frame[base + 3])
                            };
                            push(
                                &mut rgb,
                                ybr_to_rgb(mask_byte(y), mask_byte(cb), mask_byte(cr)),
                            );
                        }
                    }
                }
                _ => unreachable!("handled above"),
            }
        }
        PhotometricInterpretation::Monochrome1 | PhotometricInterpretation::Monochrome2 => {
            return Err(parse_error(
                "internal error: grayscale frame requested as color",
            ));
        }
        PhotometricInterpretation::YbrRct | PhotometricInterpretation::YbrIct => {
            return Err(Error::Unsupported(format!(
                "PhotometricInterpretation '{}' is only supported with JPEG 2000",
                validated.photometric.as_str()
            )));
        }
    }
    Ok(rgb)
}

/// What a lossless decoder gives for a colour image, in RGB. Its channels
/// are always whole and interleaved, whatever the header says of how they
/// would be without compression.
fn decoded_to_rgb(validated: &ValidatedImage, samples: Vec<i32>) -> Result<Vec<i32>, Error> {
    match validated.photometric {
        PhotometricInterpretation::PaletteColor => {
            let palette = validated
                .palette_color
                .as_ref()
                .ok_or_else(|| parse_error("internal error: missing palette LUT"))?;
            let channels = [&palette.red, &palette.green, &palette.blue];
            Ok(samples
                .into_iter()
                .flat_map(|index| {
                    channels.map(|channel| i32::from(palette_byte(channel, i64::from(index))))
                })
                .collect())
        }
        PhotometricInterpretation::YbrFull | PhotometricInterpretation::YbrFull422 => {
            let mut samples = samples;
            for pixel in samples.as_chunks_mut::<3>().0 {
                let [y, cb, cr] = pixel.map(|value| value as u8);
                *pixel = ybr_to_rgb(y, cb, cr).map(i32::from);
            }
            Ok(samples)
        }
        _ => Ok(samples),
    }
}

/// What the JPEG decoders need, if the image has one of their syntaxes.
fn jpeg_info(validated: &ValidatedImage) -> Option<JpegInfo> {
    Some(JpegInfo {
        process: validated.transfer_syntax.jpeg_process()?,
        frames: validated.number_of_frames,
        rows: validated.rows,
        cols: validated.cols,
        samples_per_pixel: validated.samples_per_pixel,
        ybr: validated.photometric.is_ybr(),
        bits_allocated: validated.bits_allocated,
        bits_stored: validated.bits_stored,
        signed: validated.pixel_representation == 1,
    })
}

/// Gives each frame of `requested`, in increasing order, to `emit`, or why it
/// could not be read. An error of `emit` stops it.
fn decode_encapsulated(
    validated: &ValidatedImage,
    bot: &[u8],
    fragments: &[EncapsulatedFragment],
    requested: &[usize],
    mut emit: impl FnMut(usize, Result<Vec<i32>, Error>) -> Result<(), Error>,
) -> Result<(), Error> {
    if let Some(info) = jpeg_info(validated) {
        return info.decode(bot, fragments, requested, |frame, samples| {
            let samples = match info.process {
                // The DCT decoder knows more than the header about its
                // colours, and has already converted them.
                JpegProcess::Baseline | JpegProcess::Extended => samples,
                _ => samples.and_then(|samples| decoded_to_rgb(validated, samples)),
            };
            emit(frame, samples)
        });
    }
    match validated.transfer_syntax {
        TransferSyntax::RleLossless => {
            let info = RleInfo {
                frames: validated.number_of_frames,
                pixels: validated.samples_per_frame,
                channels: validated.samples_per_pixel,
                bits_allocated: validated.bits_allocated,
                bits_stored: validated.bits_stored,
                signed: validated.pixel_representation == 1,
            };
            decode_rle_frames(&info, bot, fragments, requested, |frame, samples| {
                emit(
                    frame,
                    samples.and_then(|samples| decoded_to_rgb(validated, samples)),
                )
            })
        }
        TransferSyntax::Jpeg2000Lossless | TransferSyntax::Jpeg2000 => {
            let info = Jpeg2000Info {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                samples_per_pixel: validated.samples_per_pixel,
                bits_allocated: validated.bits_allocated,
                signed: validated.pixel_representation == 1,
                lossless_syntax: validated.transfer_syntax == TransferSyntax::Jpeg2000Lossless,
                ybr_full: validated.photometric == PhotometricInterpretation::YbrFull,
            };
            decode_jpeg2000_frames(&info, bot, fragments, requested, emit)
        }
        TransferSyntax::EncapsulatedUncompressedExplicitVrLittleEndian => {
            decode_uncompressed_encapsulated_frames(
                validated.number_of_frames,
                validated.expected_frame_bytes,
                bot,
                fragments,
                requested,
                |frame, bytes| {
                    emit(
                        frame,
                        bytes.and_then(|bytes| decode_frame_bytes(&bytes, validated, frame)),
                    )
                },
            )
        }
        _ => Err(parse_error(
            "invalid PixelData / transfer syntax combination",
        )),
    }
}

pub(super) fn decode_frame_bytes(
    frame_bytes: &[u8],
    validated: &ValidatedImage,
    frame_index: usize,
) -> Result<Vec<i32>, Error> {
    let signed = validated.pixel_representation == 1;
    let expected = validated.expected_frame_bytes;
    if frame_bytes.len() != expected {
        return Err(parse_error(format!(
            "uncompressed frame {frame_index} has {} bytes, expected {expected}",
            frame_bytes.len()
        )));
    }
    if validated.is_color() {
        let rgb = decode_color_rgb(frame_bytes, validated)?;
        return Ok(rgb.into_iter().map(i32::from).collect());
    }
    let order = validated.transfer_syntax.byte_order();
    let mut samples = Vec::with_capacity(validated.samples_per_frame);
    match validated.bits_allocated {
        8 => {
            for &byte in frame_bytes {
                let raw = u32::from(byte);
                samples.push(decode_sample(raw, validated.bits_stored, signed));
            }
        }
        16 => {
            let (words, _) = frame_bytes.as_chunks::<2>();
            for word in words {
                let raw = u32::from(order.u16(*word));
                samples.push(decode_sample(raw, validated.bits_stored, signed));
            }
        }
        _ => return Err(parse_error("BitsAllocated must be 8 or 16")),
    }
    Ok(samples)
}

/// Bytes of one uncompressed native frame. Big Endian 8-bit OW data is stored
/// as swapped 16-bit words, and a frame may start or end inside a word, so the
/// swap covers whole words around the frame.
fn uncompressed_frame_bytes<'a>(
    validated: &ValidatedImage,
    data: &'a [u8],
    frame_index: usize,
) -> Result<Cow<'a, [u8]>, Error> {
    let bytes = defined_pixel_bytes(&validated.pixel_data, data)?;
    let frame_bytes = validated.expected_frame_bytes;
    let base = frame_index
        .checked_mul(frame_bytes)
        .ok_or_else(|| parse_error("frame byte offset overflow"))?;
    let end = base
        .checked_add(frame_bytes)
        .ok_or_else(|| parse_error("frame byte end overflow"))?;
    let frame = bytes.get(base..end).ok_or_else(|| {
        parse_error(format!(
            "uncompressed frame {frame_index} is outside PixelData bounds"
        ))
    })?;
    if !validated.swap_8bit_ow {
        return Ok(Cow::Borrowed(frame));
    }
    let first_word = base & !1;
    let mut words = bytes[first_word..end.next_multiple_of(2).min(bytes.len())].to_vec();
    for pair in words.as_chunks_mut::<2>().0 {
        pair.swap(0, 1);
    }
    let lead = base - first_word;
    Ok(Cow::Owned(words[lead..lead + frame_bytes].to_vec()))
}

pub(super) fn decode_frame_bytes_compact(
    frame_bytes: &[u8],
    validated: &ValidatedImage,
    frame_index: usize,
) -> Result<Vec<u16>, Error> {
    let signed = validated.pixel_representation == 1;
    let expected = validated.expected_frame_bytes;
    if frame_bytes.len() != expected {
        return Err(parse_error(format!(
            "uncompressed frame {frame_index} has {} bytes, expected {expected}",
            frame_bytes.len()
        )));
    }
    if validated.is_color() {
        let rgb = decode_color_rgb(frame_bytes, validated)?;
        return Ok(rgb.into_iter().map(u16::from).collect());
    }
    let order = validated.transfer_syntax.byte_order();
    let mut samples = Vec::with_capacity(validated.samples_per_frame);
    match validated.bits_allocated {
        8 => {
            for &byte in frame_bytes {
                let value = decode_sample(u32::from(byte), validated.bits_stored, signed);
                samples.push(pack_raw_sample(value, signed));
            }
        }
        16 => {
            let (words, _) = frame_bytes.as_chunks::<2>();
            for word in words {
                let raw = u32::from(order.u16(*word));
                let value = decode_sample(raw, validated.bits_stored, signed);
                samples.push(pack_raw_sample(value, signed));
            }
        }
        _ => return Err(parse_error("BitsAllocated must be 8 or 16")),
    }
    Ok(samples)
}

pub(super) fn decode_frames(validated: &ValidatedImage, data: &[u8]) -> Result<Vec<Frame>, Error> {
    let all: Vec<usize> = (0..validated.number_of_frames).collect();
    let PixelDataRaw::Encapsulated { bot, fragments } = &validated.pixel_data else {
        return all
            .into_iter()
            .map(|frame_index| {
                let frame = uncompressed_frame_bytes(validated, data, frame_index)?;
                decode_frame_bytes(&frame, validated, frame_index).map(|samples| Frame { samples })
            })
            .collect();
    };
    let mut frames = Vec::with_capacity(all.len());
    decode_encapsulated(validated, bot, fragments, &all, |_, samples| {
        frames.push(Frame { samples: samples? });
        Ok(())
    })?;
    Ok(frames)
}

pub(super) fn decode_uncompressed_frame_compact(
    validated: &ValidatedImage,
    data: &[u8],
    frame_index: usize,
) -> Result<Vec<u16>, Error> {
    let frame = uncompressed_frame_bytes(validated, data, frame_index)?;
    decode_frame_bytes_compact(&frame, validated, frame_index)
}

/// Gives each frame of `requested`, in increasing order, to `emit` as compact
/// raw samples, or why it could not be read. An error of `emit` stops it.
pub(super) fn decode_compact_frames(
    validated: &ValidatedImage,
    data: &[u8],
    requested: &[usize],
    mut emit: impl FnMut(usize, Result<Vec<u16>, Error>) -> Result<(), Error>,
) -> Result<(), Error> {
    let PixelDataRaw::Encapsulated { bot, fragments } = &validated.pixel_data else {
        for &frame in requested {
            emit(
                frame,
                decode_uncompressed_frame_compact(validated, data, frame),
            )?;
        }
        return Ok(());
    };
    let signed = validated.pixel_representation == 1;
    decode_encapsulated(validated, bot, fragments, requested, |frame, samples| {
        let samples = samples.map(|samples| {
            samples
                .into_iter()
                .map(|value| pack_raw_sample(value, signed))
                .collect()
        });
        emit(frame, samples)
    })
}
