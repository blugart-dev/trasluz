use std::sync::Arc;

use crate::dicom::csa::CsaInfo;
use crate::dicom::jpeg::JpegProcess;
use crate::dicom::rle::EncapsulatedFragment;
use crate::error::Error;
use crate::limits::shortened;

use super::charset::CharacterSet;
use super::details::Details;
use super::primitives::is_pixel_shape;
use super::tags::ByteOrder;
use super::tags::Tag;

/// Supported DICOM Photometric Interpretation values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotometricInterpretation {
    Monochrome1,
    Monochrome2,
    Rgb,
    YbrFull,
    YbrFull422,
    YbrRct,
    YbrIct,
    PaletteColor,
}

impl PhotometricInterpretation {
    pub const fn as_str(self) -> &'static str {
        match self {
            PhotometricInterpretation::Monochrome1 => "MONOCHROME1",
            PhotometricInterpretation::Monochrome2 => "MONOCHROME2",
            PhotometricInterpretation::Rgb => "RGB",
            PhotometricInterpretation::YbrFull => "YBR_FULL",
            PhotometricInterpretation::YbrFull422 => "YBR_FULL_422",
            PhotometricInterpretation::YbrRct => "YBR_RCT",
            PhotometricInterpretation::YbrIct => "YBR_ICT",
            PhotometricInterpretation::PaletteColor => "PALETTE COLOR",
        }
    }

    pub const fn is_color(self) -> bool {
        matches!(
            self,
            PhotometricInterpretation::Rgb
                | PhotometricInterpretation::YbrFull
                | PhotometricInterpretation::YbrFull422
                | PhotometricInterpretation::YbrRct
                | PhotometricInterpretation::YbrIct
                | PhotometricInterpretation::PaletteColor
        )
    }

    pub(super) const fn is_ybr(self) -> bool {
        matches!(self, Self::YbrFull | Self::YbrFull422)
    }
}

/// One palette colour lookup-table channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteChannel {
    pub first_mapped_value: i32,
    pub bits_per_entry: u8,
    pub values: Vec<u16>,
}

/// Resolved PALETTE COLOR lookup tables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteColorLut {
    pub red: PaletteChannel,
    pub green: PaletteChannel,
    pub blue: PaletteChannel,
}

/// Transfer syntaxes supported by this engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferSyntax {
    ExplicitVrLittleEndian,
    ImplicitVrLittleEndian,
    ExplicitVrBigEndian,
    DeflatedExplicitVrLittleEndian,
    EncapsulatedUncompressedExplicitVrLittleEndian,
    RleLossless,
    JpegBaseline,
    JpegExtended,
    JpegLsLossless,
    JpegLsNearLossless,
    JpegLosslessProcess14,
    JpegLosslessSv1,
    Jpeg2000Lossless,
    Jpeg2000,
}

