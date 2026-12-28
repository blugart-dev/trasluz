//! DICOM Part 10 parsing, split by responsibility.

mod api;
mod charset;
mod cost;
mod decode;
mod details;
mod dicomdir;
mod dump;
mod elements;
mod functional_groups;
mod layout;
mod metadata;
mod mosaic;
mod palette;
mod philips;
mod pixel_data;
mod primitives;
mod reduce;
mod repair;
mod scale;
mod sequences;
mod summary;
mod tags;
mod types;
mod validate;

pub(crate) use api::{
    decoded_digests, extract_series_uid, parse_dicom_metadata, parse_dicom_selected_frames,
    read_frames,
};
pub use api::{parse_dicom, parse_dicom_with_memory_limit, read_dicom};
pub(crate) use charset::{CharacterSet, is_unknown_character};
pub(crate) use details::{Details, Region};
pub(crate) use dicomdir::parse_dicomdir;
pub(crate) use dump::{Content, Element, walk};
pub(crate) use layout::{StoredPixels, stored_pixels};
pub(crate) use metadata::digest_of;
pub(crate) use primitives::{configured_decode_memory_budget, pack_raw_sample};
pub(crate) use reduce::{FileKind, reduce_file, whole_file};
pub(crate) use repair::{Irregularity, irregularities, starts_with_data_set, with_file_header};
pub(crate) use scale::Scale;
pub(crate) use summary::{DicomSummary, scan_dicom_summary};
pub use tags::DEFAULT_DECODE_MEMORY_BUDGET_BYTES;
pub use types::{
    DicomImage, DimensionIndexDefinition, Frame, FrameMetadata, PaletteChannel, PaletteColorLut,
    PhotometricInterpretation, TransferSyntax,
};
pub(crate) use validate::{Geometry, NOTHING_INSIDE, Reading, WITHOUT_PLACE};
