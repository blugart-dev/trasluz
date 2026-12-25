use crate::error::Error;

use super::primitives::parse_error;
use super::tags::MAX_FRAMES;
use super::types::{Frame, FrameMetadata, MosaicSpec, RawFields, ValidatedImage};

pub(super) fn ceil_sqrt(value: usize) -> usize {
    let mut root = 0usize;
    while root.saturating_mul(root) < value {
        root += 1;
    }
    root
}

pub(super) fn vector_cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(super) fn vector_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn normalize_vector(value: [f64; 3]) -> Option<[f64; 3]> {
    if !value.iter().all(|component| component.is_finite()) {
        return None;
    }
    let norm = vector_dot(value, value).sqrt();
    if !norm.is_finite() || norm <= 1e-12 {
        return None;
    }
    Some([value[0] / norm, value[1] / norm, value[2] / norm])
}

pub(super) fn offset_position(origin: [f64; 3], direction: [f64; 3], distance: f64) -> [f64; 3] {
    [
        origin[0] + direction[0] * distance,
        origin[1] + direction[1] * distance,
        origin[2] + direction[2] * distance,
    ]
}

pub(super) fn detect_mosaic(
    fields: &RawFields,
    stored_rows: usize,
    stored_cols: usize,
    stored_frames: usize,
    template: &FrameMetadata,
) -> Result<Option<MosaicSpec>, Error> {
    let image_type_mosaic = fields
        .top_descriptors
        .image_type
        .as_deref()
        .is_some_and(|types| {
            types
                .iter()
                .any(|value| value.trim().to_ascii_uppercase().contains("MOSAIC"))
        });
    let csa_n = fields
        .csa_image_info
        .as_ref()
        .and_then(|info| info.number_of_images_in_mosaic)
        .or_else(|| {
            fields
                .csa_series_info
                .as_ref()
                .and_then(|info| info.number_of_images_in_mosaic)
        });
    let tag_n = fields.mosaic_count;
    let csa_malformed = fields
        .csa_image_info
        .as_ref()
        .and_then(|info| info.malformed.clone())
        .or_else(|| {
            fields
                .csa_series_info
                .as_ref()
                .and_then(|info| info.malformed.clone())
        });
    let count = match (csa_n, tag_n) {
        (Some(left), Some(right)) if left != right => {
            return Err(Error::Unsupported(format!(
                "Siemens mosaic NumberOfImagesInMosaic disagrees between the CSA header ({left}) and private tag (0019,100A) ({right}); refusing to guess mosaic geometry"
            )));
        }
        (Some(value), _) | (None, Some(value)) => Some(value),
        (None, None) => None,
    };
    let indicated = image_type_mosaic || count.is_some_and(|value| value != 1);
    if !indicated {
        return Ok(None);
    }
    let count = match count {
        Some(0) => {
            return Err(Error::Unsupported(
                "Siemens mosaic has NumberOfImagesInMosaic=0; refusing to treat it as a 2D image"
                    .to_string(),
            ));
        }
        Some(value) => value,
        None => {
            let detail = csa_malformed
                .map(|reason| format!(" (CSA header parse failed: {reason})"))
                .unwrap_or_default();
            return Err(Error::Unsupported(format!(
                "Siemens mosaic image detected but no usable NumberOfImagesInMosaic was found in the Siemens CSA header or private tag (0019,100A){detail}; refusing to show the tiled mosaic as a 2D image"
            )));
        }
    };
    if stored_frames != 1 {
        return Err(Error::Unsupported(format!(
            "Siemens mosaic with stored NumberOfFrames={stored_frames} is not supported; refusing to unpack an ambiguous multi-frame mosaic"
        )));
    }
    if count > MAX_FRAMES {
        return Err(parse_error(format!(
            "Siemens mosaic NumberOfImagesInMosaic={count} exceeds the maximum supported frame count of {MAX_FRAMES}"
        )));
    }
    let grid = ceil_sqrt(count);
    if grid == 0
        || stored_rows == 0
        || stored_cols == 0
        || !stored_rows.is_multiple_of(grid)
        || !stored_cols.is_multiple_of(grid)
    {
        return Err(Error::Unsupported(format!(
            "Siemens mosaic with {count} images does not divide cleanly into a {grid}x{grid} tile grid for stored dimensions {stored_rows}x{stored_cols}; refusing to guess tile geometry"
        )));
    }
    let tile_rows = stored_rows / grid;
    let tile_cols = stored_cols / grid;
    if tile_rows == 0 || tile_cols == 0 {
        return Err(Error::Unsupported(
            "Siemens mosaic tile dimensions are zero; refusing to unpack".to_string(),
        ));
    }
    let csa_spacing = fields
        .csa_image_info
        .as_ref()
        .and_then(|info| info.slice_spacing_mm)
        .or_else(|| {
            fields
                .csa_series_info
                .as_ref()
                .and_then(|info| info.slice_spacing_mm)
        });
    let csa_thickness = fields
        .csa_image_info
        .as_ref()
        .and_then(|info| info.slice_thickness_mm)
        .or_else(|| {
            fields
                .csa_series_info
                .as_ref()
                .and_then(|info| info.slice_thickness_mm)
        });
    let explicit_spacing = [fields.spacing_between_slices, csa_spacing]
        .into_iter()
        .flatten()
        .find(|value| value.is_finite() && *value > 0.0);
    let thickness_spacing = [fields.slice_thickness, csa_thickness]
        .into_iter()
        .flatten()
        .find(|value| value.is_finite() && *value > 0.0);
    let mut assumption_warnings = Vec::new();
    let spacing_mm = match explicit_spacing {
        Some(value) => value,
        None => match thickness_spacing {
            Some(value) => {
                assumption_warnings.push(
                    "Siemens mosaic slice spacing was assumed from SliceThickness because SpacingBetweenSlices and CSA slice spacing are missing"
                        .to_string(),
                );
                value
            }
            None => {
                return Err(Error::Unsupported(
                    "Siemens mosaic image detected but slice spacing is unavailable from DICOM/CSA geometry; refusing to guess slice positions"
                        .to_string(),
                ));
            }
        },
    };
    let row = [
        template.image_orientation[0],
        template.image_orientation[1],
        template.image_orientation[2],
    ];
    let col = [
        template.image_orientation[3],
        template.image_orientation[4],
        template.image_orientation[5],
    ];
    let dicom_normal = normalize_vector(vector_cross(row, col)).ok_or_else(|| {
        Error::Unsupported(
            "Siemens mosaic has an invalid ImageOrientationPatient and cannot determine slice positions"
                .to_string(),
        )
    })?;
    let csa_normal = fields
        .csa_image_info
        .as_ref()
        .and_then(|info| info.slice_normal)
        .or_else(|| {
            fields
                .csa_series_info
                .as_ref()
                .and_then(|info| info.slice_normal)
        })
        .and_then(normalize_vector);
    let slice_step = match csa_normal {
        Some(normal) => {
            let alignment = vector_dot(normal, dicom_normal);
            if alignment.abs() < 0.9 {
                return Err(Error::Unsupported(format!(
                    "Siemens mosaic CSA SliceNormalVector is not aligned with the ImageOrientationPatient slice normal (dot product {alignment:.6}); refusing to guess slice order or geometry"
                )));
            }
            if alignment < 0.0 {
                [-dicom_normal[0], -dicom_normal[1], -dicom_normal[2]]
            } else {
                dicom_normal
            }
        }
        None => {
            assumption_warnings.push(
                "Siemens mosaic slice order was assumed along the ImageOrientationPatient slice normal because CSA SliceNormalVector is missing"
                    .to_string(),
            );
            dicom_normal
        }
    };
    let row_shift_px = (stored_cols - tile_cols) as f64 / 2.0;
    let col_shift_px = (stored_rows - tile_rows) as f64 / 2.0;
    let shifted_row = offset_position(
        template.image_position,
        row,
        row_shift_px * template.pixel_spacing_mm[1],
    );
    let first_tile_origin = offset_position(
        shifted_row,
        col,
        col_shift_px * template.pixel_spacing_mm[0],
    );
    Ok(Some(MosaicSpec {
        grid,
        tile_rows,
        tile_cols,
        slices: count,
        spacing_mm,
        slice_step,
        first_tile_origin,
        assumption_warnings,
    }))
}
pub(super) fn extract_mosaic_tile<T: Copy>(
    samples: &[T],
    stored_cols: usize,
    spec: &MosaicSpec,
    slice_index: usize,
) -> Result<Vec<T>, Error> {
    let tile_row = slice_index / spec.grid;
    let tile_col = slice_index % spec.grid;
    let mut out = Vec::with_capacity(spec.tile_rows.saturating_mul(spec.tile_cols));
    for row in 0..spec.tile_rows {
        let stored_row = tile_row
            .checked_mul(spec.tile_rows)
            .and_then(|base| base.checked_add(row))
            .ok_or_else(|| parse_error("mosaic tile row overflow"))?;
        let start = stored_row
            .checked_mul(stored_cols)
            .and_then(|base| base.checked_add(tile_col.checked_mul(spec.tile_cols)?))
            .ok_or_else(|| parse_error("mosaic tile offset overflow"))?;
        let end = start
            .checked_add(spec.tile_cols)
            .ok_or_else(|| parse_error("mosaic tile end overflow"))?;
        let row_samples = samples
            .get(start..end)
            .ok_or_else(|| parse_error("mosaic tile exceeds decoded frame bounds"))?;
        out.extend_from_slice(row_samples);
    }
    Ok(out)
}

pub(super) fn expand_mosaic_frames(
    validated: &ValidatedImage,
    stored_frames: Vec<Frame>,
) -> Result<Vec<Frame>, Error> {
    let Some(spec) = &validated.mosaic else {
        return Ok(stored_frames);
    };
    if stored_frames.len() != 1 {
        return Err(parse_error(
            "internal error: mosaic decoding did not produce one stored frame",
        ));
    }
    let source = &stored_frames[0].samples;
    let mut frames = Vec::with_capacity(spec.slices);
    for slice_index in 0..spec.slices {
        frames.push(Frame {
            samples: extract_mosaic_tile(source, validated.cols, spec, slice_index)?,
        });
    }
    Ok(frames)
}
