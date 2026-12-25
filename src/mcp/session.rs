use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use crate::volume::{
    Volume, load_selected_series_metadata, load_selected_series_metadata_private, safe_skip_reason,
    series_uid_appears_in_other_directory,
};

use super::presentation::{MODALITY_TOKEN_POOL, is_valid_dicom_uid, is_valid_modality_code};
use super::{CachedVolume, McpServer, PARTIAL_FOLDER_WARNING, SERVER_SALT_COUNTER};

pub(super) fn is_link_like(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    let reparse_point = {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    };
    #[cfg(not(windows))]
    let reparse_point = false;
    metadata.file_type().is_symlink() || reparse_point
}

pub(super) fn bytes_to_mib(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

pub(super) fn volume_memory_bytes(volume: &Volume) -> Result<usize, String> {
    let slice_samples = volume
        .rows
        .checked_mul(volume.cols)
        .ok_or_else(|| "volume dimensions overflow while estimating memory".to_string())?;
    let samples = slice_samples
        .checked_mul(volume.slices)
        .ok_or_else(|| "volume sample count overflow while estimating memory".to_string())?;
    if volume.color {
        samples
            .checked_mul(3)
            .and_then(|values| values.checked_mul(std::mem::size_of::<u16>()))
            .ok_or_else(|| "volume memory estimate overflow".to_string())
    } else {
        samples
            .checked_mul(std::mem::size_of::<i32>())
            .ok_or_else(|| "volume memory estimate overflow".to_string())
    }
}

pub(super) fn directory_fingerprint(dir: &Path) -> Result<u64, String> {
    let entries =
        fs::read_dir(dir).map_err(|err| format!("failed to revalidate directory: {err}"))?;
    let mut records: Vec<(String, u8, u64, i64, u32)> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| format!("failed to revalidate directory: {err}"))?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(|err| {
            format!(
                "failed to revalidate directory entry '{}': {err}",
                entry.file_name().to_string_lossy()
            )
        })?;
        let kind = if metadata.file_type().is_symlink() {
            3
        } else if metadata.is_file() {
            1
        } else if metadata.is_dir() {
            2
        } else {
            4
        };
        let (seconds, nanos) = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| (duration.as_secs() as i64, duration.subsec_nanos()))
            .unwrap_or((0, 0));
        records.push((
            entry.file_name().to_string_lossy().into_owned(),
            kind,
            metadata.len(),
            seconds,
            nanos,
        ));
    }
    records.sort();
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut feed = |bytes: &[u8]| {
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for (name, kind, length, seconds, nanos) in records {
        feed(name.as_bytes());
        feed(&[0]);
        feed(&[kind]);
        feed(&length.to_le_bytes());
        feed(&seconds.to_le_bytes());
        feed(&nanos.to_le_bytes());
    }
    Ok(hash)
}

pub(super) fn mix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

