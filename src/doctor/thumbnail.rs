use crate::dicom::parse_dicom;
use crate::render::{Plane, Window, encode_png, render_slice_capped_view};
use crate::volume::assemble_series;

use super::media::{MediaFile, MediaInput};
use super::zip::MAX_DICOM_FILE_BYTES;

const THUMBNAIL_MAX_SIDE: usize = 240;

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        out.push(TABLE[(b0 >> 2) as usize] as char);
        match chunk.len() {
            1 => {
                out.push(TABLE[((b0 & 0x03) << 4) as usize] as char);
                out.push('=');
                out.push('=');
            }
            2 => {
                let b1 = chunk[1];
                out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
                out.push(TABLE[((b1 & 0x0F) << 2) as usize] as char);
                out.push('=');
            }
            _ => {
                let b1 = chunk[1];
                let b2 = chunk[2];
                out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
                out.push(TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char);
                out.push(TABLE[(b2 & 0x3F) as usize] as char);
            }
        }
    }
    out
}

pub(crate) fn thumbnail_data_uri(media: &MediaInput, file: &MediaFile) -> Option<String> {
    let bytes = media.read_full(file, MAX_DICOM_FILE_BYTES).ok()?;
    let image = parse_dicom(&bytes).ok()?;
    let volume = assemble_series(&[image]).ok()?;
    let window = if volume.color {
        Window {
            center: 127.5,
            width: 255.0,
        }
    } else {
        let mut minimum = f64::INFINITY;
        let mut maximum = f64::NEG_INFINITY;
        for slice in &volume.data {
            for &bits in &slice.raw {
                let raw = if slice.signed {
                    i32::from(bits as i16)
                } else {
                    i32::from(bits)
                };
                let value = f64::from(raw) * slice.slope + slice.intercept;
                if value.is_finite() {
                    minimum = minimum.min(value);
                    maximum = maximum.max(value);
                }
            }
        }
        if !minimum.is_finite() || !maximum.is_finite() {
            Window {
                center: 0.0,
                width: 1.0,
            }
        } else {
            let width = (maximum - minimum).max(1.0);
            Window {
                center: (minimum + maximum) * 0.5,
                width,
            }
        }
    };
    let (rendered, _) = render_slice_capped_view(
        &volume,
        Plane::Axial,
        0,
        window,
        THUMBNAIL_MAX_SIDE,
        None,
        1.0,
    )
    .ok()?;
    let png = encode_png(&rendered).ok()?;
    Some(format!("data:image/png;base64,{}", base64_encode(&png)))
}
