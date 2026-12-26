//! The colours of images that store them in a table.

use crate::error::Error;

use super::primitives::parse_error;
use super::types::{PaletteChannel, PaletteColorLut, RawFields};

fn build_palette_channel(
    descriptor: Option<[u16; 3]>,
    data: Option<Vec<u16>>,
    name: &str,
) -> Result<PaletteChannel, Error> {
    let descriptor = descriptor.ok_or_else(|| {
        Error::Unsupported(format!(
            "PALETTE COLOR {name} Palette Color Lookup Table Descriptor is missing; PALETTE COLOR without complete palette LUT metadata is not supported"
        ))
    })?;
    let data = data.ok_or_else(|| {
        Error::Unsupported(format!(
            "PALETTE COLOR {name} Palette Color Lookup Table Data is missing; PALETTE COLOR without LUT data is not supported"
        ))
    })?;
    let declared_entries = usize::from(descriptor[0]);
    let entry_count = if declared_entries == 0 {
        65_536
    } else {
        declared_entries
    };
    let bits_per_entry = descriptor[2];
    if bits_per_entry != 8 && bits_per_entry != 16 {
        return Err(Error::Unsupported(format!(
            "PALETTE COLOR {name} palette LUT bits per entry {bits_per_entry} is not supported; only 8 and 16 bits per entry are supported"
        )));
    }
    if data.len() < entry_count {
        return Err(parse_error(format!(
            "PALETTE COLOR {name} palette LUT has {} entries, descriptor declares {entry_count}",
            data.len()
        )));
    }
    let mut values = data;
    values.truncate(entry_count);
    Ok(PaletteChannel {
        first_mapped_value: i32::from(descriptor[1]),
        bits_per_entry: bits_per_entry as u8,
        values,
    })
}

pub(super) fn build_palette(fields: &RawFields) -> Result<PaletteColorLut, Error> {
    Ok(PaletteColorLut {
        red: build_palette_channel(
            fields.palette_red_descriptor,
            fields.palette_red_data.clone(),
            "Red",
        )?,
        green: build_palette_channel(
            fields.palette_green_descriptor,
            fields.palette_green_data.clone(),
            "Green",
        )?,
        blue: build_palette_channel(
            fields.palette_blue_descriptor,
            fields.palette_blue_data.clone(),
            "Blue",
        )?,
    })
}
