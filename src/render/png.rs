use std::fs;
use std::path::Path;

use crate::error::Error;

use super::{RenderedImage, render_error};

/// Encode an image as an 8-bit grayscale PNG without ancillary metadata.
pub fn encode_png(image: &RenderedImage) -> Result<Vec<u8>, Error> {
    let expected = image
        .width
        .checked_mul(image.height)
        .ok_or_else(|| render_error("PNG image dimensions overflow"))?;
    if image.width == 0 || image.height == 0 {
        return Err(render_error("cannot encode a PNG with an empty dimension"));
    }
    if image.pixels.len() != expected {
        return Err(render_error(format!(
            "PNG pixel buffer has {} bytes, expected {} for {}x{}",
            image.pixels.len(),
            expected,
            image.width,
            image.height
        )));
    }
    let width =
        u32::try_from(image.width).map_err(|_| render_error("PNG width does not fit in u32"))?;
    let height =
        u32::try_from(image.height).map_err(|_| render_error("PNG height does not fit in u32"))?;
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|err| render_error(format!("PNG header encoding failed: {err}")))?;
        writer
            .write_image_data(&image.pixels)
            .map_err(|err| render_error(format!("PNG image data encoding failed: {err}")))?;
        writer
            .finish()
            .map_err(|err| render_error(format!("PNG finishing failed: {err}")))?;
    }
    Ok(out)
}

/// Write a deterministic 8-bit grayscale PNG to `path`.
pub fn write_png(image: &RenderedImage, path: &Path) -> Result<(), Error> {
    let bytes = encode_png(image)?;
    fs::write(path, bytes).map_err(|err| Error::Io(err).with_path(path))
}
