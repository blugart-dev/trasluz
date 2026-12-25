use std::borrow::Cow;

use crate::dicom::jpeg_dct::{
    JpegDctInfo, decode_jpeg_dct_frames, decode_jpeg_dct_frames_selected,
};
use crate::dicom::jpeg_lossless::{
    JpegLosslessInfo, decode_jpeg_lossless_frames, decode_jpeg_lossless_frames_selected,
};
use crate::dicom::jpeg_ls::{JpegLsInfo, decode_jpeg_ls_frames, decode_jpeg_ls_frames_selected};
use crate::dicom::jpeg2000::{
    Jpeg2000Info, decode_jpeg2000_frames, decode_jpeg2000_frames_selected,
};
use crate::dicom::rle::{RleInfo, decode_rle_frames, decode_rle_frames_selected, decode_sample};
use crate::dicom::uncompressed_encap::{
    decode_uncompressed_encapsulated_frames, decode_uncompressed_encapsulated_selected,
};
use crate::error::Error;

use super::api::CompactDecodedFrames;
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

fn rle_info(validated: &ValidatedImage) -> RleInfo {
    RleInfo {
        frames: validated.number_of_frames,
        pixels: validated.samples_per_frame,
        channels: validated.samples_per_pixel,
        bits_allocated: validated.bits_allocated,
        bits_stored: validated.bits_stored,
        signed: validated.pixel_representation == 1,
    }
}