pub(super) fn salted_hash(salt: u64, domain: &[u8], text: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in salt
        .to_le_bytes()
        .iter()
        .chain(domain.iter())
        .chain(text.iter())
    {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    mix64(hash)
}

pub(super) fn generate_salt() -> u64 {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let pid = u64::from(std::process::id());
    let counter = SERVER_SALT_COUNTER.fetch_add(1, Ordering::Relaxed);
    let local = 0u8;
    let address = (&local as *const u8) as usize as u64;
    mix64(time ^ pid.rotate_left(17) ^ counter.rotate_left(33) ^ address)
}

pub(super) fn directory_id_from_relative(salt: u64, relative: &str) -> String {
    let key = if relative == "." { "" } else { relative };
    format!(
        "dir-{:016x}",
        salted_hash(salt, b"directory:", key.as_bytes())
    )
}

pub(super) fn is_directory_id(text: &str) -> bool {
    text.strip_prefix("dir-").is_some_and(|rest| {
        rest.len() == 16 && rest.chars().all(|character| character.is_ascii_hexdigit())
    })
}

impl McpServer {
    pub(super) fn relative_to_root(&self, path: &Path) -> Option<String> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let relative = canonical.strip_prefix(&self.root).ok()?;
        let parts: Vec<String> = relative
            .components()
            .filter_map(|component| match component {
                Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        if parts.is_empty() {
            Some(".".to_string())
        } else {
            Some(parts.join("/"))
        }
    }

    pub(super) fn register_directory_path(&mut self, path: &Path) -> Option<String> {
        let relative = self.relative_to_root(path)?;
        let id = directory_id_from_relative(self.salt, &relative);
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.directory_ids.insert(id.clone(), canonical.clone());
        Some(id)
    }

    pub(super) fn directory_display_for_path(&mut self, path: &Path) -> Option<String> {
        if self.show_free_text {
            self.relative_to_root(path)
        } else {
            self.register_directory_path(path)
        }
    }

    pub(super) fn find_directory_by_id(&mut self, id: &str) -> Option<PathBuf> {
        let mut stack = vec![self.root.clone()];
        let mut found = None;
        while let Some(current) = stack.pop() {
            if self
                .relative_to_root(&current)
                .is_some_and(|relative| directory_id_from_relative(self.salt, &relative) == id)
            {
                let canonical = fs::canonicalize(&current).unwrap_or(current);
                found = Some(canonical);
                break;
            }
            let Ok(entries) = fs::read_dir(&current) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(metadata) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if !is_link_like(&metadata) && metadata.is_dir() {
                    stack.push(path);
                }
            }
        }
        if let Some(path) = &found {
            self.directory_ids.insert(id.to_string(), path.clone());
        }
        found
    }

    pub(super) fn verify_directory_path(&mut self, path: &Path) -> Result<PathBuf, String> {
        let root_metadata = fs::symlink_metadata(&self.root)
            .map_err(|_| "directory does not exist or is not accessible".to_string())?;
        if is_link_like(&root_metadata) || !root_metadata.is_dir() {
            return Err("server root is not an accessible directory".to_string());
        }
        let relative = path
            .strip_prefix(&self.root)
            .map_err(|_| "resolved directory is outside the server root".to_string())?;
        let mut current = self.root.clone();
        for component in relative.components() {
            match component {
                Component::CurDir => {}
                Component::Normal(part) => {
                    current.push(part);
                    let metadata = fs::symlink_metadata(&current)
                        .map_err(|_| "directory does not exist or is not accessible".to_string())?;
                    if is_link_like(&metadata) {
                        return Err(
                            "directory traverses a symbolic link or reparse point; links are not allowed"
                                .to_string(),
                        );
                    }
                    if !metadata.is_dir() {
                        return Err("path is not a directory or does not exist".to_string());
                    }
                }
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err("resolved directory is outside the server root".to_string());
                }
            }
        }
        let canonical =
            fs::canonicalize(&current).map_err(|_| "directory is not accessible".to_string())?;
        if !canonical.starts_with(&self.root) {
            return Err("resolved directory is outside the server root".to_string());
        }
        self.register_directory_path(&canonical);
        Ok(canonical)
    }

    pub(super) fn resolve_directory(&mut self, requested: &str) -> Result<PathBuf, String> {
        if requested.contains('\0') {
            return Err("directory path contains a NUL byte".to_string());
        }
        if let Some(path) = self.directory_ids.get(requested).cloned() {
            return match self.verify_directory_path(&path) {
                Ok(path) => Ok(path),
                Err(err) => {
                    self.directory_ids.remove(requested);
                    Err(err)
                }
            };
        }
        if is_directory_id(requested) {
            return self
                .find_directory_by_id(requested)
                .ok_or_else(|| "directory id was not found or is not accessible".to_string());
        }
        let mut parts = Vec::new();
        for component in Path::new(requested).components() {
            match component {
                Component::CurDir => {}
                Component::Normal(part) => parts.push(part.to_os_string()),
                Component::ParentDir => {
                    return Err(
                        "directory must stay under the server root: '..' traversal is not allowed"
                            .to_string(),
                    );
                }
                Component::RootDir | Component::Prefix(_) => {
                    return Err(
                        "absolute paths are not allowed; use an opaque directory id or a path relative to the server root"
                            .to_string(),
                    );
                }
            }
        }
        let mut current = self.root.clone();
        for part in parts {
            current.push(part);
            let metadata = fs::symlink_metadata(&current)
                .map_err(|_| "directory does not exist or is not accessible".to_string())?;
            if is_link_like(&metadata) {
                return Err(
                    "directory traverses a symbolic link or reparse point; links are not allowed"
                        .to_string(),
                );
            }
            if !metadata.is_dir() {
                return Err("path is not a directory or does not exist".to_string());
            }
        }
        let metadata = fs::symlink_metadata(&current)
            .map_err(|_| "directory does not exist or is not accessible".to_string())?;
        if is_link_like(&metadata) {
            return Err(
                "directory is a symbolic link or reparse point; links are not allowed".to_string(),
            );
        }
        if !metadata.is_dir() {
            return Err("path is not a directory".to_string());
        }
        let canonical =
            fs::canonicalize(&current).map_err(|_| "directory is not accessible".to_string())?;
        if !canonical.starts_with(&self.root) {
            return Err("resolved directory is outside the server root".to_string());
        }
        self.register_directory_path(&canonical);
        Ok(canonical)
    }

    pub(super) fn resolve_input_path(&mut self, requested: &str) -> Result<PathBuf, String> {
        if requested.contains('\0') {
            return Err("path contains a NUL byte".to_string());
        }
        if let Some(path) = self.directory_ids.get(requested).cloned() {
            return match self.verify_directory_path(&path) {
                Ok(path) => Ok(path),
                Err(err) => {
                    self.directory_ids.remove(requested);
                    Err(err)
                }
            };
        }
        if is_directory_id(requested) {
            return self
                .find_directory_by_id(requested)
                .ok_or_else(|| "directory id was not found or is not accessible".to_string());
        }
        let mut parts = Vec::new();
        for component in Path::new(requested).components() {
            match component {
                Component::CurDir => {}
                Component::Normal(part) => parts.push(part.to_os_string()),
                Component::ParentDir => {
                    return Err(
                        "path must stay under the server root: '..' traversal is not allowed"
                            .to_string(),
                    );
                }
                Component::RootDir | Component::Prefix(_) => {
                    return Err(
                        "absolute paths are not allowed; use an opaque directory id or a path relative to the server root"
                            .to_string(),
                    );
                }
            }
        }
        let mut current = self.root.clone();
        for (index, part) in parts.iter().enumerate() {
            current.push(part);
            let metadata = fs::symlink_metadata(&current)
                .map_err(|_| "path does not exist or is not accessible".to_string())?;
            if is_link_like(&metadata) {
                return Err(
                    "path traverses a symbolic link or reparse point; links are not allowed"
                        .to_string(),
                );
            }
            let is_last = index + 1 == parts.len();
            if is_last {
                if metadata.is_file() {
                    let is_zip = current
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
                    if !is_zip {
                        return Err("path is not a directory or .zip file".to_string());
                    }
                } else if !metadata.is_dir() {
                    return Err("path is not a directory or .zip file".to_string());
                }
            } else if !metadata.is_dir() {
                return Err("path does not exist or is not accessible".to_string());
            }
        }
        let metadata = fs::symlink_metadata(&current)
            .map_err(|_| "path does not exist or is not accessible".to_string())?;
        if is_link_like(&metadata) {
            return Err("path is a symbolic link or reparse point".to_string());
        }
        if parts.is_empty() && !metadata.is_dir() {
            return Err("path is not a directory or .zip file".to_string());
        }
        let canonical =
            fs::canonicalize(&current).map_err(|_| "path is not accessible".to_string())?;
        if !canonical.starts_with(&self.root) {
            return Err("resolved path is outside the server root".to_string());
        }
        if canonical.is_dir() {
            self.register_directory_path(&canonical);
        }
        Ok(canonical)
    }

    pub(super) fn resolve_series_uid(&self, requested: &str) -> String {
        self.token_to_uid
            .get(requested)
            .cloned()
            .unwrap_or_else(|| requested.to_string())
    }

    pub(super) fn emit_uid(&mut self, raw: &str) -> String {
        if self.show_free_text || is_valid_dicom_uid(raw) {
            return raw.to_string();
        }
        if let Some(token) = self.uid_to_token.get(raw) {
            return token.clone();
        }
        let mut hash = salted_hash(self.salt, b"uid:", raw.as_bytes());
        let mut token = format!("2.25.{hash}");
        while self.token_to_uid.contains_key(&token) {
            hash = hash.wrapping_add(1);
            token = format!("2.25.{hash}");
        }
        self.uid_to_token.insert(raw.to_string(), token.clone());
        self.token_to_uid.insert(token.clone(), raw.to_string());
        token
    }

    pub(super) fn emit_modality(&mut self, raw: &str) -> String {
        if self.show_free_text || is_valid_modality_code(raw) {
            return raw.to_string();
        }
        if let Some(token) = self.modality_to_token.get(raw) {
            return token.clone();
        }
        let start = (salted_hash(self.salt, b"modality:", raw.as_bytes()) as usize)
            % MODALITY_TOKEN_POOL.len();
        let mut token = MODALITY_TOKEN_POOL[start];
        for offset in 0..MODALITY_TOKEN_POOL.len() {
            let candidate = MODALITY_TOKEN_POOL[(start + offset) % MODALITY_TOKEN_POOL.len()];
            if self.modality_token_owner.contains_key(candidate) {
                continue;
            }
            token = candidate;
            break;
        }
        self.modality_token_owner
            .entry(token.to_string())
            .or_insert_with(|| raw.to_string());
        self.modality_to_token
            .insert(raw.to_string(), token.to_string());
        token.to_string()
    }

    pub(super) fn ensure_split_folder_warning(&self, volume: &mut Volume) {
        let Some(source_directory) = volume.source_directory.as_deref() else {
            return;
        };
        if series_uid_appears_in_other_directory(&self.root, source_directory, &volume.series_uid)
            && !volume
                .warnings
                .iter()
                .any(|warning| warning == PARTIAL_FOLDER_WARNING)
        {
            volume.warnings.push(PARTIAL_FOLDER_WARNING.to_string());
        }
    }

    pub(super) fn skipped_entry_json(&mut self, entry: &crate::volume::SkippedEntry) -> Value {
        let mut map = Map::new();
        let show_free_text = self.show_free_text;
        if show_free_text {
            if let Some(file) = &entry.file {
                map.insert("file".to_string(), json!(file));
            }
            if let Some(uid) = &entry.uid {
                map.insert("uid".to_string(), json!(uid));
            }
            map.insert("reason".to_string(), json!(entry.reason));
        } else {
            if let Some(uid) = entry.uid.clone() {
                let emitted = self.emit_uid(&uid);
                map.insert("uid".to_string(), json!(emitted));
            }
            map.insert("reason".to_string(), json!(safe_skip_reason(&entry.reason)));
        }
        Value::Object(map)
    }

    pub(super) fn cached_volume(
        &mut self,
        directory: &str,
        series_uid: &str,
    ) -> Result<&mut CachedVolume, String> {
        let dir = self.resolve_directory(directory)?;
        let fingerprint = directory_fingerprint(&dir).map_err(|err| {
            if self.show_free_text {
                err
            } else {
                "failed to revalidate directory".to_string()
            }
        })?;
        let raw_series_uid = self.resolve_series_uid(series_uid);
        let key = (dir.clone(), raw_series_uid.clone());
        let hit = self
            .cache
            .get(&key)
            .is_some_and(|existing| existing.fingerprint == fingerprint);
        if hit {
            self.use_counter = self.use_counter.wrapping_add(1);
            let counter = self.use_counter;
            let existing = self
                .cache
                .get_mut(&key)
                .ok_or_else(|| "internal cache error".to_string())?;
            existing.last_used = counter;
            return Ok(existing);
        }
        if let Some(removed) = self.cache.remove(&key) {
            self.cache_bytes = self.cache_bytes.saturating_sub(removed.bytes);
        }
        {
            let show_free_text = self.show_free_text;
            let reported_uid = if show_free_text {
                series_uid.to_string()
            } else {
                self.emit_uid(&raw_series_uid)
            };
            let loaded = if self.show_free_text {
                load_selected_series_metadata(&dir, &raw_series_uid).map_err(|err| err.to_string())
            } else {
                load_selected_series_metadata_private(&dir, &raw_series_uid, &reported_uid)
                    .map_err(|err| err.to_string())
            };
            let mut selected = loaded?;
            self.ensure_split_folder_warning(&mut selected.volume);
            let display_modality = if show_free_text {
                selected.volume.modality.clone()
            } else {
                self.emit_modality(&selected.volume.modality)
            };
            let estimated_bytes = volume_memory_bytes(&selected.volume)?;
            if estimated_bytes > self.max_volume_bytes {
                return Err(format!(
                    "volume memory budget exceeded: {:.2} MiB ({estimated_bytes} bytes) for {}x{}x{} exceeds per-volume limit {:.2} MiB",
                    bytes_to_mib(estimated_bytes),
                    selected.volume.cols,
                    selected.volume.rows,
                    selected.volume.slices,
                    bytes_to_mib(self.max_volume_bytes)
                ));
            }
            if estimated_bytes > self.max_cache_bytes {
                return Err(format!(
                    "volume cache memory budget exceeded: requested {:.2} MiB exceeds total cache limit {:.2} MiB",
                    bytes_to_mib(estimated_bytes),
                    bytes_to_mib(self.max_cache_bytes)
                ));
            }
            while self.cache_bytes.saturating_add(estimated_bytes) > self.max_cache_bytes {
                let Some(victim_key) = self
                    .cache
                    .iter()
                    .min_by_key(|(_, cached)| cached.last_used)
                    .map(|(key, _)| key.clone())
                else {
                    break;
                };
                if let Some(victim) = self.cache.remove(&victim_key) {
                    self.cache_bytes = self.cache_bytes.saturating_sub(victim.bytes);
                }
            }
            let projected = self.cache_bytes.saturating_add(estimated_bytes);
            if projected > self.max_cache_bytes {
                return Err(format!(
                    "volume cache memory budget exceeded: cached {:.2} MiB + requested {:.2} MiB exceeds total cache limit {:.2} MiB",
                    bytes_to_mib(self.cache_bytes),
                    bytes_to_mib(estimated_bytes),
                    bytes_to_mib(self.max_cache_bytes)
                ));
            }
            let all_slices: Vec<usize> = (0..selected.volume.slices).collect();
            if let Err(err) = selected.load_native_slices(&all_slices) {
                return Err(if self.show_free_text {
                    err.to_string()
                } else {
                    format!(
                        "failed to load selected series: {}",
                        safe_skip_reason(&err.to_string())
                    )
                });
            }
            self.use_counter = self.use_counter.wrapping_add(1);
            let last_used = self.use_counter;
            self.cache.insert(
                key.clone(),
                CachedVolume {
                    volume: selected.volume,
                    display_modality,
                    auto_windows: HashMap::new(),
                    fingerprint,
                    bytes: estimated_bytes,
                    last_used,
                },
            );
            self.cache_bytes = projected;
        }
        self.cache
            .get_mut(&key)
            .ok_or_else(|| "internal cache error".to_string())
    }
}
