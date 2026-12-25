//! ZIP reading for the study check. Only the directory is kept in memory;
//! entries are read from the file one at a time.

use std::fs::File;
use std::io;
use std::path::Path;

use crate::dicom::{inflate_raw, inflate_raw_prefix};
use crate::error::Error;

use super::problem::InputProblem;

const MAX_ZIP_ENTRIES: u64 = 200_000;
const MAX_DIRECTORY_BYTES: u64 = 256 * 1024 * 1024;
/// A ZIP may always expand to this much; beyond it, only up to
/// `MAX_TOTAL_RATIO` times its own size. Real studies compress 2 to 4 times,
/// so this bounds the work a hostile file can ask for without refusing a DVD.
const MIN_TOTAL_UNCOMPRESSED: u64 = 2 * 1024 * 1024 * 1024;
const MAX_TOTAL_RATIO: u64 = 20;
pub(crate) const MAX_DICOM_FILE_BYTES: usize = 512 * 1024 * 1024;

const LOCAL_HEADER: u32 = 0x0403_4b50;
const CENTRAL_HEADER: u32 = 0x0201_4b50;
const END_RECORD: u32 = 0x0605_4b50;
const END_RECORD_64: u32 = 0x0606_4b50;
const END_LOCATOR_64: u32 = 0x0706_4b50;

#[derive(Debug, Clone)]
pub(crate) struct ZipEntry {
    pub(crate) name: String,
    pub(crate) method: u16,
    pub(crate) crc32: u32,
    pub(crate) compressed_size: u64,
    pub(crate) uncompressed_size: u64,
    pub(crate) data_offset: u64,
    pub(crate) problem: Option<ZipEntryProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ZipEntryProblem {
    UnsafePath,
    Encrypted,
    UnsupportedMethod(String),
    TooLarge,
    Corrupt,
}

/// Why one entry could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadError {
    TooLarge,
    Io,
    Unsupported,
    Damaged,
}

/// Positioned reads, usable from several threads at once.
#[derive(Debug)]
pub(crate) enum Bytes {
    File(File, u64),
    Memory(Vec<u8>),
}

impl Bytes {
    fn len(&self) -> u64 {
        match self {
            Self::File(_, len) => *len,
            Self::Memory(data) => data.len() as u64,
        }
    }

    fn read_some(file: &File, buffer: &mut [u8], offset: u64) -> io::Result<usize> {
        #[cfg(windows)]
        {
            std::os::windows::fs::FileExt::seek_read(file, buffer, offset)
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::FileExt::read_at(file, buffer, offset)
        }
    }

    /// Exactly `len` bytes from `offset`, or an error.
    fn read(&self, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        let end = offset
            .checked_add(len as u64)
            .filter(|end| *end <= self.len())
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        match self {
            Self::Memory(data) => Ok(data[offset as usize..end as usize].to_vec()),
            Self::File(file, _) => {
                let mut out = vec![0u8; len];
                let mut done = 0usize;
                while done < len {
                    match Self::read_some(file, &mut out[done..], offset + done as u64) {
                        Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                        Ok(count) => done += count,
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                        Err(error) => return Err(error),
                    }
                }
                Ok(out)
            }
        }
    }
}

#[derive(Debug)]
pub(crate) struct ZipSource {
    bytes: Bytes,
    pub(crate) entries: Vec<ZipEntry>,
    /// The archive's own entry count disagrees with its directory.
    pub(crate) count_mismatch: bool,
}

fn u16_at(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*data.get(offset..)?.first_chunk::<2>()?))
}

fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*data.get(offset..)?.first_chunk::<4>()?))
}

fn u64_at(data: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*data.get(offset..)?.first_chunk::<8>()?))
}

const fn crc_tables() -> [[u32; 256]; 8] {
    let mut tables = [[0u32; 256]; 8];
    let mut index = 0;
    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            value = (value >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(value & 1));
            bit += 1;
        }
        tables[0][index] = value;
        index += 1;
    }
    let mut table = 1;
    while table < 8 {
        let mut index = 0;
        while index < 256 {
            let previous = tables[table - 1][index];
            tables[table][index] = (previous >> 8) ^ tables[0][(previous & 0xFF) as usize];
            index += 1;
        }
        table += 1;
    }
    tables
}

static CRC_TABLES: [[u32; 256]; 8] = crc_tables();

fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    let (chunks, rest) = data.as_chunks::<8>();
    for chunk in chunks {
        let mixed = u64::from_le_bytes(*chunk) ^ u64::from(crc);
        crc = 0;
        for (position, byte) in mixed.to_le_bytes().into_iter().enumerate() {
            crc ^= CRC_TABLES[7 - position][usize::from(byte)];
        }
    }
    for &byte in rest {
        crc = (crc >> 8) ^ CRC_TABLES[0][((crc ^ u32::from(byte)) & 0xFF) as usize];
    }
    !crc
}

