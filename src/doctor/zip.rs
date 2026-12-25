use std::fs;
use std::path::Path;

use crate::dicom::{inflate_raw_with_progress, lock_inflate};
use crate::error::Error;

pub(crate) const MAX_ZIP_ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 20_000;
const MAX_ZIP_TOTAL_UNCOMPRESSED: u64 = 2 * 1024 * 1024 * 1024;
pub(crate) const MAX_DICOM_FILE_BYTES: usize = 512 * 1024 * 1024;
const PREFIX_STOP: &str = "\0voxel-zip-prefix-stop";

#[derive(Debug, Clone)]
pub(crate) struct ZipEntry {
    pub(crate) name: String,
    pub(crate) method: u16,
    pub(crate) crc32: u32,
    pub(crate) compressed_size: usize,
    pub(crate) uncompressed_size: usize,
    pub(crate) data_offset: usize,
    pub(crate) problem: Option<ZipEntryProblem>,
}

#[derive(Debug, Clone)]
pub(crate) enum ZipEntryProblem {
    UnsafePath,
    Encrypted,
    UnsupportedMethod(String),
    TooLarge,
    Corrupt,
    Unsupported(String),
}

#[derive(Debug)]
pub(crate) struct ZipSource {
    pub(crate) archive: Vec<u8>,
    pub(crate) entries: Vec<ZipEntry>,
}

pub(crate) fn read_archive(path: &Path) -> Result<Vec<u8>, Error> {
    let metadata = fs::metadata(path).map_err(|err| Error::Io(err).with_path(path))?;
    if metadata.len() > MAX_ZIP_ARCHIVE_BYTES {
        return Err(Error::Unsupported(format!(
            "ZIP archive is too large ({} bytes; maximum supported size is {} bytes)",
            metadata.len(),
            MAX_ZIP_ARCHIVE_BYTES
        )));
    }
    fs::read(path).map_err(|err| Error::Io(err).with_path(path))
}