fn decode_frame_bytes(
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

fn decode_frame_bytes_compact(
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
    let signed = validated.pixel_representation == 1;
    let frames: Vec<Frame> = match (validated.transfer_syntax, &validated.pixel_data) {
        (TransferSyntax::RleLossless, PixelDataRaw::Encapsulated { bot, fragments }) => {
            let decoded = decode_rle_frames(&rle_info(validated), bot, fragments)?;
            decoded
                .into_iter()
                .map(|samples| decoded_to_rgb(validated, samples).map(|samples| Frame { samples }))
                .collect::<Result<Vec<_>, _>>()?
        }
        (
            TransferSyntax::JpegBaseline | TransferSyntax::JpegExtended,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = JpegDctInfo {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                bits_allocated: validated.bits_allocated,
                bits_stored: validated.bits_stored,
                signed,
                extended: validated.transfer_syntax == TransferSyntax::JpegExtended,
            };
            let decoded = decode_jpeg_dct_frames(&info, bot, fragments)?;
            decoded
                .into_iter()
                .map(|samples| Frame { samples })
                .collect()
        }
        (
            TransferSyntax::JpegLsLossless | TransferSyntax::JpegLsNearLossless,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = JpegLsInfo {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                bits_allocated: validated.bits_allocated,
                bits_stored: validated.bits_stored,
                signed,
                near_allowed: validated.transfer_syntax == TransferSyntax::JpegLsNearLossless,
            };
            let decoded = decode_jpeg_ls_frames(&info, bot, fragments)?;
            decoded
                .into_iter()
                .map(|samples| Frame { samples })
                .collect()
        }
        (
            TransferSyntax::JpegLosslessProcess14 | TransferSyntax::JpegLosslessSv1,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = JpegLosslessInfo {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                bits_allocated: validated.bits_allocated,
                bits_stored: validated.bits_stored,
                signed,
            };
            let decoded = decode_jpeg_lossless_frames(&info, bot, fragments)?;
            decoded
                .into_iter()
                .map(|samples| Frame { samples })
                .collect()
        }
        (
            TransferSyntax::Jpeg2000Lossless | TransferSyntax::Jpeg2000,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = Jpeg2000Info {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                samples_per_pixel: validated.samples_per_pixel,
                bits_allocated: validated.bits_allocated,
                signed,
                lossless_syntax: validated.transfer_syntax == TransferSyntax::Jpeg2000Lossless,
                ybr_full: validated.photometric == PhotometricInterpretation::YbrFull,
            };
            let decoded = decode_jpeg2000_frames(&info, bot, fragments)?;
            decoded
                .into_iter()
                .map(|samples| Frame { samples })
                .collect()
        }
        (
            TransferSyntax::ExplicitVrLittleEndian
            | TransferSyntax::ImplicitVrLittleEndian
            | TransferSyntax::ExplicitVrBigEndian
            | TransferSyntax::DeflatedExplicitVrLittleEndian,
            PixelDataRaw::Defined { .. },
        ) => (0..validated.number_of_frames)
            .map(|frame_index| {
                let frame = uncompressed_frame_bytes(validated, data, frame_index)?;
                decode_frame_bytes(&frame, validated, frame_index).map(|samples| Frame { samples })
            })
            .collect::<Result<Vec<_>, _>>()?,
        (
            TransferSyntax::EncapsulatedUncompressedExplicitVrLittleEndian,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let expected_frame_bytes = validated.expected_frame_bytes;
            let decoded = decode_uncompressed_encapsulated_frames(
                validated.number_of_frames,
                expected_frame_bytes,
                bot,
                fragments,
            )?;
            decoded
                .iter()
                .enumerate()
                .map(|(frame_index, frame)| {
                    decode_frame_bytes(frame, validated, frame_index)
                        .map(|samples| Frame { samples })
                })
                .collect::<Result<Vec<_>, _>>()?
        }
        _ => {
            return Err(parse_error(
                "invalid PixelData / transfer syntax combination",
            ));
        }
    };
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

pub(super) fn decode_selected_compact_frames(
    validated: &ValidatedImage,
    data: &[u8],
    requested: &[usize],
) -> Result<CompactDecodedFrames, Error> {
    let signed = validated.pixel_representation == 1;
    let mut results: Vec<Option<Vec<u16>>> = vec![None; requested.len()];
    match (validated.transfer_syntax, &validated.pixel_data) {
        (TransferSyntax::RleLossless, PixelDataRaw::Encapsulated { bot, fragments }) => {
            decode_rle_frames_selected(
                &rle_info(validated),
                bot,
                fragments,
                requested,
                |frame_index, samples| {
                    let position = requested.binary_search(&frame_index).map_err(|_| {
                        parse_error("internal error: decoded RLE frame was not requested")
                    })?;
                    results[position] = Some(
                        decoded_to_rgb(validated, samples)?
                            .into_iter()
                            .map(|value| pack_raw_sample(value, signed))
                            .collect(),
                    );
                    Ok(())
                },
            )?;
        }
        (
            TransferSyntax::JpegBaseline | TransferSyntax::JpegExtended,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = JpegDctInfo {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                bits_allocated: validated.bits_allocated,
                bits_stored: validated.bits_stored,
                signed,
                extended: validated.transfer_syntax == TransferSyntax::JpegExtended,
            };
            decode_jpeg_dct_frames_selected(
                &info,
                bot,
                fragments,
                requested,
                |frame_index, samples| {
                    let position = requested.binary_search(&frame_index).map_err(|_| {
                        parse_error("internal error: decoded JPEG DCT frame was not requested")
                    })?;
                    results[position] = Some(
                        samples
                            .into_iter()
                            .map(|value| pack_raw_sample(value, signed))
                            .collect(),
                    );
                    Ok(())
                },
            )?;
        }
        (
            TransferSyntax::JpegLsLossless | TransferSyntax::JpegLsNearLossless,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = JpegLsInfo {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                bits_allocated: validated.bits_allocated,
                bits_stored: validated.bits_stored,
                signed,
                near_allowed: validated.transfer_syntax == TransferSyntax::JpegLsNearLossless,
            };
            decode_jpeg_ls_frames_selected(
                &info,
                bot,
                fragments,
                requested,
                |frame_index, samples| {
                    let position = requested.binary_search(&frame_index).map_err(|_| {
                        parse_error("internal error: decoded JPEG-LS frame was not requested")
                    })?;
                    results[position] = Some(
                        samples
                            .into_iter()
                            .map(|value| pack_raw_sample(value, signed))
                            .collect(),
                    );
                    Ok(())
                },
            )?;
        }
        (
            TransferSyntax::JpegLosslessProcess14 | TransferSyntax::JpegLosslessSv1,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = JpegLosslessInfo {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                bits_allocated: validated.bits_allocated,
                bits_stored: validated.bits_stored,
                signed,
            };
            decode_jpeg_lossless_frames_selected(
                &info,
                bot,
                fragments,
                requested,
                |frame_index, samples| {
                    let position = requested.binary_search(&frame_index).map_err(|_| {
                        parse_error("internal error: decoded JPEG frame was not requested")
                    })?;
                    results[position] = Some(
                        samples
                            .into_iter()
                            .map(|value| pack_raw_sample(value, signed))
                            .collect(),
                    );
                    Ok(())
                },
            )?;
        }
        (
            TransferSyntax::Jpeg2000Lossless | TransferSyntax::Jpeg2000,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let info = Jpeg2000Info {
                frames: validated.number_of_frames,
                rows: validated.rows,
                cols: validated.cols,
                samples_per_pixel: validated.samples_per_pixel,
                bits_allocated: validated.bits_allocated,
                signed,
                lossless_syntax: validated.transfer_syntax == TransferSyntax::Jpeg2000Lossless,
                ybr_full: validated.photometric == PhotometricInterpretation::YbrFull,
            };
            decode_jpeg2000_frames_selected(
                &info,
                bot,
                fragments,
                requested,
                |frame_index, samples| {
                    let position = requested.binary_search(&frame_index).map_err(|_| {
                        parse_error("internal error: decoded JPEG 2000 frame was not requested")
                    })?;
                    results[position] = Some(
                        samples
                            .into_iter()
                            .map(|value| pack_raw_sample(value, signed))
                            .collect(),
                    );
                    Ok(())
                },
            )?;
        }
        (
            TransferSyntax::ExplicitVrLittleEndian
            | TransferSyntax::ImplicitVrLittleEndian
            | TransferSyntax::ExplicitVrBigEndian
            | TransferSyntax::DeflatedExplicitVrLittleEndian,
            PixelDataRaw::Defined { .. },
        ) => {
            for (position, &frame_index) in requested.iter().enumerate() {
                results[position] = Some(decode_uncompressed_frame_compact(
                    validated,
                    data,
                    frame_index,
                )?);
            }
        }
        (
            TransferSyntax::EncapsulatedUncompressedExplicitVrLittleEndian,
            PixelDataRaw::Encapsulated { bot, fragments },
        ) => {
            let expected_frame_bytes = validated.expected_frame_bytes;
            decode_uncompressed_encapsulated_selected(
                validated.number_of_frames,
                expected_frame_bytes,
                bot,
                fragments,
                requested,
                |frame_index, frame_bytes| {
                    let position = requested.binary_search(&frame_index).map_err(|_| {
                        parse_error("internal error: decoded uncompressed frame was not requested")
                    })?;
                    results[position] = Some(decode_frame_bytes_compact(
                        &frame_bytes,
                        validated,
                        frame_index,
                    )?);
                    Ok(())
                },
            )?;
        }
        _ => {
            return Err(parse_error(
                "invalid PixelData / transfer syntax combination",
            ));
        }
    }
    requested
        .iter()
        .enumerate()
        .map(|(position, &frame_index)| {
            let samples = results[position].take().ok_or_else(|| {
                parse_error(format!(
                    "internal error: requested frame {frame_index} was not decoded"
                ))
            })?;
            Ok((frame_index, samples))
        })
        .collect()
}