impl TransferSyntax {
    pub const fn uid(self) -> &'static str {
        match self {
            TransferSyntax::ExplicitVrLittleEndian => "1.2.840.10008.1.2.1",
            TransferSyntax::ImplicitVrLittleEndian => "1.2.840.10008.1.2",
            TransferSyntax::ExplicitVrBigEndian => "1.2.840.10008.1.2.2",
            TransferSyntax::DeflatedExplicitVrLittleEndian => "1.2.840.10008.1.2.1.99",
            TransferSyntax::EncapsulatedUncompressedExplicitVrLittleEndian => {
                "1.2.840.10008.1.2.1.98"
            }
            TransferSyntax::RleLossless => "1.2.840.10008.1.2.5",
            TransferSyntax::JpegBaseline => "1.2.840.10008.1.2.4.50",
            TransferSyntax::JpegExtended => "1.2.840.10008.1.2.4.51",
            TransferSyntax::JpegLsLossless => "1.2.840.10008.1.2.4.80",
            TransferSyntax::JpegLsNearLossless => "1.2.840.10008.1.2.4.81",
            TransferSyntax::JpegLosslessProcess14 => "1.2.840.10008.1.2.4.57",
            TransferSyntax::JpegLosslessSv1 => "1.2.840.10008.1.2.4.70",
            TransferSyntax::Jpeg2000Lossless => "1.2.840.10008.1.2.4.90",
            TransferSyntax::Jpeg2000 => "1.2.840.10008.1.2.4.91",
        }
    }

    pub(super) const fn jpeg_process(self) -> Option<JpegProcess> {
        Some(match self {
            Self::JpegBaseline => JpegProcess::Baseline,
            Self::JpegExtended => JpegProcess::Extended,
            Self::JpegLosslessProcess14 | Self::JpegLosslessSv1 => JpegProcess::Lossless,
            Self::JpegLsLossless => JpegProcess::Ls,
            Self::JpegLsNearLossless => JpegProcess::LsNear,
            _ => return None,
        })
    }

    pub const fn is_lossy(self) -> bool {
        matches!(
            self,
            TransferSyntax::JpegBaseline
                | TransferSyntax::JpegExtended
                | TransferSyntax::JpegLsNearLossless
                | TransferSyntax::Jpeg2000
        )
    }

    pub(super) const fn byte_order(self) -> ByteOrder {
        match self {
            TransferSyntax::ExplicitVrBigEndian => ByteOrder::Big,
            _ => ByteOrder::Little,
        }
    }

    /// Whether the samples have to be decoded; deflated files are not
    /// counted, as what they inflate to are the samples.
    pub(crate) const fn is_compressed(self) -> bool {
        !matches!(
            self,
            TransferSyntax::ExplicitVrLittleEndian
                | TransferSyntax::ImplicitVrLittleEndian
                | TransferSyntax::ExplicitVrBigEndian
                | TransferSyntax::DeflatedExplicitVrLittleEndian
                | TransferSyntax::EncapsulatedUncompressedExplicitVrLittleEndian
        )
    }

    pub(super) const fn is_deflated(self) -> bool {
        matches!(self, TransferSyntax::DeflatedExplicitVrLittleEndian)
    }

    pub fn from_uid(uid: &str) -> Result<Self, Error> {
        match uid {
            "1.2.840.10008.1.2.1" => Ok(TransferSyntax::ExplicitVrLittleEndian),
            "1.2.840.10008.1.2" => Ok(TransferSyntax::ImplicitVrLittleEndian),
            "1.2.840.10008.1.2.2" => Ok(TransferSyntax::ExplicitVrBigEndian),
            "1.2.840.10008.1.2.1.99" => Ok(TransferSyntax::DeflatedExplicitVrLittleEndian),
            "1.2.840.10008.1.2.1.98" => {
                Ok(TransferSyntax::EncapsulatedUncompressedExplicitVrLittleEndian)
            }
            "1.2.840.10008.1.2.5" => Ok(TransferSyntax::RleLossless),
            "1.2.840.10008.1.2.4.50" => Ok(TransferSyntax::JpegBaseline),
            "1.2.840.10008.1.2.4.51" => Ok(TransferSyntax::JpegExtended),
            "1.2.840.10008.1.2.4.80" => Ok(TransferSyntax::JpegLsLossless),
            "1.2.840.10008.1.2.4.81" => Ok(TransferSyntax::JpegLsNearLossless),
            "1.2.840.10008.1.2.4.57" => Ok(TransferSyntax::JpegLosslessProcess14),
            "1.2.840.10008.1.2.4.70" => Ok(TransferSyntax::JpegLosslessSv1),
            "1.2.840.10008.1.2.4.90" => Ok(TransferSyntax::Jpeg2000Lossless),
            "1.2.840.10008.1.2.4.91" => Ok(TransferSyntax::Jpeg2000),
            other => Err(Error::Unsupported(format!(
                "unsupported transfer syntax UID {other}; supported transfer syntaxes are \
                 Explicit VR Little Endian (1.2.840.10008.1.2.1), Implicit VR Little Endian \
                 (1.2.840.10008.1.2), Explicit VR Big Endian (1.2.840.10008.1.2.2), \
                 Deflated Explicit VR Little Endian (1.2.840.10008.1.2.1.99), Encapsulated \
                 Uncompressed Explicit VR Little Endian (1.2.840.10008.1.2.1.98), RLE \
                 Lossless (1.2.840.10008.1.2.5), JPEG Baseline \
                 (1.2.840.10008.1.2.4.50), JPEG Extended Sequential \
                 (1.2.840.10008.1.2.4.51), JPEG-LS Lossless (1.2.840.10008.1.2.4.80), \
                 JPEG-LS Near-Lossless (1.2.840.10008.1.2.4.81), JPEG Lossless Process 14 \
                 (1.2.840.10008.1.2.4.57), JPEG Lossless SV1 (1.2.840.10008.1.2.4.70), \
                 JPEG 2000 Lossless (1.2.840.10008.1.2.4.90), and JPEG 2000 \
                 (1.2.840.10008.1.2.4.91)"
            ))),
        }
    }
}