fn method_name(method: u16) -> String {
    match method {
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

fn is_unsafe_entry_name(name: &str) -> bool {
    let normalized = name.replace('\\', "/");
    name.is_empty()
        || name.contains('\0')
        || normalized.starts_with('/')
        || normalized.as_bytes().get(1) == Some(&b':')
        || normalized.split('/').any(|part| part == "..")
}

struct Directory {
    offset: u64,
    size: u64,
    entries: u64,
    /// The count field is 16 bits wide and wraps in large archives.
    wrapped: bool,
}

fn find_directory(bytes: &Bytes) -> Result<Directory, Error> {
    let io_problem = |error: io::Error| Error::Input(InputProblem::from_io(&error));
    let len = bytes.len();
    let head = bytes.read(0, len.min(4) as usize).map_err(io_problem)?;
    let missing = if head.starts_with(b"PK") {
        InputProblem::ZipIncomplete
    } else {
        InputProblem::NotReallyZip
    };
    if len < 22 {
        return Err(Error::Input(missing));
    }
    let tail_len = len.min(22 + 65_535);
    let tail_start = len - tail_len;
    let tail = bytes
        .read(tail_start, tail_len as usize)
        .map_err(io_problem)?;
    let end = (0..=tail.len() - 22)
        .rev()
        .find(|&offset| {
            u32_at(&tail, offset) == Some(END_RECORD)
                && offset + 22 + usize::from(u16_at(&tail, offset + 20).unwrap_or(u16::MAX))
                    <= tail.len()
        })
        .ok_or(Error::Input(missing))?;
    let damaged = || Error::Input(InputProblem::ZipDamaged);
    let field16 = |offset: usize| u16_at(&tail, end + offset).ok_or_else(damaged);
    let field32 = |offset: usize| u32_at(&tail, end + offset).ok_or_else(damaged);
    let mut directory = Directory {
        offset: u64::from(field32(16)?),
        size: u64::from(field32(12)?),
        entries: u64::from(field16(10)?),
        wrapped: true,
    };
    let mut parts = [field16(4)?, field16(6)?].map(u32::from);
    let mut directory_limit = tail_start + end as u64;
    if let Some(locator) = end.checked_sub(20)
        && u32_at(&tail, locator) == Some(END_LOCATOR_64)
    {
        let record_offset = u64_at(&tail, locator + 8).ok_or_else(damaged)?;
        let record = bytes.read(record_offset, 56).map_err(|_| damaged())?;
        if u32_at(&record, 0) != Some(END_RECORD_64) {
            return Err(damaged());
        }
        let field64 = |offset: usize| u64_at(&record, offset).ok_or_else(damaged);
        directory = Directory {
            offset: field64(48)?,
            size: field64(40)?,
            entries: field64(32)?,
            wrapped: false,
        };
        parts = [16, 20].map(|offset| u32_at(&record, offset).unwrap_or(1));
        directory_limit = record_offset;
    }
    if parts != [0, 0] {
        return Err(Error::Input(InputProblem::ZipMultiPart));
    }
    if directory.entries > MAX_ZIP_ENTRIES || directory.size > MAX_DIRECTORY_BYTES {
        return Err(Error::Input(InputProblem::ZipTooBig));
    }
    if directory
        .offset
        .checked_add(directory.size)
        .is_none_or(|directory_end| directory_end > directory_limit)
    {
        return Err(damaged());
    }
    Ok(directory)
}

/// ZIP64 sizes and offset, present only for the fields that do not fit.
fn wide_fields(extra: &[u8], fields: &mut [u64; 3]) {
    let mut pos = 0usize;
    while let (Some(id), Some(len)) = (u16_at(extra, pos), u16_at(extra, pos + 2)) {
        let start = pos + 4;
        if id == 1 {
            let mut at = start;
            for field in fields.iter_mut() {
                if *field == u64::from(u32::MAX)
                    && let Some(value) = u64_at(extra, at)
                {
                    *field = value;
                    at += 8;
                }
            }
            return;
        }
        pos = start + usize::from(len);
    }
}

pub(crate) fn open_zip_bytes(bytes: Bytes) -> Result<ZipSource, Error> {
    let damaged = || Error::Input(InputProblem::ZipDamaged);
    let directory = find_directory(&bytes)?;
    let records = bytes
        .read(directory.offset, directory.size as usize)
        .map_err(|error| Error::Input(InputProblem::from_io(&error)))?;
    let limit = MIN_TOTAL_UNCOMPRESSED.max(bytes.len().saturating_mul(MAX_TOTAL_RATIO));
    let mut entries = Vec::new();
    let mut seen = 0u64;
    let mut total = 0u64;
    let mut pos = 0usize;
    // Walk the whole directory, not just the number of entries it claims:
    // the count may be wrong and files must never be skipped silently.
    while u32_at(&records, pos) == Some(CENTRAL_HEADER) {
        let header = records.get(pos..pos + 46).ok_or_else(damaged)?;
        let short = |offset: usize| u16_at(header, offset).unwrap_or(0);
        let long = |offset: usize| u32_at(header, offset).unwrap_or(0);
        let name_end = pos + 46 + usize::from(short(28));
        let extra_end = name_end + usize::from(short(30));
        let raw_name = records.get(pos + 46..name_end).ok_or_else(damaged)?;
        let extra = records.get(name_end..extra_end).ok_or_else(damaged)?;
        pos = extra_end + usize::from(short(32));
        if pos > records.len() {
            return Err(damaged());
        }
        seen += 1;
        if seen > MAX_ZIP_ENTRIES {
            return Err(Error::Input(InputProblem::ZipTooBig));
        }
        let name = String::from_utf8_lossy(raw_name).replace('\\', "/");
        if name.ends_with('/') {
            continue;
        }
        let mut wide = [long(24), long(20), long(42)].map(u64::from);
        wide_fields(extra, &mut wide);
        let [uncompressed_size, compressed_size, local_offset] = wide;
        let method = short(10);
        let mut problem = if is_unsafe_entry_name(&name) {
            Some(ZipEntryProblem::UnsafePath)
        } else if short(8) & 1 != 0 {
            Some(ZipEntryProblem::Encrypted)
        } else if method != 0 && method != 8 {
            Some(ZipEntryProblem::UnsupportedMethod(method_name(method)))
        } else if uncompressed_size > MAX_DICOM_FILE_BYTES as u64 {
            Some(ZipEntryProblem::TooLarge)
        } else {
            None
        };
        let mut data_offset = 0;
        if problem.is_none() {
            total = total.saturating_add(uncompressed_size);
            if total > limit {
                return Err(Error::Input(InputProblem::ZipTooBig));
            }
            match local_data_offset(&bytes, local_offset, raw_name.len(), compressed_size) {
                Some(offset) => data_offset = offset,
                None => problem = Some(ZipEntryProblem::Corrupt),
            }
        }
        entries.push(ZipEntry {
            name,
            method,
            crc32: long(16),
            compressed_size,
            uncompressed_size,
            data_offset,
            problem,
        });
    }
    let claimed = if directory.wrapped {
        seen & 0xFFFF
    } else {
        seen
    };
    if seen == 0 && directory.entries > 0 {
        return Err(damaged());
    }
    Ok(ZipSource {
        count_mismatch: claimed != directory.entries || pos != records.len(),
        bytes,
        entries,
    })
}

fn local_data_offset(
    bytes: &Bytes,
    local_offset: u64,
    name_len: usize,
    compressed_size: u64,
) -> Option<u64> {
    let header = bytes.read(local_offset, 30).ok()?;
    if u32_at(&header, 0)? != LOCAL_HEADER || usize::from(u16_at(&header, 26)?) != name_len {
        return None;
    }
    let offset = local_offset + 30 + name_len as u64 + u64::from(u16_at(&header, 28)?);
    (offset.checked_add(compressed_size)? <= bytes.len()).then_some(offset)
}

pub(crate) fn open_zip_file(path: &Path) -> Result<ZipSource, Error> {
    let problem = |error: io::Error| Error::Input(InputProblem::from_io(&error));
    let file = File::open(path).map_err(problem)?;
    let len = file.metadata().map_err(problem)?.len();
    open_zip_bytes(Bytes::File(file, len))
}

impl ZipSource {
    fn read_raw(&self, entry: &ZipEntry, len: u64) -> Result<Vec<u8>, ReadError> {
        self.bytes
            .read(entry.data_offset, len as usize)
            .map_err(|_| ReadError::Io)
    }

    pub(crate) fn read_prefix(&self, entry: &ZipEntry, want: usize) -> Result<Vec<u8>, ReadError> {
        if entry.problem.is_some() {
            return Err(ReadError::Unsupported);
        }
        let want = want.min(entry.uncompressed_size as usize);
        if entry.method == 0 {
            return self.read_raw(entry, entry.compressed_size.min(want as u64));
        }
        // Enough for a dynamic block header plus `want` incompressible bytes.
        let guess = (want as u64 + 4096).min(entry.compressed_size);
        if let Ok(prefix) = inflate_raw_prefix(&self.read_raw(entry, guess)?, want)
            && prefix.len() == want
        {
            return Ok(prefix);
        }
        let mut all = self.read_full(entry, MAX_DICOM_FILE_BYTES)?;
        all.truncate(want);
        Ok(all)
    }

    pub(crate) fn read_full(&self, entry: &ZipEntry, limit: usize) -> Result<Vec<u8>, ReadError> {
        if entry.problem.is_some() {
            return Err(ReadError::Unsupported);
        }
        if entry.uncompressed_size > limit as u64 {
            return Err(ReadError::TooLarge);
        }
        // A larger compressed size than this is not possible for valid data.
        if entry.compressed_size > entry.uncompressed_size.saturating_add(1 << 20) * 2 {
            return Err(ReadError::Damaged);
        }
        let stored = self.read_raw(entry, entry.compressed_size)?;
        let data = if entry.method == 0 {
            stored
        } else {
            inflate_raw(&stored, entry.uncompressed_size as usize)
                .map_err(|_| ReadError::Damaged)?
        };
        if data.len() as u64 != entry.uncompressed_size || crc32(&data) != entry.crc32 {
            return Err(ReadError::Damaged);
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_the_published_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        assert_eq!(
            crc32(b"The quick brown fox jumps over the lazy dog"),
            0x414F_A339
        );
    }
}
