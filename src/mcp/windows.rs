use serde_json::{Map, Value, json};

use crate::render::{CropRect, Plane, Window, view_display_values};

use super::{AutoWindow, CachedVolume, ToolCallError, WindowChoice, WindowInfo, find_preset};

pub(super) fn window_json(info: &WindowInfo) -> Value {
    let mut map = Map::new();
    map.insert("center".to_string(), json!(info.center));
    map.insert("width".to_string(), json!(info.width));
    map.insert("source".to_string(), json!(info.source));
    if let Some(name) = info.name {
        map.insert("name".to_string(), json!(name));
        map.insert("preset".to_string(), json!(name));
    }
    if let Some(modality) = &info.modality {
        map.insert("modality".to_string(), json!(modality));
    }
    if let Some(count) = info.background_ignored {
        map.insert("background_ignored".to_string(), json!(count));
    }
    if let Some(count) = info.sample_count {
        map.insert("sample_count".to_string(), json!(count));
    }
    Value::Object(map)
}

pub(super) fn quantile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.len() == 1 {
        return sorted[0];
    }
    let position = fraction * (sorted.len() - 1) as f64;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    let lower_value = sorted[lower];
    if lower == upper {
        lower_value
    } else {
        lower_value + (sorted[upper] - lower_value) * (position - lower as f64)
    }
}

pub(super) fn compute_auto_window_from_values(
    values: &[f64],
    modality: &str,
) -> Result<(Window, WindowInfo), String> {
    let mut clean: Vec<f64> = values
        .iter()
        .copied()
        .filter(|value| value.is_finite())
        .collect();
    if clean.is_empty() {
        return Err("cannot compute automatic window: no finite displayed values".to_string());
    }
    clean.sort_by(f64::total_cmp);
    let total = clean.len();
    // Background in projected slices (zero-filled outside the body or a
    // constant low-signal value) dominates the naive percentiles. Find the
    // largest repeated value in the lowest quartile and ignore it when it is
    // a clear background cluster (or an exact zero background).
    let low_quartile = clean[total / 4];
    let mut background: Option<(f64, usize)> = None;
    let mut index = 0usize;
    while index < total {
        let value = clean[index];
        let tolerance = 1e-12 * value.abs().max(1.0);
        let mut end = index + 1;
        while end < total && (clean[end] - value).abs() <= tolerance {
            end += 1;
        }
        let count = end - index;
        if value <= low_quartile
            && (value == 0.0 || count >= 2)
            && background.is_none_or(|(_, best)| count > best)
        {
            background = Some((value, count));
        }
        index = end;
    }
    let mut ignored = 0usize;
    let filtered: Vec<f64> = match background {
        Some((bg, count)) if bg == 0.0 || count >= 2 => {
            ignored = count;
            let tolerance = 1e-12 * bg.abs().max(1.0);
            clean
                .iter()
                .copied()
                .filter(|value| (*value - bg).abs() > tolerance)
                .collect()
        }
        _ => clean.clone(),
    };
    let data = if filtered.is_empty() {
        &clean
    } else {
        &filtered
    };
    let low = quantile(data, 0.02);
    let high = quantile(data, 0.98);
    let center = (low + high) * 0.5;
    let mut width = high - low;
    if !center.is_finite() || !width.is_finite() || width < 0.0 {
        return Err("cannot compute automatic window: non-finite percentiles".to_string());
    }
    if width == 0.0 {
        width = 1.0;
    }
    Ok((
        Window { center, width },
        WindowInfo {
            center,
            width,
            source: "auto",
            name: Some("auto"),
            modality: Some(modality.to_string()),
            background_ignored: Some(ignored),
            sample_count: Some(total),
        },
    ))
}

impl CachedVolume {
    pub(super) fn is_ct(&self) -> bool {
        self.display_modality.trim().eq_ignore_ascii_case("CT")
    }

    pub(super) fn resolve_fixed_window(
        &self,
        choice: WindowChoice,
    ) -> Result<Option<(Window, WindowInfo)>, String> {
        match choice {
            WindowChoice::Explicit(window) => Ok(Some((
                window,
                WindowInfo {
                    center: window.center,
                    width: window.width,
                    source: "explicit",
                    name: None,
                    modality: None,
                    background_ignored: None,
                    sample_count: None,
                },
            ))),
            WindowChoice::Preset(preset) => {
                if !self.is_ct() {
                    return Err(format!(
                        "window preset '{}' is a CT Hounsfield preset and cannot be used for non-CT modality '{}'; omit 'window' for an automatic window or supply an explicit 'C,W' window",
                        preset.name, self.display_modality
                    ));
                }
                Ok(Some((
                    Window {
                        center: preset.center,
                        width: preset.width,
                    },
                    WindowInfo {
                        center: preset.center,
                        width: preset.width,
                        source: "preset",
                        name: Some(preset.name),
                        modality: None,
                        background_ignored: None,
                        sample_count: None,
                    },
                )))
            }
            WindowChoice::ModalityDefault => {
                if self.is_ct() {
                    let preset = find_preset("soft-tissue").expect("soft-tissue preset exists");
                    Ok(Some((
                        Window {
                            center: preset.center,
                            width: preset.width,
                        },
                        WindowInfo {
                            center: preset.center,
                            width: preset.width,
                            source: "modality_default",
                            name: Some(preset.name),
                            modality: Some(self.display_modality.clone()),
                            background_ignored: None,
                            sample_count: None,
                        },
                    )))
                } else {
                    Ok(None)
                }
            }
        }
    }
}

pub(super) fn auto_window_key(
    plane: Plane,
    index: Option<usize>,
    is_mip: bool,
    max_size: usize,
    crop: Option<CropRect>,
    zoom: f64,
) -> String {
    format!(
        "{}:{:?}:{}:{}:{:?}:{:016x}",
        plane.as_str(),
        index,
        is_mip,
        max_size,
        crop.map(|rect| (rect.x, rect.y, rect.width, rect.height)),
        zoom.to_bits()
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_view_window(
    cached: &mut CachedVolume,
    choice: WindowChoice,
    plane: Plane,
    index: Option<usize>,
    is_mip: bool,
    max_size: usize,
    crop: Option<CropRect>,
    zoom: f64,
) -> Result<(Window, WindowInfo), ToolCallError> {
    if cached.volume.color {
        return Err(ToolCallError::Operational(
            "window/level is not applicable to color/colour images".to_string(),
        ));
    }
    let fixed = cached
        .resolve_fixed_window(choice)
        .map_err(ToolCallError::InvalidParams)?;
    if let Some(window) = fixed {
        return Ok(window);
    }
    let key = auto_window_key(plane, index, is_mip, max_size, crop, zoom);
    if let Some(auto) = cached.auto_windows.get(&key) {
        return Ok((auto.window, auto.info.clone()));
    }
    let values = view_display_values(&cached.volume, plane, index, is_mip, max_size, crop, zoom)
        .map_err(|err| ToolCallError::Operational(err.to_string()))?;
    let (window, info) = compute_auto_window_from_values(&values, &cached.display_modality)
        .map_err(ToolCallError::Operational)?;
    cached.auto_windows.insert(
        key,
        AutoWindow {
            window,
            info: info.clone(),
        },
    );
    Ok((window, info))
}