fn u16_at(data: &[u8], offset: usize) -> Option<u16> {
    let bytes = data.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    let bytes = data.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

pub(crate) fn method_name(method: u16) -> String {
    match method {
        0 => "stored (no compression)".to_string(),
        8 => "DEFLATE".to_string(),
        1 => "Shrink".to_string(),
        6 => "Implode".to_string(),
        9 => "Deflate64".to_string(),
        12 => "BZIP2".to_string(),
        14 => "LZMA".to_string(),
        93 => "Zstandard".to_string(),
        95 => "XZ".to_string(),
        98 => "PPMd".to_string(),
        other => format!("ZIP method {other}"),
    }
}

pub(crate) fn is_unsafe_entry_name(name: &str) -> bool {
    if name.is_empty() || name.contains('\0') {
        return true;
    }
    if name.starts_with('/') || name.starts_with('\\') {
        return true;
    }
    let normalized = name.replace('\\', "/");
    if normalized.as_bytes().get(1) == Some(&b':') {
        return true;
    }
    normalized
        .split('/')
        .any(|part| part == ".." || part.starts_with("\\\\"))
}

fn find_eocd(data: &[u8]) -> Result<usize, Error> {
    if data.len() < 22 {
        return Err(Error::Parse(
            "ZIP archive is truncated (missing EOCD)".to_string(),
        ));
    }
    let start = data.len().saturating_sub(22 + 65_535);
    let mut found = None;
    for offset in (start..=data.len() - 22).rev() {
        if u32_at(data, offset) == Some(0x0605_4b50) {
            let comment_len = usize::from(u16_at(data, offset + 20).unwrap_or(u16::MAX));
            if offset + 22 + comment_len == data.len() {
                found = Some(offset);
                break;
            }
        }
    }
    found.ok_or_else(|| {
        Error::Parse("ZIP archive has no valid end-of-central-directory record".to_string())
    })
}

fn parse_local_data_offset(
    data: &[u8],
    local_offset: usize,
    name_bytes_len: usize,
) -> Option<usize> {
    if u32_at(data, local_offset)? != 0x0403_4b50 {
        return None;
    }
    let local_name_len = usize::from(u16_at(data, local_offset + 26)?);
    let local_extra_len = usize::from(u16_at(data, local_offset + 28)?);
    if local_name_len != name_bytes_len {
        return None;
    }
    local_offset
        .checked_add(30)
        .and_then(|value| value.checked_add(local_name_len))
        .and_then(|value| value.checked_add(local_extra_len))
}

pub(crate) fn parse_zip(archive: Vec<u8>) -> Result<ZipSource, Error> {
    let eocd = find_eocd(&archive)?;
    let disk = u16_at(&archive, eocd + 4).unwrap_or(1);
    let cd_disk = u16_at(&archive, eocd + 6).unwrap_or(1);
    let entries_disk = u16_at(&archive, eocd + 8).unwrap_or(0xFFFF);
    let entries_total = u16_at(&archive, eocd + 10).unwrap_or(0xFFFF);
    let cd_size = u32_at(&archive, eocd + 12).unwrap_or(u32::MAX);
    let cd_offset = u32_at(&archive, eocd + 16).unwrap_or(u32::MAX);
    if disk != 0 || cd_disk != 0 || entries_disk != entries_total {
        return Err(Error::Unsupported(
            "multi-disk ZIP archives are not supported".to_string(),
        ));
    }
    if entries_total == 0xFFFF || cd_size == u32::MAX || cd_offset == u32::MAX {
        return Err(Error::Unsupported(
            "ZIP64 archives are not supported".to_string(),
        ));
    }
    if usize::from(entries_total) > MAX_ZIP_ENTRIES {
        return Err(Error::Unsupported(format!(
            "ZIP archive has too many entries ({}; maximum {})",
            entries_total, MAX_ZIP_ENTRIES
        )));
    }
    let cd_start = cd_offset as usize;
    let cd_end = cd_start
        .checked_add(cd_size as usize)
        .ok_or_else(|| Error::Parse("ZIP central directory size overflow".to_string()))?;
    if cd_end > archive.len() || cd_end > eocd {
        return Err(Error::Parse(
            "ZIP central directory is outside the archive".to_string(),
        ));
    }
    let mut entries = Vec::with_capacity(usize::from(entries_total));
    let mut pos = cd_start;
    let mut total_uncompressed: u64 = 0;
    for _ in 0..entries_total {
        if pos + 46 > cd_end || u32_at(&archive, pos) != Some(0x0201_4b50) {
            return Err(Error::Parse(
                "ZIP central directory entry is truncated or malformed".to_string(),
            ));
        }
        let flags = u16_at(&archive, pos + 8).unwrap_or(0);
        let method = u16_at(&archive, pos + 10).unwrap_or(u16::MAX);
        let crc = u32_at(&archive, pos + 16).unwrap_or(0);
        let compressed_size = u32_at(&archive, pos + 20).unwrap_or(u32::MAX);
        let uncompressed_size = u32_at(&archive, pos + 24).unwrap_or(u32::MAX);
        let name_len = usize::from(u16_at(&archive, pos + 28).unwrap_or(0));
        let extra_len = usize::from(u16_at(&archive, pos + 30).unwrap_or(0));
        let comment_len = usize::from(u16_at(&archive, pos + 32).unwrap_or(0));
        let disk_start = u16_at(&archive, pos + 34).unwrap_or(0);
        let local_offset = u32_at(&archive, pos + 42).unwrap_or(u32::MAX);
        let name_start = pos + 46;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or_else(|| Error::Parse("ZIP entry name length overflow".to_string()))?;
        let next = name_end
            .checked_add(extra_len)
            .and_then(|value| value.checked_add(comment_len))
            .ok_or_else(|| Error::Parse("ZIP entry metadata length overflow".to_string()))?;
        if next > cd_end {
            return Err(Error::Parse(
                "ZIP central directory entry exceeds central directory bounds".to_string(),
            ));
        }
        let raw_name = &archive[name_start..name_end];
        let name = String::from_utf8_lossy(raw_name).into_owned();
        let is_directory = name.ends_with('/') || name.ends_with('\\');
        let normalized_name = name.replace('\\', "/");
        let name_bytes_len = raw_name.len();
        pos = next;
        if is_directory {
            continue;
        }
        let mut problem = None;
        if disk_start != 0 || local_offset == u32::MAX {
            problem = Some(ZipEntryProblem::Unsupported(
                "multi-disk or ZIP64 entry".to_string(),
            ));
        } else if is_unsafe_entry_name(&name) {
            problem = Some(ZipEntryProblem::UnsafePath);
        } else if flags & 1 != 0 {
            problem = Some(ZipEntryProblem::Encrypted);
        } else if method != 0 && method != 8 {
            problem = Some(ZipEntryProblem::UnsupportedMethod(method_name(method)));
        } else if compressed_size == u32::MAX
            || uncompressed_size == u32::MAX
            || compressed_size as usize > archive.len()
        {
            problem = Some(ZipEntryProblem::Unsupported("ZIP64 entry".to_string()));
        } else if uncompressed_size as usize > MAX_DICOM_FILE_BYTES {
            problem = Some(ZipEntryProblem::TooLarge);
        }
        total_uncompressed = total_uncompressed.saturating_add(u64::from(uncompressed_size));
        if total_uncompressed > MAX_ZIP_TOTAL_UNCOMPRESSED {
            return Err(Error::Unsupported(format!(
                "ZIP archive declares too much uncompressed data (limit {} bytes)",
                MAX_ZIP_TOTAL_UNCOMPRESSED
            )));
        }
        let data_offset = if problem.is_some() {
            0
        } else {
            let offset = usize::try_from(local_offset)
                .ok()
                .and_then(|value| parse_local_data_offset(&archive, value, name_bytes_len));
            match offset {
                Some(offset)
                    if offset
                        .checked_add(compressed_size as usize)
                        .is_some_and(|end| end <= archive.len()) =>
                {
                    offset
                }
                _ => {
                    problem = Some(ZipEntryProblem::Corrupt);
                    0
                }
            }
        };
        entries.push(ZipEntry {
            name: normalized_name,
            method,
            crc32: crc,
            compressed_size: compressed_size as usize,
            uncompressed_size: uncompressed_size as usize,
            data_offset,
            problem,
        });
    }
    Ok(ZipSource { archive, entries })
}

fn entry_payload_slice<'a>(archive: &'a [u8], entry: &ZipEntry) -> Result<&'a [u8], Error> {
    let end = entry
        .data_offset
        .checked_add(entry.compressed_size)
        .ok_or_else(|| Error::Parse("ZIP entry range overflow".to_string()))?;
    archive
        .get(entry.data_offset..end)
        .ok_or_else(|| Error::Parse("ZIP entry data is outside the archive".to_string()))
}

