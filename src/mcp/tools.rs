use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::render::{Window, render_mip_capped_view, render_slice_capped_view};
use crate::volume::{scan_series_metadata, scan_series_metadata_recursive};

use super::args::ListArgs;
use super::args_line::{LineProfileArgs, PointSpec};
use super::args_probe::{ExtremaArgs, ProbeArgs, ProbeTarget, RegionArgs};
use super::args_render::RenderArgs;
use super::geometry::{
    dot3, image_pixel_to_voxel_continuous, map_region_from_image, nearest_voxel_index,
    patient_to_voxel_continuous, region_shape_voxel_json, region_statistics_value,
    resolve_render_metadata, sample_rescaled_continuous, validate_patient_slice_extent,
    validate_voxel_continuous_point, voxel_continuous_to_patient_mm,
};
use super::presentation::{
    is_allow_listed_body_part, output_warnings, render_metadata_json, safe_warning,
    study_series_json, volume_series_json,
};
use super::protocol::tool_image_and_text;
use super::windows::resolve_view_window;
use super::{McpServer, ToolCallError};

impl McpServer {
    pub(super) fn tool_list_series(&mut self, args: ListArgs) -> Result<String, String> {
        let dir = self.resolve_directory(&args.directory)?;
        let scan_result = if args.recursive {
            scan_series_metadata_recursive(&dir)
        } else {
            scan_series_metadata(&dir)
        };
        let mut scan = scan_result.map_err(|err| {
            if self.show_free_text {
                err.to_string()
            } else {
                "failed to scan directory".to_string()
            }
        })?;
        for volume in &mut scan.volumes {
            self.ensure_split_folder_warning(volume);
        }
        let show_free_text = self.show_free_text;
        let total = scan.volumes.len();
        let start = args.offset.min(total);
        let end = start.saturating_add(args.limit).min(total);
        let page_volumes = &scan.volumes[start..end];
        let mut series_entries = Vec::with_capacity(page_volumes.len());
        for volume in page_volumes {
            let directory = volume
                .source_directory
                .as_deref()
                .and_then(|path| self.directory_display_for_path(path));
            let emitted_uid = self.emit_uid(&volume.series_uid);
            let emitted_modality = self.emit_modality(&volume.modality);
            let emitted_study_uid = volume.study_uid.as_deref().map(|uid| self.emit_uid(uid));
            series_entries.push(volume_series_json(
                volume,
                args.detail,
                show_free_text,
                directory.as_deref(),
                &emitted_uid,
                &emitted_modality,
                emitted_study_uid.as_deref(),
            ));
        }
        let skipped_values: Option<Vec<Value>> = if args.detail {
            let mut values = Vec::with_capacity(scan.skipped.len());
            for entry in &scan.skipped {
                values.push(self.skipped_entry_json(entry));
            }
            Some(values)
        } else {
            None
        };
        let has_more = end < total;
        let display_directory = self
            .directory_display_for_path(&dir)
            .unwrap_or_else(|| ".".to_string());
        let mut payload = json!({
            "directory": display_directory,
            "series": series_entries,
            "total": total,
            "offset": start,
            "limit": args.limit,
            "has_more": has_more,
            "next_offset": if has_more { Some(end) } else { None },
            "skipped_count": scan.skipped.len()
        });
        if args.recursive {
            payload["recursive"] = json!(true);
        }
        if args.detail {
            payload["skipped"] = Value::Array(skipped_values.unwrap_or_default());
        }
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }

    pub(super) fn tool_list_studies(&mut self, args: ListArgs) -> Result<String, String> {
        let dir = self.resolve_directory(&args.directory)?;
        let scan_result = if args.recursive {
            scan_series_metadata_recursive(&dir)
        } else {
            scan_series_metadata(&dir)
        };
        let mut scan = scan_result.map_err(|err| {
            if self.show_free_text {
                err.to_string()
            } else {
                "failed to scan directory".to_string()
            }
        })?;
        for volume in &mut scan.volumes {
            self.ensure_split_folder_warning(volume);
        }
        let show_free_text = self.show_free_text;
        struct StudyBucket {
            raw_study_uid: Option<String>,
            description: Option<String>,
            body_part: Option<String>,
            series: Vec<Value>,
        }
        let mut studies: BTreeMap<String, StudyBucket> = BTreeMap::new();
        for volume in &scan.volumes {
            let study_uid = volume
                .study_uid
                .clone()
                .unwrap_or_else(|| "unknown".to_string());
            let bucket = studies.entry(study_uid).or_insert_with(|| StudyBucket {
                raw_study_uid: None,
                description: None,
                body_part: None,
                series: Vec::new(),
            });
            if bucket.raw_study_uid.is_none() {
                bucket.raw_study_uid = volume.study_uid.clone();
            }
            if bucket.description.is_none() {
                bucket.description = volume.study_description.clone();
            }
            if bucket.body_part.is_none() {
                bucket.body_part = volume.body_part.clone();
            }
            let directory = volume
                .source_directory
                .as_deref()
                .and_then(|path| self.directory_display_for_path(path));
            let emitted_uid = self.emit_uid(&volume.series_uid);
            let emitted_modality = self.emit_modality(&volume.modality);
            bucket.series.push(study_series_json(
                volume,
                args.detail,
                show_free_text,
                directory.as_deref(),
                &emitted_uid,
                &emitted_modality,
            ));
        }
        let total = studies.len();
        let start = args.offset.min(total);
        let end = start.saturating_add(args.limit).min(total);
        let mut study_entries = Vec::with_capacity(end.saturating_sub(start));
        for (study_uid, bucket) in studies.into_iter().skip(start).take(end - start) {
            let mut entry = Map::new();
            let emitted_study_uid = if let Some(raw) = &bucket.raw_study_uid {
                self.emit_uid(raw)
            } else {
                "unknown".to_string()
            };
            entry.insert("study_uid".to_string(), json!(emitted_study_uid));
            let _ = study_uid;
            if self.show_free_text
                && let Some(description) = &bucket.description
            {
                entry.insert("description".to_string(), json!(description));
                entry.insert("study_description".to_string(), json!(description));
            }
            if let Some(body_part) = &bucket.body_part
                && (self.show_free_text || is_allow_listed_body_part(body_part))
            {
                let value = if self.show_free_text {
                    body_part.clone()
                } else {
                    body_part.trim().to_ascii_uppercase()
                };
                entry.insert("body_part".to_string(), json!(value));
            }
            entry.insert("series".to_string(), Value::Array(bucket.series));
            study_entries.push(Value::Object(entry));
        }
        let has_more = end < total;
        let display_directory = self
            .directory_display_for_path(&dir)
            .unwrap_or_else(|| ".".to_string());
        let mut payload = json!({
            "directory": display_directory,
            "recursive": args.recursive,
            "studies": study_entries,
            "total": total,
            "offset": start,
            "limit": args.limit,
            "has_more": has_more,
            "next_offset": if has_more { Some(end) } else { None },
            "skipped_count": scan.skipped.len()
        });
        if args.detail {
            let mut values = Vec::with_capacity(scan.skipped.len());
            for entry in &scan.skipped {
                values.push(self.skipped_entry_json(entry));
            }
            payload["skipped"] = Value::Array(values);
        }
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }

    pub(super) fn tool_render_slice(&mut self, args: RenderArgs) -> Result<Value, ToolCallError> {
        let index = args.index.expect("slice parser requires index");
        let show_free_text = self.show_free_text;
        let cached = self
            .cached_volume(&args.directory, &args.series_uid)
            .map_err(ToolCallError::Operational)?;
        if cached.volume.color {
            let window = Window {
                center: 127.5,
                width: 255.0,
            };
            let window_info = super::WindowInfo {
                center: window.center,
                width: window.width,
                source: "color",
                name: None,
                modality: None,
                background_ignored: None,
                sample_count: None,
            };
            let color = cached.volume.color;
            let photometric = cached.volume.photometric_interpretation.clone();
            let has_geometry = cached.volume.has_geometry;
            let (image, metadata) = render_slice_capped_view(
                &cached.volume,
                args.plane,
                index,
                window,
                args.max_size,
                args.crop,
                args.zoom,
            )
            .map_err(|err| ToolCallError::Operational(err.to_string()))?;
            let warnings: Vec<String> = if show_free_text {
                cached.volume.warnings.clone()
            } else {
                cached
                    .volume
                    .warnings
                    .iter()
                    .map(|warning| safe_warning(warning))
                    .collect()
            };
            let mut metadata = render_metadata_json(
                args.plane,
                Some(index),
                &image,
                &metadata,
                &window_info,
                &warnings,
                args.detail,
                args.crop,
                Some(args.zoom),
            );
            metadata["color"] = json!(color);
            metadata["measurable"] = json!(!color);
            metadata["geometry_available"] = json!(has_geometry);
            if let Some(photometric) = photometric {
                metadata["photometric_interpretation"] = json!(photometric);
            }
            return tool_image_and_text(&image, &metadata).map_err(ToolCallError::Operational);
        }
        let (window, window_info) = resolve_view_window(
            cached,
            args.window,
            args.plane,
            Some(index),
            false,
            args.max_size,
            args.crop,
            args.zoom,
        )?;
        let (image, metadata) = render_slice_capped_view(
            &cached.volume,
            args.plane,
            index,
            window,
            args.max_size,
            args.crop,
            args.zoom,
        )
        .map_err(|err| ToolCallError::Operational(err.to_string()))?;
        let warnings: Vec<String> = if show_free_text {
            cached.volume.warnings.clone()
        } else {
            cached
                .volume
                .warnings
                .iter()
                .map(|warning| safe_warning(warning))
                .collect()
        };
        let metadata = render_metadata_json(
            args.plane,
            Some(index),
            &image,
            &metadata,
            &window_info,
            &warnings,
            args.detail,
            args.crop,
            Some(args.zoom),
        );
        tool_image_and_text(&image, &metadata).map_err(ToolCallError::Operational)
    }