/// One decoded frame of raw integer samples in row-major order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub samples: Vec<i32>,
}

/// Resolved per-frame geometry, rescale, window, and grouping metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameMetadata {
    pub image_position: [f64; 3],
    pub image_orientation: [f64; 6],
    pub pixel_spacing_mm: [f64; 2],
    pub slice_thickness_mm: Option<f64>,
    pub spacing_between_slices_mm: Option<f64>,
    pub rescale_slope: f64,
    pub rescale_intercept: f64,
    pub window_center: Option<f64>,
    pub window_width: Option<f64>,
    pub dimension_index_values: Arc<[u32]>,
    pub stack_id: Option<Arc<str>>,
    pub in_stack_position: Option<u32>,
    pub temporal_position_index: Option<u32>,
    pub temporal_position_identifier: Option<Arc<str>>,
    pub acquisition_number: Option<Arc<str>>,
    pub acquisition_time: Option<Arc<str>>,
    pub content_time: Option<Arc<str>>,
    pub effective_echo_time: Option<f64>,
    pub echo_time: Option<f64>,
    pub echo_numbers: Option<Arc<str>>,
    pub inversion_time: Option<f64>,
    pub diffusion_b_value: Option<f64>,
    pub diffusion_gradient_orientation: Option<[f64; 3]>,
    pub frame_reference_time: Option<f64>,
    pub trigger_time: Option<f64>,
    pub cardiac_cycle_position: Option<Arc<str>>,
    pub frame_type: Arc<[String]>,
    pub image_type: Arc<[String]>,
    /// Slope and intercept of the private scale of an MR of Philips.
    pub(crate) philips_scale: Option<[f64; 2]>,
}

impl FrameMetadata {
    fn texts(&self) -> [Option<&Arc<str>>; 7] {
        [
            self.stack_id.as_ref(),
            self.temporal_position_identifier.as_ref(),
            self.acquisition_number.as_ref(),
            self.acquisition_time.as_ref(),
            self.content_time.as_ref(),
            self.echo_numbers.as_ref(),
            self.cardiac_cycle_position.as_ref(),
        ]
    }