fn inflate_entry(entry: &ZipEntry, compressed: &[u8], limit: usize) -> Result<Vec<u8>, Error> {
    let max_output = if entry.uncompressed_size == 0 {
        1
    } else {
        entry.uncompressed_size.min(limit)
    };
    let _lease = lock_inflate();
    let output = inflate_raw_with_progress(compressed, max_output, &mut |_| Ok(()))?;
    if output.len() != entry.uncompressed_size {
        return Err(Error::Parse(format!(
            "ZIP entry inflated to {} bytes, expected {} bytes",
            output.len(),
            entry.uncompressed_size
        )));
    }
    if crc32(&output) != entry.crc32 {
        return Err(Error::Parse(
            "ZIP entry checksum mismatch (corrupt compressed data)".to_string(),
        ));
    }
    Ok(output)
}

pub(crate) fn read_entry_prefix(
    archive: &[u8],
    entry: &ZipEntry,
    want: usize,
) -> Result<Vec<u8>, Error> {
    if let Some(problem) = &entry.problem {
        return Err(Error::Unsupported(format!(
            "ZIP entry is not readable: {problem:?}"
        )));
    }
    let payload = entry_payload_slice(archive, entry)?;
    if entry.method == 0 {
        let take = want.min(entry.uncompressed_size).min(payload.len());
        return Ok(payload[..take].to_vec());
    }
    if entry.uncompressed_size <= want {
        return read_entry_full(archive, entry, MAX_DICOM_FILE_BYTES);
    }
    let _lease = lock_inflate();
    let mut captured = Vec::new();
    let result = inflate_raw_with_progress(
        payload,
        entry.uncompressed_size.min(MAX_DICOM_FILE_BYTES),
        &mut |output| {
            let take = output.len().min(want);
            captured = output[..take].to_vec();
            if output.len() >= want {
                Err(Error::Parse(PREFIX_STOP.to_string()))
            } else {
                Ok(())
            }
        },
    );
    if captured.len() >= want {
        return Ok(captured);
    }
    match result {
        Ok(_) if captured.len() == entry.uncompressed_size => Ok(captured),
        Ok(_) => Ok(captured),
        Err(Error::Parse(message)) if message == PREFIX_STOP => Ok(captured),
        Err(err) => Err(err),
    }
}

pub(crate) fn read_entry_full(
    archive: &[u8],
    entry: &ZipEntry,
    limit: usize,
) -> Result<Vec<u8>, Error> {
    if let Some(problem) = &entry.problem {
        return Err(Error::Unsupported(format!(
            "ZIP entry is not readable: {problem:?}"
        )));
    }
    if entry.uncompressed_size > limit {
        return Err(Error::Unsupported(format!(
            "ZIP entry expands to {} bytes, exceeding the limit of {limit} bytes",
            entry.uncompressed_size
        )));
    }
    let payload = entry_payload_slice(archive, entry)?;
    if entry.method == 0 {
        if payload.len() != entry.uncompressed_size {
            return Err(Error::Parse(
                "stored ZIP entry size does not match its header".to_string(),
            ));
        }
        if crc32(payload) != entry.crc32 {
            return Err(Error::Parse(
                "ZIP entry checksum mismatch (corrupt stored data)".to_string(),
            ));
        }
        return Ok(payload.to_vec());
    }
    inflate_entry(entry, payload, limit)
}