    pub(super) fn tool_render_mip(&mut self, args: RenderArgs) -> Result<Value, ToolCallError> {
        let show_free_text = self.show_free_text;
        let cached = self
            .cached_volume(&args.directory, &args.series_uid)
            .map_err(ToolCallError::Operational)?;
        if cached.volume.color {
            return Err(ToolCallError::Operational(
                "MIP is not supported for color/colour images; MIP is a grayscale-only operation"
                    .to_string(),
            ));
        }
        let (window, window_info) = resolve_view_window(
            cached,
            args.window,
            args.plane,
            None,
            true,
            args.max_size,
            args.crop,
            args.zoom,
        )?;
        let (image, metadata) = render_mip_capped_view(
            &cached.volume,
            args.plane,
            window,
            args.max_size,
            args.crop,
            args.zoom,
        )
        .map_err(|err| ToolCallError::Operational(err.to_string()))?;
        let warnings: Vec<String> = if show_free_text {
            cached.volume.warnings.clone()
        } else {
            cached
                .volume
                .warnings
                .iter()
                .map(|warning| safe_warning(warning))
                .collect()
        };
        let metadata = render_metadata_json(
            args.plane,
            None,
            &image,
            &metadata,
            &window_info,
            &warnings,
            args.detail,
            args.crop,
            Some(args.zoom),
        );
        tool_image_and_text(&image, &metadata).map_err(ToolCallError::Operational)
    }

    pub(super) fn tool_probe(&mut self, args: ProbeArgs) -> Result<String, String> {
        let default_max_size = self.default_max_size;
        let show_free_text = self.show_free_text;
        let _ = args.detail;
        let cached = self.cached_volume(&args.directory, &args.series_uid)?;
        let (x, y, z) = match args.target {
            ProbeTarget::Voxel { x, y, z } => (x, y, z),
            ProbeTarget::Image {
                render,
                column,
                row,
            } => {
                let metadata = resolve_render_metadata(&cached.volume, &render, default_max_size)?;
                if column >= render.width || row >= render.height {
                    return Err(format!(
                        "image coordinate ({column},{row}) is out of range for rendered image {}x{}",
                        render.width, render.height
                    ));
                }
                let voxel = image_pixel_to_voxel_continuous(
                    &cached.volume,
                    &metadata,
                    column as f64,
                    row as f64,
                );
                (
                    nearest_voxel_index(voxel[0], cached.volume.cols, "x")?,
                    nearest_voxel_index(voxel[1], cached.volume.rows, "y")?,
                    nearest_voxel_index(voxel[2], cached.volume.slices, "z")?,
                )
            }
        };
        let result = cached
            .volume
            .probe(x, y, z)
            .map_err(|err| err.to_string())?;
        if let Some(channels) = result.channels {
            let mut payload = Map::new();
            let values = json!(channels);
            payload.insert("value".to_string(), values.clone());
            payload.insert("channels".to_string(), values.clone());
            payload.insert("channel_values".to_string(), values.clone());
            payload.insert("rgb".to_string(), values.clone());
            payload.insert("values".to_string(), values);
            payload.insert("color".to_string(), json!(true));
            if let Some(photometric) = &cached.volume.photometric_interpretation {
                payload.insert("photometric_interpretation".to_string(), json!(photometric));
            }
            payload.insert(
                "geometry_available".to_string(),
                json!(cached.volume.has_geometry),
            );
            if cached.volume.has_geometry {
                payload.insert("patient_mm".to_string(), json!(result.patient_mm));
            }
            payload.insert("voxel".to_string(), json!({"x": x, "y": y, "z": z}));
            payload.insert("voxel_xyz".to_string(), json!([x, y, z]));
            let warnings = output_warnings(&cached.volume.warnings, show_free_text);
            if !warnings.is_empty() {
                payload.insert("warnings".to_string(), json!(warnings));
            }
            return serde_json::to_string(&Value::Object(payload))
                .map_err(|err| format!("serialization failed: {err}"));
        }
        let mut payload =
            serde_json::to_value(result).map_err(|err| format!("serialization failed: {err}"))?;
        payload["voxel"] = json!({"x": x, "y": y, "z": z});
        payload["voxel_xyz"] = json!([x, y, z]);
        let warnings = output_warnings(&cached.volume.warnings, show_free_text);
        if !warnings.is_empty() {
            payload["warnings"] = json!(warnings);
        }
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }

    pub(super) fn tool_region_statistics(&mut self, args: RegionArgs) -> Result<String, String> {
        let default_max_size = self.default_max_size;
        let show_free_text = self.show_free_text;
        let cached = self.cached_volume(&args.directory, &args.series_uid)?;
        if cached.volume.color {
            return Err(
                "region_statistics is not supported for color/colour images; this is a grayscale-only operation"
                    .to_string(),
            );
        }
        let (slice, shape, mapped_voxel) = if let Some(render) = &args.image {
            let metadata = resolve_render_metadata(&cached.volume, render, default_max_size)?;
            let (slice, shape, voxel) =
                map_region_from_image(&cached.volume, render, &metadata, &args.shape)?;
            (slice, shape, Some(voxel))
        } else {
            (
                args.slice,
                args.shape.clone(),
                Some(region_shape_voxel_json(args.slice, &args.shape)),
            )
        };
        let mut payload = region_statistics_value(&cached.volume, slice, &shape)?;
        if let Some(voxel) = mapped_voxel {
            payload["voxel"] = voxel;
        }
        let warnings = output_warnings(&cached.volume.warnings, show_free_text);
        if !warnings.is_empty() {
            payload["warnings"] = json!(warnings);
        }
        let _ = args.detail;
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }

    pub(super) fn tool_volume_extrema(&mut self, args: ExtremaArgs) -> Result<String, String> {
        let show_free_text = self.show_free_text;
        let cached = self.cached_volume(&args.directory, &args.series_uid)?;
        if cached.volume.color {
            return Err(
                "volume_extrema is not supported for color/colour images; this is a grayscale-only operation"
                    .to_string(),
            );
        }
        let volume = &cached.volume;
        let (x0, y0, z0, x1, y1, z1) =
            args.bounds
                .unwrap_or((0, 0, 0, volume.cols, volume.rows, volume.slices));
        if x0 >= x1
            || y0 >= y1
            || z0 >= z1
            || x1 > volume.cols
            || y1 > volume.rows
            || z1 > volume.slices
        {
            return Err(format!(
                "box ({x0},{y0},{z0})..({x1},{y1},{z1}) is outside the volume or empty for cols={}, rows={}, slices={}",
                volume.cols, volume.rows, volume.slices
            ));
        }
        let mut min: Option<(f64, usize, usize, usize)> = None;
        let mut max: Option<(f64, usize, usize, usize)> = None;
        let mut count = 0usize;
        for z in z0..z1 {
            let slice = volume
                .data
                .get(z)
                .ok_or_else(|| "selected slice data is not loaded".to_string())?;
            for y in y0..y1 {
                for x in x0..x1 {
                    let raw = slice.raw_value(y * volume.cols + x).ok_or_else(|| {
                        "slice pixel data is shorter than declared dimensions".to_string()
                    })?;
                    let value = f64::from(raw) * slice.slope + slice.intercept;
                    if !value.is_finite() {
                        return Err(
                            "rescaled voxel value is not finite; check RescaleSlope/RescaleIntercept"
                                .to_string(),
                        );
                    }
                    let value = if value == 0.0 { 0.0 } else { value };
                    count += 1;
                    if min.is_none_or(|(current, _, _, _)| value < current) {
                        min = Some((value, x, y, z));
                    }
                    if max.is_none_or(|(current, _, _, _)| value > current) {
                        max = Some((value, x, y, z));
                    }
                }
            }
        }
        let (min_value, min_x, min_y, min_z) =
            min.ok_or_else(|| "box contains no voxels".to_string())?;
        let (max_value, max_x, max_y, max_z) =
            max.ok_or_else(|| "box contains no voxels".to_string())?;
        let mut payload = json!({
            "min": {
                "value": min_value,
                "voxel": {"x": min_x, "y": min_y, "z": min_z},
                "patient_mm": volume.patient_mm(min_x, min_y, min_z).map_err(|err| err.to_string())?
            },
            "max": {
                "value": max_value,
                "voxel": {"x": max_x, "y": max_y, "z": max_z},
                "patient_mm": volume.patient_mm(max_x, max_y, max_z).map_err(|err| err.to_string())?
            },
            "count": count,
            "box": {"x0": x0, "y0": y0, "z0": z0, "x1": x1, "y1": y1, "z1": z1}
        });
        let warnings = output_warnings(&cached.volume.warnings, show_free_text);
        if !warnings.is_empty() {
            payload["warnings"] = json!(warnings);
        }
        let _ = args.detail;
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }

    pub(super) fn tool_line_profile(&mut self, args: LineProfileArgs) -> Result<String, String> {
        let show_free_text = self.show_free_text;
        let cached = self.cached_volume(&args.directory, &args.series_uid)?;
        if cached.volume.color {
            return Err(
                "line_profile is not supported for color/colour images; this is a grayscale-only operation"
                    .to_string(),
            );
        }
        let volume = &cached.volume;
        let resolve_point = |spec: PointSpec| -> Result<([f64; 3], [f64; 3]), String> {
            match spec {
                PointSpec::Voxel(voxel) => {
                    validate_voxel_continuous_point(volume, voxel, "point")?;
                    let patient = voxel_continuous_to_patient_mm(volume, voxel);
                    validate_patient_slice_extent(volume, patient)?;
                    Ok((voxel, patient))
                }
                PointSpec::PatientMm(patient) => {
                    validate_patient_slice_extent(volume, patient)?;
                    let voxel = patient_to_voxel_continuous(volume, patient);
                    validate_voxel_continuous_point(volume, voxel, "point")?;
                    Ok((voxel, patient))
                }
            }
        };
        let (start_voxel, start_patient) = resolve_point(args.start)?;
        let (end_voxel, end_patient) = resolve_point(args.end)?;
        let delta = [
            end_patient[0] - start_patient[0],
            end_patient[1] - start_patient[1],
            end_patient[2] - start_patient[2],
        ];
        let length_mm = dot3(delta, delta).sqrt();
        if !length_mm.is_finite() {
            return Err("line profile length is not finite".to_string());
        }
        let min_spacing = volume
            .spacing_mm
            .iter()
            .copied()
            .filter(|value| value.is_finite() && *value > 0.0)
            .fold(f64::INFINITY, f64::min);
        let step = args.step_mm.unwrap_or(min_spacing);
        if !step.is_finite() || step <= 0.0 {
            return Err("line profile step must be positive and finite".to_string());
        }
        let intervals = match args.samples {
            Some(samples) => samples - 1,
            None if length_mm == 0.0 => 0,
            None => (length_mm / step).ceil().max(1.0) as usize,
        };
        if intervals > 100_000 {
            return Err(
                "line profile would need more than 100000 samples; increase step_mm or use samples"
                    .to_string(),
            );
        }
        let mut samples = Vec::with_capacity(intervals + 1);
        for index in 0..=intervals {
            let t = if intervals == 0 {
                0.0
            } else {
                index as f64 / intervals as f64
            };
            let patient = [
                start_patient[0] + delta[0] * t,
                start_patient[1] + delta[1] * t,
                start_patient[2] + delta[2] * t,
            ];
            validate_patient_slice_extent(volume, patient)?;
            let voxel_continuous = patient_to_voxel_continuous(volume, patient);
            validate_voxel_continuous_point(volume, voxel_continuous, "sample")?;
            let value = sample_rescaled_continuous(volume, voxel_continuous)?;
            samples.push(json!({
                "distance_mm": length_mm * t,
                "patient_mm": patient,
                "voxel": {
                    "x": voxel_continuous[0].round() as i64,
                    "y": voxel_continuous[1].round() as i64,
                    "z": voxel_continuous[2].round() as i64
                },
                "value": value
            }));
        }
        let rounded = |point: [f64; 3]| -> Value {
            json!({
                "x": point[0].round() as i64,
                "y": point[1].round() as i64,
                "z": point[2].round() as i64
            })
        };
        let mut payload = json!({
            "start": {
                "voxel": rounded(start_voxel),
                "patient_mm": start_patient
            },
            "end": {
                "voxel": rounded(end_voxel),
                "patient_mm": end_patient
            },
            "length_mm": length_mm,
            "step_mm": if intervals > 0 { length_mm / intervals as f64 } else { 0.0 },
            "samples": samples
        });
        let warnings = output_warnings(&cached.volume.warnings, show_free_text);
        if !warnings.is_empty() {
            payload["warnings"] = json!(warnings);
        }
        let _ = args.detail;
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }
}