    /// Its memory, without what it shares with the `previous` one.
    fn memory_beside(&self, previous: Option<&Self>) -> usize {
        let is_shared = |text: &Arc<str>| {
            let others = previous.map(Self::texts).into_iter().flatten().flatten();
            others.into_iter().any(|other| Arc::ptr_eq(text, other))
        };
        let is_shared_list = |list: &Arc<[String]>| {
            previous.is_some_and(|other| {
                Arc::ptr_eq(list, &other.frame_type) || Arc::ptr_eq(list, &other.image_type)
            })
        };
        let texts = self.texts().into_iter().flatten();
        let lists = [&self.frame_type, &self.image_type];
        let own_texts = texts.filter(|text| !is_shared(text)).map(|text| text.len());
        let own_lists = lists.into_iter().filter(|list| !is_shared_list(list));
        let numbers = &self.dimension_index_values;
        let own_numbers = match previous {
            Some(other) if Arc::ptr_eq(numbers, &other.dimension_index_values) => 0,
            _ => size_of_val(&numbers[..]),
        };
        size_of::<Self>()
            + own_numbers
            + own_texts.sum::<usize>()
            + own_lists
                .flat_map(|list| list.iter())
                .map(|text| size_of::<String>() + text.len())
                .sum::<usize>()
    }
}

/// Each warning once, and not more than a person could read: a damaged file
/// may give one for every few bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Warnings(Vec<String>);

impl Warnings {
    const MAX: usize = 100;

    pub(super) fn push(&mut self, warning: String) {
        let warning = shortened(warning);
        if self.0.len() < Self::MAX && !self.0.contains(&warning) {
            self.0.push(warning);
        }
    }

    pub(super) fn add(&mut self, others: &Self) {
        for warning in &others.0 {
            if !self.0.contains(warning) {
                self.push(warning.clone());
            }
        }
    }

    pub(super) fn into_vec(self) -> Vec<String> {
        self.0
    }
}

/// One entry of the Enhanced DICOM DimensionIndexSequence (0020,9222).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DimensionIndexDefinition {
    pub organization_uid: Option<String>,
    pub dimension_index_pointer: Option<(u16, u16)>,
    pub functional_group_pointer: Option<(u16, u16)>,
    pub label: Option<String>,
    pub(crate) warnings: Warnings,
}

/// Parsed DICOM image object with geometry, rescale, and decoded pixel frames.
#[derive(Debug, Clone)]
pub struct DicomImage {
    pub transfer_syntax: TransferSyntax,
    pub series_uid: String,
    pub modality: String,
    pub rows: usize,
    pub cols: usize,
    pub samples_per_pixel: usize,
    pub photometric_interpretation: PhotometricInterpretation,
    pub planar_configuration: u8,
    pub palette_color_lut: Option<PaletteColorLut>,
    pub has_geometry: bool,
    pub bits_allocated: u16,
    pub bits_stored: u16,
    pub high_bit: u16,
    pub pixel_representation: u16,
    pub number_of_frames: usize,
    pub pixel_spacing_mm: [f64; 2],
    pub image_position: [f64; 3],
    pub image_orientation: [f64; 6],
    pub rescale_slope: f64,
    pub rescale_intercept: f64,
    pub spacing_between_slices_mm: Option<f64>,
    pub slice_thickness_mm: Option<f64>,
    pub instance_number: Option<i32>,
    pub monochrome1: bool,
    pub lossy_image_compression: bool,
    pub window_center: Option<f64>,
    pub window_width: Option<f64>,
    pub frame_metadata: Vec<FrameMetadata>,
    pub dimension_indices: Vec<DimensionIndexDefinition>,
    pub enhanced_multiframe: bool,
    pub series_description: Option<String>,
    pub study_uid: Option<String>,
    pub study_description: Option<String>,
    pub body_part: Option<String>,
    /// Non-fatal warnings collected while parsing optional/display metadata.
    pub warnings: Vec<String>,
    /// DICOM ImageType values (for classification, not free-text output).
    pub image_type: Vec<String>,
    pub(crate) patient_name: Option<String>,
    pub(crate) patient_id: Option<String>,
    pub(crate) patient_birth_date: Option<String>,
    pub(crate) accession_number: Option<String>,
    pub(crate) pixel_digests: Vec<Option<u128>>,
    /// How fast to show the frames, if the file says it.
    pub(crate) frames_per_second: Option<f64>,
    pub(crate) details: Arc<Details>,
    pub frames: Vec<Frame>,
}

