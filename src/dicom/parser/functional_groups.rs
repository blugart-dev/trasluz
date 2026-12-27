use std::sync::Arc;

use crate::error::Error;

use super::philips::{TAG_FRAME_SEQUENCE, scale_of_frame};
use super::primitives::*;
use super::sequences::*;
use super::tags::*;
use super::types::*;

pub(super) fn apply_fg_element(
    fg: &mut FunctionalGroup,
    header: &Header,
    value: &[u8],
) -> Result<(), Error> {
    if largest_value(header.tag).is_none() {
        return Ok(());
    }
    match header.tag {
        TAG_PIXEL_SPACING => {
            expect_vr(header, &[*b"DS"])?;
            let values = decode_ds_list(value, 2, "Frame PixelSpacing")?;
            fg.pixel_spacing = Some([values[0], values[1]]);
        }
        TAG_IPP => {
            expect_vr(header, &[*b"DS"])?;
            let values = decode_ds_list(value, 3, "Frame ImagePositionPatient")?;
            fg.image_position = Some([values[0], values[1], values[2]]);
        }
        TAG_IOP => {
            expect_vr(header, &[*b"DS"])?;
            let values = decode_ds_list(value, 6, "Frame ImageOrientationPatient")?;
            fg.image_orientation = Some([
                values[0], values[1], values[2], values[3], values[4], values[5],
            ]);
        }
        TAG_RESCALE_SLOPE => {
            expect_vr(header, &[*b"DS"])?;
            fg.rescale_slope = decode_optional_ds(value, "Frame RescaleSlope")?;
        }
        TAG_RESCALE_INTERCEPT => {
            expect_vr(header, &[*b"DS"])?;
            fg.rescale_intercept = decode_optional_ds(value, "Frame RescaleIntercept")?;
        }
        TAG_SPACING_BETWEEN_SLICES => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "Frame SpacingBetweenSlices"))
            {
                Ok(value) => fg.spacing_between_slices = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame SpacingBetweenSlices", &err)),
            }
        }
        TAG_SLICE_THICKNESS => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "Frame SliceThickness"))
            {
                Ok(value) => fg.slice_thickness = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame SliceThickness", &err)),
            }
        }
        TAG_WINDOW_CENTER => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds_first(value, "Frame WindowCenter"))
            {
                Ok(value) => fg.window_center = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame WindowCenter", &err)),
            }
        }
        TAG_WINDOW_WIDTH => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds_first(value, "Frame WindowWidth"))
            {
                Ok(value) => fg.window_width = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame WindowWidth", &err)),
            }
        }
        TAG_DIMENSION_INDEX_VALUES => {
            match expect_vr(header, &[*b"UL"])
                .and_then(|()| decode_u32_list(value, "DimensionIndexValues", header.order))
            {
                Ok(value) => fg.dimension_index_values = Some(value),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame DimensionIndexValues", &err)),
            }
        }
        TAG_STACK_ID => {
            match expect_vr(header, &[*b"SH"]).and_then(|()| decode_optional_text(value, "StackID"))
            {
                Ok(value) => fg.stack_id = value.map(Arc::from),
                Err(err) => fg.warnings.push(optional_warning("Frame StackID", &err)),
            }
        }
        TAG_IN_STACK_POSITION_NUMBER => {
            match expect_vr(header, &[*b"UL"])
                .and_then(|()| decode_single_u32(value, "InStackPositionNumber", header.order))
            {
                Ok(position) => fg.in_stack_position = Some(position),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame InStackPositionNumber", &err)),
            }
        }
        TAG_TEMPORAL_POSITION_INDEX => {
            match expect_vr(header, &[*b"UL"])
                .and_then(|()| decode_single_u32(value, "TemporalPositionIndex", header.order))
            {
                Ok(index) => fg.temporal_position_index = Some(index),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame TemporalPositionIndex", &err)),
            }
        }
        TAG_TEMPORAL_POSITION_IDENTIFIER => {
            match expect_vr(header, &[*b"IS"])
                .and_then(|()| decode_optional_text(value, "TemporalPositionIdentifier"))
            {
                Ok(value) => fg.temporal_position_identifier = value.map(Arc::from),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame TemporalPositionIdentifier", &err)),
            }
        }
        TAG_ACQUISITION_NUMBER => {
            match expect_vr(header, &[*b"IS"])
                .and_then(|()| decode_optional_text(value, "AcquisitionNumber"))
            {
                Ok(value) => fg.acquisition_number = value.map(Arc::from),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame AcquisitionNumber", &err)),
            }
        }
        TAG_ACQUISITION_TIME => {
            match expect_vr(header, &[*b"TM"])
                .and_then(|()| decode_optional_text(value, "AcquisitionTime"))
            {
                Ok(value) => fg.acquisition_time = value.map(Arc::from),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame AcquisitionTime", &err)),
            }
        }
        TAG_CONTENT_TIME => {
            match expect_vr(header, &[*b"TM"])
                .and_then(|()| decode_optional_text(value, "ContentTime"))
            {
                Ok(value) => fg.content_time = value.map(Arc::from),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame ContentTime", &err)),
            }
        }
        TAG_EFFECTIVE_ECHO_TIME => {
            match expect_vr(header, &[*b"FD"])
                .and_then(|()| decode_optional_fd(value, "EffectiveEchoTime", header.order))
            {
                Ok(value) => fg.effective_echo_time = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame EffectiveEchoTime", &err)),
            }
        }
        TAG_ECHO_TIME => {
            match expect_vr(header, &[*b"DS"]).and_then(|()| decode_optional_ds(value, "EchoTime"))
            {
                Ok(value) => fg.echo_time = value,
                Err(err) => fg.warnings.push(optional_warning("Frame EchoTime", &err)),
            }
        }
        TAG_ECHO_NUMBERS => {
            match expect_vr(header, &[*b"IS"])
                .and_then(|()| decode_optional_text(value, "EchoNumbers"))
            {
                Ok(value) => fg.echo_numbers = value.map(Arc::from),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame EchoNumbers", &err)),
            }
        }
        TAG_INVERSION_TIME => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "InversionTime"))
            {
                Ok(value) => fg.inversion_time = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame InversionTime", &err)),
            }
        }
        TAG_DIFFUSION_B_VALUE => {
            match expect_vr(header, &[*b"FD"])
                .and_then(|()| decode_optional_fd(value, "DiffusionBValue", header.order))
            {
                Ok(value) => fg.diffusion_b_value = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame DiffusionBValue", &err)),
            }
        }
        TAG_DIFFUSION_GRADIENT_ORIENTATION => {
            match expect_vr(header, &[*b"FD"]).and_then(|()| {
                decode_optional_fd_vec3(value, "DiffusionGradientOrientation", header.order)
            }) {
                Ok(value) => fg.diffusion_gradient_orientation = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame DiffusionGradientOrientation", &err)),
            }
        }
        TAG_FRAME_REFERENCE_TIME => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "FrameReferenceTime"))
            {
                Ok(value) => fg.frame_reference_time = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame FrameReferenceTime", &err)),
            }
        }
        TAG_TRIGGER_TIME => {
            match expect_vr(header, &[*b"DS"])
                .and_then(|()| decode_optional_ds(value, "TriggerTime"))
            {
                Ok(value) => fg.trigger_time = value,
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame TriggerTime", &err)),
            }
        }
        TAG_CARDIAC_CYCLE_POSITION => {
            match expect_vr(header, &[*b"CS"])
                .and_then(|()| decode_optional_text(value, "CardiacCyclePosition"))
            {
                Ok(value) => fg.cardiac_cycle_position = value.map(Arc::from),
                Err(err) => fg
                    .warnings
                    .push(optional_warning("Frame CardiacCyclePosition", &err)),
            }
        }
        TAG_FRAME_TYPE => {
            match expect_vr(header, &[*b"CS"]).and_then(|()| decode_multi_text(value, "FrameType"))
            {
                Ok(items) => fg.frame_type = Some(Arc::from(items)),
                Err(err) => fg.warnings.push(optional_warning("Frame FrameType", &err)),
            }
        }
        TAG_IMAGE_TYPE => {
            match expect_vr(header, &[*b"CS"]).and_then(|()| decode_multi_text(value, "ImageType"))
            {
                Ok(items) => fg.image_type = Some(Arc::from(items)),
                Err(err) => fg.warnings.push(optional_warning("Frame ImageType", &err)),
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn parse_fg_item(
    data: &[u8],
    pos: &mut usize,
    item_end: Option<usize>,
    ctx: SequenceContext,
) -> Result<FunctionalGroup, Error> {
    let mut fg = FunctionalGroup::default();
    let mut element_count = 0usize;
    let mut sequence_count = 0usize;
    while let Some(header) = next_item_header(data, pos, item_end, ctx, "functional group")? {
        element_count += 1;
        if element_count > MAX_FG_ELEMENTS_PER_ITEM {
            return Err(Error::over_limit(format!(
                "functional group item exceeds the limit of {MAX_FG_ELEMENTS_PER_ITEM} elements"
            )));
        }
        if is_functional_group_field_sequence(header.tag) {
            sequence_count += 1;
            if sequence_count > MAX_FG_SEQUENCES_PER_ITEM {
                return Err(Error::over_limit(format!(
                    "functional group item exceeds the limit of {MAX_FG_SEQUENCES_PER_ITEM} sequences"
                )));
            }
            let nested_ctx = SequenceContext {
                depth: ctx.depth + 1,
                max_items: MAX_NESTED_FG_ITEMS,
                ..ctx
            };
            let items = parse_sequence_from_header(data, pos, &header, nested_ctx, parse_fg_item)?;
            for item in items {
                fg.overlay_from(item);
            }
            continue;
        }
        if header.tag == TAG_FRAME_SEQUENCE {
            fg.philips_scale = scale_of_frame(data, *pos, &header, ctx);
        }
        if header.length == UNDEFINED_LENGTH || (!ctx.implicit && header.vr == Some(*b"SQ")) {
            skip_value_after_header(data, pos, ctx.bound, ctx.implicit, ctx.depth, &header)?;
            continue;
        }
        let len = checked_item_len(header.length, "functional group element")?;
        let value = read_bytes(data, pos, len, ctx.bound)?;
        apply_fg_element(&mut fg, &header, value)?;
    }
    Ok(fg)
}

pub(super) fn parse_dimension_index_item(
    data: &[u8],
    pos: &mut usize,
    item_end: Option<usize>,
    ctx: SequenceContext,
) -> Result<DimensionIndexDefinition, Error> {
    let mut definition = DimensionIndexDefinition::default();
    while let Some(header) = next_item_header(data, pos, item_end, ctx, "DimensionIndexSequence")? {
        if header.length == UNDEFINED_LENGTH || (!ctx.implicit && header.vr == Some(*b"SQ")) {
            skip_value_after_header(data, pos, ctx.bound, ctx.implicit, ctx.depth, &header)?;
            continue;
        }
        let len = checked_item_len(header.length, "dimension index element")?;
        let value = read_bytes(data, pos, len, ctx.bound)?;
        if !is_dimension_element(header.tag) {
            continue;
        }
        match header.tag {
            TAG_DIMENSION_DESCRIPTION_LABEL => {
                match expect_vr(&header, &[*b"LO"])
                    .and_then(|()| decode_optional_text(value, "DimensionDescriptionLabel"))
                {
                    Ok(label) => definition.label = label,
                    Err(err) => definition
                        .warnings
                        .push(optional_warning("DimensionDescriptionLabel", &err)),
                }
            }
            TAG_DIMENSION_INDEX_POINTER => {
                match expect_vr(&header, &[*b"AT"])
                    .and_then(|()| decode_at(value, "DimensionIndexPointer", header.order))
                {
                    Ok(pointer) => definition.dimension_index_pointer = Some(pointer),
                    Err(err) => definition
                        .warnings
                        .push(optional_warning("DimensionIndexPointer", &err)),
                }
            }
            TAG_FUNCTIONAL_GROUP_POINTER => {
                match expect_vr(&header, &[*b"AT"])
                    .and_then(|()| decode_at(value, "FunctionalGroupPointer", header.order))
                {
                    Ok(pointer) => definition.functional_group_pointer = Some(pointer),
                    Err(err) => definition
                        .warnings
                        .push(optional_warning("FunctionalGroupPointer", &err)),
                }
            }
            _ => {}
        }
    }
    Ok(definition)
}

pub(super) fn parse_dimension_organization_item(
    data: &[u8],
    pos: &mut usize,
    item_end: Option<usize>,
    ctx: SequenceContext,
) -> Result<String, Error> {
    let mut organization_uid = String::new();
    while let Some(header) =
        next_item_header(data, pos, item_end, ctx, "DimensionOrganizationSequence")?
    {
        if header.length == UNDEFINED_LENGTH || (!ctx.implicit && header.vr == Some(*b"SQ")) {
            skip_value_after_header(data, pos, ctx.bound, ctx.implicit, ctx.depth, &header)?;
            continue;
        }
        let len = checked_item_len(header.length, "dimension organization element")?;
        let value = read_bytes(data, pos, len, ctx.bound)?;
        if header.tag == TAG_DIMENSION_ORGANIZATION_UID {
            expect_vr(&header, &[*b"UI"])?;
            organization_uid = decode_text(value)?;
        }
    }
    Ok(organization_uid)
}
