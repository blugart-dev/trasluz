use super::details::is_detail;

pub(super) type Tag = (u16, u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ByteOrder {
    Little,
    Big,
}

impl ByteOrder {
    pub(super) const fn u16(self, bytes: [u8; 2]) -> u16 {
        match self {
            ByteOrder::Little => u16::from_le_bytes(bytes),
            ByteOrder::Big => u16::from_be_bytes(bytes),
        }
    }

    pub(super) const fn u32(self, bytes: [u8; 4]) -> u32 {
        match self {
            ByteOrder::Little => u32::from_le_bytes(bytes),
            ByteOrder::Big => u32::from_be_bytes(bytes),
        }
    }

    pub(super) fn f64(self, bytes: [u8; 8]) -> f64 {
        match self {
            ByteOrder::Little => f64::from_le_bytes(bytes),
            ByteOrder::Big => f64::from_be_bytes(bytes),
        }
    }
}

pub(super) const TAG_META_SOP_CLASS_UID: Tag = (0x0002, 0x0002);
pub(super) const TAG_META_TS_UID: Tag = (0x0002, 0x0010);
pub(super) const TAG_SPECIFIC_CHARACTER_SET: Tag = (0x0008, 0x0005);
pub(super) const TAG_SOP_CLASS_UID: Tag = (0x0008, 0x0016);
pub(super) const TAG_MODALITY: Tag = (0x0008, 0x0060);
pub(super) const TAG_PATIENT_NAME: Tag = (0x0010, 0x0010);
pub(super) const TAG_PATIENT_ID: Tag = (0x0010, 0x0020);
pub(super) const TAG_PATIENT_BIRTH_DATE: Tag = (0x0010, 0x0030);
pub(super) const TAG_ACCESSION_NUMBER: Tag = (0x0008, 0x0050);
pub(super) const TAG_ACQUISITION_TIME: Tag = (0x0008, 0x0032);
pub(super) const TAG_CONTENT_TIME: Tag = (0x0008, 0x0033);
pub(super) const TAG_INSTANCE_NUMBER: Tag = (0x0020, 0x0013);
pub(super) const TAG_IPP: Tag = (0x0020, 0x0032);
pub(super) const TAG_IOP: Tag = (0x0020, 0x0037);
pub(super) const TAG_SERIES_UID: Tag = (0x0020, 0x000E);
pub(super) const TAG_SAMPLES_PER_PIXEL: Tag = (0x0028, 0x0002);
pub(super) const TAG_PLANAR_CONFIGURATION: Tag = (0x0028, 0x0006);
pub(super) const TAG_NUMBER_OF_FRAMES: Tag = (0x0028, 0x0008);
pub(super) const TAG_ROWS: Tag = (0x0028, 0x0010);
pub(super) const TAG_COLS: Tag = (0x0028, 0x0011);
pub(super) const TAG_PHOTOMETRIC_INTERPRETATION: Tag = (0x0028, 0x0004);
pub(super) const TAG_PIXEL_SPACING: Tag = (0x0028, 0x0030);
pub(super) const TAG_IMAGER_PIXEL_SPACING: Tag = (0x0018, 0x1164);
pub(super) const TAG_PIXEL_ASPECT_RATIO: Tag = (0x0028, 0x0034);
pub(super) const TAG_BITS_ALLOCATED: Tag = (0x0028, 0x0100);
pub(super) const TAG_BITS_STORED: Tag = (0x0028, 0x0101);
pub(super) const TAG_HIGH_BIT: Tag = (0x0028, 0x0102);
pub(super) const TAG_PIXEL_REPRESENTATION: Tag = (0x0028, 0x0103);
pub(super) const TAG_LOSSY_IMAGE_COMPRESSION: Tag = (0x0028, 0x2110);
pub(super) const TAG_RESCALE_INTERCEPT: Tag = (0x0028, 0x1052);
pub(super) const TAG_RESCALE_SLOPE: Tag = (0x0028, 0x1053);
pub(super) const TAG_WINDOW_CENTER: Tag = (0x0028, 0x1050);
pub(super) const TAG_WINDOW_WIDTH: Tag = (0x0028, 0x1051);
pub(super) const TAG_SPACING_BETWEEN_SLICES: Tag = (0x0018, 0x0088);
pub(super) const TAG_SLICE_THICKNESS: Tag = (0x0018, 0x0050);
pub(super) const TAG_SERIES_DESCRIPTION: Tag = (0x0008, 0x103E);
pub(super) const TAG_STUDY_UID: Tag = (0x0020, 0x000D);
pub(super) const TAG_STUDY_DESCRIPTION: Tag = (0x0008, 0x1030);
pub(super) const TAG_BODY_PART_EXAMINED: Tag = (0x0018, 0x0015);
pub(super) const TAG_IMAGE_TYPE: Tag = (0x0008, 0x0008);
pub(super) const TAG_FRAME_TYPE: Tag = (0x0008, 0x9007);
pub(super) const TAG_ECHO_TIME: Tag = (0x0018, 0x0081);
pub(super) const TAG_INVERSION_TIME: Tag = (0x0018, 0x0082);
pub(super) const TAG_ECHO_NUMBERS: Tag = (0x0018, 0x0086);
pub(super) const TAG_TRIGGER_TIME: Tag = (0x0018, 0x1060);
pub(super) const TAG_RECOMMENDED_FRAME_RATE: Tag = (0x0008, 0x2144);
pub(super) const TAG_CINE_RATE: Tag = (0x0018, 0x0040);
pub(super) const TAG_FRAME_TIME: Tag = (0x0018, 0x1063);
pub(super) const TAG_FRAME_TIME_VECTOR: Tag = (0x0018, 0x1065);
pub(super) const TAG_EFFECTIVE_ECHO_TIME: Tag = (0x0018, 0x9082);
pub(super) const TAG_DIFFUSION_B_VALUE: Tag = (0x0018, 0x9087);
pub(super) const TAG_DIFFUSION_GRADIENT_ORIENTATION: Tag = (0x0018, 0x9089);
pub(super) const TAG_CARDIAC_CYCLE_POSITION: Tag = (0x0018, 0x9236);
pub(super) const TAG_ACQUISITION_NUMBER: Tag = (0x0020, 0x0012);
pub(super) const TAG_TEMPORAL_POSITION_IDENTIFIER: Tag = (0x0020, 0x0100);
pub(super) const TAG_STACK_ID: Tag = (0x0020, 0x9056);
pub(super) const TAG_IN_STACK_POSITION_NUMBER: Tag = (0x0020, 0x9057);
pub(super) const TAG_TEMPORAL_POSITION_INDEX: Tag = (0x0020, 0x9128);
pub(super) const TAG_DIMENSION_INDEX_VALUES: Tag = (0x0020, 0x9157);
pub(super) const TAG_DIMENSION_ORGANIZATION_UID: Tag = (0x0020, 0x9164);
pub(super) const TAG_DIMENSION_INDEX_POINTER: Tag = (0x0020, 0x9165);
pub(super) const TAG_FUNCTIONAL_GROUP_POINTER: Tag = (0x0020, 0x9167);
pub(super) const TAG_DIMENSION_ORGANIZATION_SEQUENCE: Tag = (0x0020, 0x9221);
pub(super) const TAG_DIMENSION_INDEX_SEQUENCE: Tag = (0x0020, 0x9222);
pub(super) const TAG_DIMENSION_DESCRIPTION_LABEL: Tag = (0x0020, 0x9421);
pub(super) const TAG_FRAME_REFERENCE_TIME: Tag = (0x0054, 0x1300);
pub(super) const TAG_FLOAT_PIXEL_DATA: Tag = (0x7FE0, 0x0008);
pub(super) const TAG_DOUBLE_FLOAT_PIXEL_DATA: Tag = (0x7FE0, 0x0009);
pub(super) const TAG_PIXEL_DATA: Tag = (0x7FE0, 0x0010);
pub(super) const TAG_MODALITY_LUT_SEQUENCE: Tag = (0x0028, 0x3000);
pub(super) const TAG_MOSAIC_COUNT: Tag = (0x0019, 0x100A);
pub(super) const TAG_CSA_IMAGE_HEADER: Tag = (0x0029, 0x1010);
pub(super) const TAG_CSA_SERIES_HEADER: Tag = (0x0029, 0x1020);
pub(super) const TAG_SHARED_FUNCTIONAL_GROUPS_SEQUENCE: Tag = (0x5200, 0x9229);
pub(super) const TAG_PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE: Tag = (0x5200, 0x9230);
pub(super) const TAG_MR_ECHO_SEQUENCE: Tag = (0x0018, 0x9114);
pub(super) const TAG_MR_DIFFUSION_SEQUENCE: Tag = (0x0018, 0x9117);
pub(super) const TAG_MR_IMAGE_FRAME_TYPE_SEQUENCE: Tag = (0x0018, 0x9226);
pub(super) const TAG_FRAME_CONTENT_SEQUENCE: Tag = (0x0020, 0x9111);
pub(super) const TAG_PLANE_POSITION_SEQUENCE: Tag = (0x0020, 0x9113);
pub(super) const TAG_PLANE_ORIENTATION_SEQUENCE: Tag = (0x0020, 0x9116);
pub(super) const TAG_PIXEL_MEASURES_SEQUENCE: Tag = (0x0028, 0x9110);
pub(super) const TAG_FRAME_VOI_LUT_SEQUENCE: Tag = (0x0028, 0x9132);
pub(super) const TAG_PIXEL_VALUE_TRANSFORMATION_SEQUENCE: Tag = (0x0028, 0x9145);
pub(super) const TAG_PALETTE_RED_DESCRIPTOR: Tag = (0x0028, 0x1101);
pub(super) const TAG_PALETTE_GREEN_DESCRIPTOR: Tag = (0x0028, 0x1102);
pub(super) const TAG_PALETTE_BLUE_DESCRIPTOR: Tag = (0x0028, 0x1103);
pub(super) const TAG_PALETTE_RED_DATA: Tag = (0x0028, 0x1201);
pub(super) const TAG_PALETTE_GREEN_DATA: Tag = (0x0028, 0x1202);
pub(super) const TAG_PALETTE_BLUE_DATA: Tag = (0x0028, 0x1203);

pub(super) const TAG_DIRECTORY_RECORD_SEQUENCE: Tag = (0x0004, 0x1220);
pub(super) const TAG_RECORD_IN_USE: Tag = (0x0004, 0x1410);
pub(super) const TAG_RECORD_TYPE: Tag = (0x0004, 0x1430);
pub(super) const TAG_REFERENCED_FILE_ID: Tag = (0x0004, 0x1500);

/// Bytes of the longest text, or list of numbers, that is read from a file
/// that has to be inflated.
pub(super) const LARGEST_TEXT: usize = 64 * 1024;
/// Identifiers and names of over this are not kept of files that do not open.
/// An UID has 64 bytes at most.
pub(super) const LONGEST_NAME: usize = 1024;
/// The same for palettes and the private headers of Siemens.
const LARGEST_TABLE: usize = 16 * 1024 * 1024;

/// The most bytes that an element may hold if the parser looks at it, in a
/// data set or for one frame. `None` for all those that it does not use: what
/// is not listed here is never read.
pub(super) const fn largest_value(tag: Tag) -> Option<usize> {
    match tag {
        TAG_SPECIFIC_CHARACTER_SET
        | TAG_SOP_CLASS_UID
        | TAG_SERIES_UID
        | TAG_MODALITY
        | TAG_ROWS
        | TAG_COLS
        | TAG_SAMPLES_PER_PIXEL
        | TAG_PLANAR_CONFIGURATION
        | TAG_BITS_ALLOCATED
        | TAG_BITS_STORED
        | TAG_HIGH_BIT
        | TAG_PIXEL_REPRESENTATION
        | TAG_LOSSY_IMAGE_COMPRESSION
        | TAG_NUMBER_OF_FRAMES
        | TAG_PHOTOMETRIC_INTERPRETATION
        | TAG_PIXEL_SPACING
        | TAG_IMAGER_PIXEL_SPACING
        | TAG_PIXEL_ASPECT_RATIO
        | TAG_IPP
        | TAG_IOP
        | TAG_RESCALE_SLOPE
        | TAG_RESCALE_INTERCEPT
        | TAG_SPACING_BETWEEN_SLICES
        | TAG_SLICE_THICKNESS
        | TAG_INSTANCE_NUMBER
        | TAG_SERIES_DESCRIPTION
        | TAG_PATIENT_NAME
        | TAG_PATIENT_ID
        | TAG_PATIENT_BIRTH_DATE
        | TAG_ACCESSION_NUMBER
        | TAG_ACQUISITION_TIME
        | TAG_CONTENT_TIME
        | TAG_STUDY_UID
        | TAG_STUDY_DESCRIPTION
        | TAG_BODY_PART_EXAMINED
        | TAG_WINDOW_CENTER
        | TAG_WINDOW_WIDTH
        | TAG_IMAGE_TYPE
        | TAG_FRAME_TYPE
        | TAG_ECHO_TIME
        | TAG_EFFECTIVE_ECHO_TIME
        | TAG_ECHO_NUMBERS
        | TAG_INVERSION_TIME
        | TAG_DIFFUSION_B_VALUE
        | TAG_DIFFUSION_GRADIENT_ORIENTATION
        | TAG_ACQUISITION_NUMBER
        | TAG_TEMPORAL_POSITION_IDENTIFIER
        | TAG_TEMPORAL_POSITION_INDEX
        | TAG_STACK_ID
        | TAG_IN_STACK_POSITION_NUMBER
        | TAG_DIMENSION_INDEX_VALUES
        | TAG_FRAME_REFERENCE_TIME
        | TAG_TRIGGER_TIME
        | TAG_RECOMMENDED_FRAME_RATE
        | TAG_CINE_RATE
        | TAG_FRAME_TIME
        | TAG_FRAME_TIME_VECTOR
        | TAG_CARDIAC_CYCLE_POSITION
        | TAG_PALETTE_RED_DESCRIPTOR
        | TAG_PALETTE_GREEN_DESCRIPTOR
        | TAG_PALETTE_BLUE_DESCRIPTOR
        | TAG_MOSAIC_COUNT => Some(LARGEST_TEXT),
        TAG_PALETTE_RED_DATA
        | TAG_PALETTE_GREEN_DATA
        | TAG_PALETTE_BLUE_DATA
        | TAG_CSA_IMAGE_HEADER
        | TAG_CSA_SERIES_HEADER => Some(LARGEST_TABLE),
        _ if is_detail(tag) => Some(LARGEST_TEXT),
        _ => None,
    }
}

/// The same for the sequences of dimensions.
pub(super) const fn is_dimension_element(tag: Tag) -> bool {
    matches!(
        tag,
        TAG_DIMENSION_ORGANIZATION_UID
            | TAG_DIMENSION_INDEX_POINTER
            | TAG_FUNCTIONAL_GROUP_POINTER
            | TAG_DIMENSION_DESCRIPTION_LABEL
    )
}

/// The same for the records of a DICOMDIR.
pub(super) const fn is_record_element(tag: Tag) -> bool {
    matches!(
        tag,
        TAG_RECORD_IN_USE | TAG_RECORD_TYPE | TAG_REFERENCED_FILE_ID
    )
}

pub(super) const UNDEFINED_LENGTH: u32 = 0xFFFF_FFFF;
pub(super) const TAG_ITEM: Tag = (0xFFFE, 0xE000);
pub(super) const TAG_ITEM_DELIM: Tag = (0xFFFE, 0xE00D);
pub(super) const TAG_SEQ_DELIM: Tag = (0xFFFE, 0xE0DD);
pub(super) const MAX_SEQUENCE_DEPTH: usize = 64;
pub(super) const MAX_SAMPLES_PER_FRAME: usize = 64 * 1024 * 1024;
pub(super) const MAX_FRAMES: usize = 65_535;
pub(super) const MAX_RLE_FRAGMENTS: usize = 65_536;
pub(super) const MAX_FG_ELEMENTS_PER_ITEM: usize = 2048;
pub(super) const MAX_FG_SEQUENCES_PER_ITEM: usize = 256;
pub(super) const MAX_DIMENSION_INDICES: usize = 256;
/// An ImageType has some ten values.
pub(super) const MAX_TEXT_VALUES: usize = 256;
pub(super) const BYTES_PER_COMPACT_SAMPLE: usize = 2;
pub(super) const BYTES_PER_PUBLIC_SAMPLE: usize = 4;
/// Default per-decode memory budget for decoded raw samples (2 GiB).
pub const DEFAULT_DECODE_MEMORY_BUDGET_BYTES: usize = 2 * 1024 * 1024 * 1024;
pub(super) const DECODE_MEMORY_ENV_VARS: [&str; 5] = [
    "TRASLUZ_DECODE_MEMORY_MB",
    "TRASLUZ_MAX_DECODE_MB",
    "TRASLUZ_DECODE_MEMORY_BUDGET_MB",
    "TRASLUZ_DECODE_BUDGET_MB",
    "TRASLUZ_MAX_MEMORY_MB",
];