impl DicomImage {
    pub fn is_color(&self) -> bool {
        self.photometric_interpretation.is_color()
    }

    /// Memory of everything but the pixels.
    pub(crate) fn description_memory(&self) -> usize {
        let optional = [
            &self.series_description,
            &self.study_uid,
            &self.study_description,
            &self.body_part,
            &self.patient_name,
            &self.patient_id,
            &self.patient_birth_date,
            &self.accession_number,
        ];
        let palette = self.palette_color_lut.as_ref().map_or(0, |palette| {
            [&palette.red, &palette.green, &palette.blue]
                .iter()
                .map(|channel| size_of_val(channel.values.as_slice()))
                .sum()
        });
        let indices = self.dimension_indices.iter().map(|index| {
            let texts = [&index.organization_uid, &index.label];
            size_of::<DimensionIndexDefinition>()
                + texts.into_iter().flatten().map(String::len).sum::<usize>()
        });
        // Frames share the texts that the file gives only once.
        let mut previous = None;
        let frames = self.frame_metadata.iter().map(|frame| {
            let size = frame.memory_beside(previous);
            previous = Some(frame);
            size
        });
        [&self.series_uid, &self.modality]
            .into_iter()
            .chain(optional.into_iter().flatten())
            .chain(&self.warnings)
            .chain(&self.image_type)
            .map(String::len)
            .chain(indices)
            .chain(frames)
            .fold(palette, usize::saturating_add)
            .saturating_add(self.details.memory())
    }

    /// Height and width of the pixels of a frame, to draw them with their
    /// proportion. They are millimetres in the body only if `has_geometry`.
    pub(crate) fn pixel_shape(&self, frame: usize) -> [f64; 2] {
        self.frame_metadata
            .get(frame)
            .map(|frame| frame.pixel_spacing_mm)
            .filter(|shape| self.has_geometry || is_pixel_shape(*shape))
            .unwrap_or([1.0, 1.0])
    }

    /// Bits of each colour channel. Palettes always give 8.
    pub(crate) fn color_bits(&self) -> u16 {
        match self.photometric_interpretation {
            interpretation if !interpretation.is_color() => 8,
            PhotometricInterpretation::PaletteColor => 8,
            _ => self.bits_stored.max(8),
        }
    }

    /// A colour channel as the 8 bits that are shown.
    pub(crate) fn color_byte(&self, value: i32) -> u8 {
        let most = (1i64 << self.color_bits()) - 1;
        if most == 255 {
            // Almost always, and there are many.
            return value.clamp(0, 255) as u8;
        }
        let value = i64::from(value).clamp(0, most);
        ((value * 255 + most / 2) / most) as u8
    }
}
#[derive(Debug)]
pub(super) struct Header {
    pub(super) tag: Tag,
    pub(super) vr: Option<[u8; 2]>,
    pub(super) length: u32,
    pub(super) order: ByteOrder,
}
pub(super) struct RawFields {
    pub(super) character_set: CharacterSet,
    pub(super) series_uid: Option<String>,
    pub(super) sop_class_uid: Option<String>,
    pub(super) modality: Option<String>,
    pub(super) rows: Option<usize>,
    pub(super) cols: Option<usize>,
    pub(super) samples_per_pixel: Option<usize>,
    pub(super) planar_configuration: Option<u16>,
    pub(super) palette_red_descriptor: Option<[u16; 3]>,
    pub(super) palette_green_descriptor: Option<[u16; 3]>,
    pub(super) palette_blue_descriptor: Option<[u16; 3]>,
    pub(super) palette_red_data: Option<Vec<u16>>,
    pub(super) palette_green_data: Option<Vec<u16>>,
    pub(super) palette_blue_data: Option<Vec<u16>>,
    pub(super) bits_allocated: Option<u16>,
    pub(super) bits_stored: Option<u16>,
    pub(super) high_bit: Option<u16>,
    pub(super) pixel_representation: Option<u16>,
    pub(super) number_of_frames: Option<usize>,
    pub(super) frames_per_second: Option<f64>,
    pub(super) pixel_spacing: Option<[f64; 2]>,
    pub(super) image_position: Option<[f64; 3]>,
    pub(super) image_orientation: Option<[f64; 6]>,
    pub(super) rescale_slope: Option<f64>,
    pub(super) rescale_intercept: Option<f64>,
    pub(super) spacing_between_slices: Option<f64>,
    pub(super) slice_thickness: Option<f64>,
    pub(super) instance_number: Option<i32>,
    pub(super) photometric_interpretation: Option<String>,
    pub(super) lossy_image_compression: Option<bool>,
    pub(super) series_description: Option<String>,
    pub(super) study_uid: Option<String>,
    pub(super) study_description: Option<String>,
    pub(super) body_part: Option<String>,
    pub(super) patient_name: Option<String>,
    pub(super) patient_id: Option<String>,
    pub(super) patient_birth_date: Option<String>,
    pub(super) accession_number: Option<String>,
    pub(super) shared_functional_groups: Option<FunctionalGroup>,
    pub(super) per_frame_functional_groups: Vec<FunctionalGroup>,
    pub(super) dimension_indices: Vec<DimensionIndexDefinition>,
    pub(super) dimension_organization_uids: Vec<String>,
    pub(super) top_descriptors: FunctionalGroup,
    pub(super) has_modality_lut_sequence: bool,
    /// Its pixels are decimals, which have an element of their own.
    pub(super) has_float_pixels: bool,
    pub(super) has_enhanced_functional_groups: bool,
    pub(super) seen_per_frame_functional_groups: bool,
    pub(super) pixel_data: Option<PixelDataRaw>,
    pub(super) pixel_data_ow: bool,
    pub(super) csa_image_info: Option<CsaInfo>,
    pub(super) csa_series_info: Option<CsaInfo>,
    pub(super) mosaic_count: Option<usize>,
    pub(super) details: Details,
    pub(super) warnings: Warnings,
}

#[derive(Debug, Clone, Default)]
pub(super) struct FunctionalGroup {
    pub(super) pixel_spacing: Option<[f64; 2]>,
    /// Height and width of the pixels when there is no `pixel_spacing`. Only
    /// their proportion counts.
    pub(super) pixel_shape: Option<[f64; 2]>,
    pub(super) image_position: Option<[f64; 3]>,
    pub(super) image_orientation: Option<[f64; 6]>,
    pub(super) rescale_slope: Option<f64>,
    pub(super) rescale_intercept: Option<f64>,
    pub(super) spacing_between_slices: Option<f64>,
    pub(super) slice_thickness: Option<f64>,
    pub(super) window_center: Option<f64>,
    pub(super) window_width: Option<f64>,
    pub(super) dimension_index_values: Option<Arc<[u32]>>,
    pub(super) stack_id: Option<Arc<str>>,
    pub(super) in_stack_position: Option<u32>,
    pub(super) temporal_position_index: Option<u32>,
    pub(super) temporal_position_identifier: Option<Arc<str>>,
    pub(super) acquisition_number: Option<Arc<str>>,
    pub(super) acquisition_time: Option<Arc<str>>,
    pub(super) content_time: Option<Arc<str>>,
    pub(super) effective_echo_time: Option<f64>,
    pub(super) echo_time: Option<f64>,
    pub(super) echo_numbers: Option<Arc<str>>,
    pub(super) inversion_time: Option<f64>,
    pub(super) diffusion_b_value: Option<f64>,
    pub(super) diffusion_gradient_orientation: Option<[f64; 3]>,
    pub(super) frame_reference_time: Option<f64>,
    pub(super) trigger_time: Option<f64>,
    pub(super) cardiac_cycle_position: Option<Arc<str>>,
    pub(super) frame_type: Option<Arc<[String]>>,
    pub(super) image_type: Option<Arc<[String]>>,
    pub(super) philips_scale: Option<[f64; 2]>,
    pub(super) warnings: Warnings,
}

impl FunctionalGroup {
    pub(super) fn overlay_from(&mut self, other: FunctionalGroup) {
        macro_rules! overlay {
            ($($field:ident),* $(,)?) => {
                $(if other.$field.is_some() { self.$field = other.$field; })*
            };
        }
        overlay!(
            pixel_spacing,
            image_position,
            image_orientation,
            rescale_slope,
            rescale_intercept,
            spacing_between_slices,
            slice_thickness,
            window_center,
            window_width,
            dimension_index_values,
            stack_id,
            in_stack_position,
            temporal_position_index,
            temporal_position_identifier,
            acquisition_number,
            acquisition_time,
            content_time,
            effective_echo_time,
            echo_time,
            echo_numbers,
            inversion_time,
            diffusion_b_value,
            diffusion_gradient_orientation,
            frame_reference_time,
            trigger_time,
            cardiac_cycle_position,
            frame_type,
            image_type,
            philips_scale,
        );
    }
}

#[derive(Debug, Clone)]
pub(super) enum PixelDataRaw {
    Defined {
        offset: usize,
        len: usize,
    },
    Encapsulated {
        bot: Vec<u8>,
        fragments: Vec<EncapsulatedFragment>,
    },
}

#[derive(Debug, Clone)]
pub(super) struct MosaicSpec {
    pub(super) grid: usize,
    pub(super) tile_rows: usize,
    pub(super) tile_cols: usize,
    pub(super) slices: usize,
    pub(super) spacing_mm: f64,
    pub(super) slice_step: [f64; 3],
    pub(super) first_tile_origin: [f64; 3],
    pub(super) assumption_warnings: Vec<String>,
}
pub(super) struct ValidatedImage {
    pub(super) transfer_syntax: TransferSyntax,
    pub(super) series_uid: String,
    pub(super) modality: String,
    pub(super) rows: usize,
    pub(super) cols: usize,
    pub(super) logical_rows: usize,
    pub(super) logical_cols: usize,
    pub(super) logical_number_of_frames: usize,
    pub(super) samples_per_pixel: usize,
    pub(super) photometric: PhotometricInterpretation,
    pub(super) planar_configuration: u8,
    pub(super) palette_color: Option<PaletteColorLut>,
    pub(super) has_geometry: bool,
    pub(super) expected_frame_bytes: usize,
    pub(super) decoded_samples_per_frame: usize,
    pub(super) bits_allocated: u16,
    pub(super) bits_stored: u16,
    pub(super) high_bit: u16,
    pub(super) pixel_representation: u16,
    pub(super) number_of_frames: usize,
    pub(super) pixel_spacing_mm: [f64; 2],
    pub(super) image_position: [f64; 3],
    pub(super) image_orientation: [f64; 6],
    pub(super) rescale_slope: f64,
    pub(super) rescale_intercept: f64,
    pub(super) spacing_between_slices_mm: Option<f64>,
    pub(super) slice_thickness_mm: Option<f64>,
    pub(super) window_center: Option<f64>,
    pub(super) window_width: Option<f64>,
    pub(super) frame_metadata: Vec<FrameMetadata>,
    pub(super) dimension_indices: Vec<DimensionIndexDefinition>,
    pub(super) enhanced_multiframe: bool,
    pub(super) series_description: Option<String>,
    pub(super) study_uid: Option<String>,
    pub(super) study_description: Option<String>,
    pub(super) body_part: Option<String>,
    pub(super) patient_name: Option<String>,
    pub(super) patient_id: Option<String>,
    pub(super) patient_birth_date: Option<String>,
    pub(super) accession_number: Option<String>,
    pub(super) image_type: Vec<String>,
    pub(super) instance_number: Option<i32>,
    pub(super) monochrome1: bool,
    pub(super) lossy_image_compression: bool,
    pub(super) warnings: Vec<String>,
    pub(super) pixel_digests: Vec<Option<u128>>,
    pub(super) frames_per_second: Option<f64>,
    pub(super) details: Arc<Details>,
    pub(super) mosaic: Option<MosaicSpec>,
    pub(super) pixel_data: PixelDataRaw,
    pub(super) swap_8bit_ow: bool,
    pub(super) samples_per_frame: usize,
    /// What the digests of the pixels depend on, besides them.
    pub(super) digest_params: [u64; 6],
}

impl ValidatedImage {
    pub(super) fn is_color(&self) -> bool {
        self.photometric.is_color()
    }

    pub(super) fn logical_decoded_samples_per_frame(&self) -> Option<usize> {
        let pixels = self.logical_rows.checked_mul(self.logical_cols)?;
        if self.is_color() && self.mosaic.is_none() {
            pixels.checked_mul(3)
        } else {
            Some(pixels)
        }
    }

    /// Memory to decode one stored frame: its samples as they are and as they
    /// are given, and what the decoder works with, as measured with images of
    /// 33 million samples.
    pub(super) fn decoding_memory(&self) -> usize {
        let bytes_per_sample = match self.transfer_syntax {
            TransferSyntax::Jpeg2000 | TransferSyntax::Jpeg2000Lossless => 14,
            syntax if syntax.is_compressed() => 10,
            _ => 4,
        };
        self.decoded_samples_per_frame
            .saturating_mul(bytes_per_sample)
    }

    pub(super) fn metadata_image(&self) -> DicomImage {
        DicomImage {
            transfer_syntax: self.transfer_syntax,
            series_uid: self.series_uid.clone(),
            modality: self.modality.clone(),
            rows: self.logical_rows,
            cols: self.logical_cols,
            samples_per_pixel: self.samples_per_pixel,
            photometric_interpretation: self.photometric,
            planar_configuration: self.planar_configuration,
            palette_color_lut: self.palette_color.clone(),
            has_geometry: self.has_geometry,
            bits_allocated: self.bits_allocated,
            bits_stored: self.bits_stored,
            high_bit: self.high_bit,
            pixel_representation: self.pixel_representation,
            number_of_frames: self.logical_number_of_frames,
            pixel_spacing_mm: self.pixel_spacing_mm,
            image_position: self.image_position,
            image_orientation: self.image_orientation,
            rescale_slope: self.rescale_slope,
            rescale_intercept: self.rescale_intercept,
            spacing_between_slices_mm: self.spacing_between_slices_mm,
            slice_thickness_mm: self.slice_thickness_mm,
            instance_number: self.instance_number,
            monochrome1: self.monochrome1,
            lossy_image_compression: self.lossy_image_compression,
            window_center: self.window_center,
            window_width: self.window_width,
            frame_metadata: self.frame_metadata.clone(),
            dimension_indices: self.dimension_indices.clone(),
            enhanced_multiframe: self.enhanced_multiframe || self.mosaic.is_some(),
            series_description: self.series_description.clone(),
            study_uid: self.study_uid.clone(),
            study_description: self.study_description.clone(),
            body_part: self.body_part.clone(),
            warnings: self.warnings.clone(),
            image_type: self.image_type.clone(),
            patient_name: self.patient_name.clone(),
            patient_id: self.patient_id.clone(),
            patient_birth_date: self.patient_birth_date.clone(),
            accession_number: self.accession_number.clone(),
            pixel_digests: self.pixel_digests.clone(),
            frames_per_second: self.frames_per_second,
            details: Arc::clone(&self.details),
            frames: Vec::new(),
        }
    }
}
