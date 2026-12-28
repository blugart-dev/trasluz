use serde_json::Value;

use super::cli::{dir_arg, trasluz, was_done};
use super::*;

pub const TAG_STUDY_UID: Tag = (0x0020, 0x000D);
pub const TAG_IMAGE_TYPE: Tag = (0x0008, 0x0008);
pub const TAG_PATIENT_NAME: Tag = (0x0010, 0x0010);
pub const TAG_PATIENT_ID: Tag = (0x0010, 0x0020);
pub const TAG_PATIENT_BIRTH_DATE: Tag = (0x0010, 0x0030);
pub const TAG_ACCESSION_NUMBER: Tag = (0x0008, 0x0050);
pub const TAG_SERIES_DESCRIPTION: Tag = (0x0008, 0x103E);
pub const TAG_STUDY_DESCRIPTION: Tag = (0x0008, 0x1030);
pub const TAG_REFERENCED_FILE_ID: Tag = (0x0004, 0x1500);
pub const TAG_DIRECTORY_RECORD_SEQUENCE: Tag = (0x0004, 0x1220);

pub fn add_text(spec: &mut ImageSpec, tag: Tag, vr: &str, text: &str) {
    spec.extra_elements
        .push(explicit_elem(tag, vr, text.as_bytes()));
}

pub fn tag_study_and_identity(
    spec: &mut ImageSpec,
    study_uid: &str,
    image_type: &str,
    patient_name: &str,
    patient_id: &str,
) {
    add_text(spec, TAG_STUDY_UID, "UI", study_uid);
    add_text(spec, TAG_IMAGE_TYPE, "CS", image_type);
    add_text(spec, TAG_PATIENT_NAME, "PN", patient_name);
    add_text(spec, TAG_PATIENT_ID, "LO", patient_id);
    add_text(spec, TAG_PATIENT_BIRTH_DATE, "DA", "19800101");
    add_text(spec, TAG_ACCESSION_NUMBER, "SH", "ACC-SECRET");
}

pub fn dicomdir_bytes(references: &[(&str, &str)]) -> Vec<u8> {
    let mut items = Vec::new();
    for (file_id, record_type) in references {
        let mut item = Vec::new();
        item.extend_from_slice(&explicit_elem((0x0004, 0x1400), "UL", &0u32.to_le_bytes()));
        item.extend_from_slice(&explicit_elem((0x0004, 0x1410), "US", &1u16.to_le_bytes()));
        item.extend_from_slice(&explicit_elem((0x0004, 0x1420), "UL", &0u32.to_le_bytes()));
        item.extend_from_slice(&explicit_elem(
            (0x0004, 0x1430),
            "CS",
            record_type.as_bytes(),
        ));
        item.extend_from_slice(&explicit_elem(
            TAG_REFERENCED_FILE_ID,
            "CS",
            file_id.as_bytes(),
        ));
        items.push(item_defined(&item));
    }
    let mut out = file_meta(TS_EXPLICIT_LE);
    out.extend_from_slice(&explicit_elem(
        (0x0008, 0x0016),
        "UI",
        b"1.2.840.10008.1.3.10",
    ));
    out.extend_from_slice(&explicit_elem((0x0004, 0x1130), "CS", b"TEST"));
    out.extend_from_slice(&sequence_explicit(
        TAG_DIRECTORY_RECORD_SEQUENCE,
        &items,
        false,
    ));
    out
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

/// Raw DEFLATE using stored blocks only, sufficient to exercise the inflater
/// without pulling in a compression crate.
pub fn deflate_stored(data: &[u8]) -> Vec<u8> {
    let chunks: Vec<&[u8]> = if data.is_empty() {
        vec![&[][..]]
    } else {
        data.chunks(65_535).collect()
    };
    let mut out = Vec::new();
    for (index, chunk) in chunks.iter().enumerate() {
        let final_block = index + 1 == chunks.len();
        out.push(u8::from(final_block));
        let len = chunk.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out
}

pub enum ZipMethod {
    Stored,
    Deflate,
    Raw(u16),
}

pub fn zip_bytes(entries: &[(&str, &[u8], ZipMethod)]) -> Vec<u8> {
    let entries: Vec<PackedEntry> = entries
        .iter()
        .map(|(name, data, method)| {
            let (method, payload) = match method {
                ZipMethod::Stored => (0, data.to_vec()),
                ZipMethod::Deflate => (8, deflate_stored(data)),
                ZipMethod::Raw(code) => (*code, data.to_vec()),
            };
            PackedEntry {
                name: name.to_string(),
                method,
                payload,
                crc: crc32(data),
                len: data.len(),
            }
        })
        .collect();
    zip_packed(&entries)
}

/// What is in a ZIP about one file, already compressed.
pub struct PackedEntry {
    pub name: String,
    pub method: u16,
    pub payload: Vec<u8>,
    pub crc: u32,
    pub len: usize,
}

pub fn zip_packed(entries: &[PackedEntry]) -> Vec<u8> {
    zip_of(entries, false)
}

/// With every size and place in 64 bits, as large ones have to be.
pub fn zip_wide(entries: &[PackedEntry]) -> Vec<u8> {
    zip_of(entries, true)
}

fn zip_of(entries: &[PackedEntry], wide: bool) -> Vec<u8> {
    let mut local = Vec::new();
    let mut central = Vec::new();
    for entry in entries {
        let mut common = Vec::new();
        common.extend_from_slice(&20u16.to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());
        common.extend_from_slice(&entry.method.to_le_bytes());
        common.extend_from_slice(&[0; 4]);
        common.extend_from_slice(&entry.crc.to_le_bytes());
        common.extend_from_slice(&(entry.payload.len() as u32).to_le_bytes());
        common.extend_from_slice(&(entry.len as u32).to_le_bytes());
        common.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());

        let start = central.len();
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&common);
        central.extend_from_slice(&[0; 10]);
        central.extend_from_slice(&(local.len() as u32).to_le_bytes());
        central.extend_from_slice(entry.name.as_bytes());
        if wide {
            let header = &mut central[start..];
            header[20..28].fill(0xFF);
            header[30..32].copy_from_slice(&28u16.to_le_bytes());
            header[42..46].fill(0xFF);
            central.extend_from_slice(&[1, 0, 24, 0]);
            for value in [entry.len, entry.payload.len(), local.len()] {
                central.extend_from_slice(&(value as u64).to_le_bytes());
            }
        }

        local.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        local.extend_from_slice(&common);
        local.extend_from_slice(entry.name.as_bytes());
        local.extend_from_slice(&entry.payload);
    }
    let central_offset = local.len() as u32;
    let central_size = central.len() as u32;
    local.extend_from_slice(&central);
    if wide {
        let record = local.len() as u64;
        local.extend_from_slice(&0x0606_4b50u32.to_le_bytes());
        local.extend_from_slice(&44u64.to_le_bytes());
        local.extend_from_slice(&[45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let count = entries.len() as u64;
        for value in [count, count, central_size.into(), central_offset.into()] {
            local.extend_from_slice(&value.to_le_bytes());
        }
        local.extend_from_slice(&0x0706_4b50u32.to_le_bytes());
        local.extend_from_slice(&[0; 4]);
        local.extend_from_slice(&record.to_le_bytes());
        local.extend_from_slice(&1u32.to_le_bytes());
    }
    local.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    local.extend_from_slice(&[0; 4]);
    local.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    local.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    local.extend_from_slice(&central_size.to_le_bytes());
    local.extend_from_slice(&central_offset.to_le_bytes());
    local.extend_from_slice(&0u16.to_le_bytes());
    local
}

/// The report of `trasluz doctor`, with more arguments.
pub fn doctor_with(path: &Path, extra: &[&str]) -> Value {
    let report = path.with_extension("report.html");
    let mut args = vec!["doctor".to_string(), dir_arg(path)];
    args.extend(extra.iter().map(|arg| arg.to_string()));
    args.extend(["--out".to_string(), dir_arg(&report)]);
    let output = trasluz(&args);
    let _ = std::fs::remove_file(&report);
    assert!(
        was_done(&output),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).expect("doctor JSON");
    let expected = match json["verdict_code"].as_str().unwrap() {
        "ok" | "notice" if json["summary"]["series_without_volume_count"] != 0 => 6,
        "ok" | "notice" => 0,
        "problem" => 2,
        "unusable" => 3,
        "unchecked" => 4,
        _ => 5,
    };
    assert_eq!(output.status.code(), Some(expected));
    json
}

pub fn doctor(path: &Path) -> Value {
    doctor_with(path, &[])
}

/// `severity code` of every problem in the report, wherever it is.
pub fn problems(json: &Value) -> Vec<String> {
    let mut found = Vec::new();
    let mut add = |list: &Value| {
        for issue in list.as_array().into_iter().flatten() {
            found.push(format!(
                "{} {}",
                issue["severity"].as_str().unwrap_or("?"),
                issue["code"].as_str().unwrap_or("?")
            ));
        }
    };
    add(&json["media"]["problems"]);
    add(&json["issues"]);
    for study in json["studies"].as_array().into_iter().flatten() {
        add(&study["issues"]);
        for series in study["series"].as_array().into_iter().flatten() {
            add(&series["issues"]);
        }
    }
    found.sort();
    found
}

pub fn asks_for_another_copy(json: &Value) -> bool {
    json["request_text"] != ""
}

#[track_caller]
pub fn assert_healthy(json: &Value) {
    assert_eq!(json["verdict_code"], "ok", "{}", json["verdict"]);
    assert_eq!(problems(json), Vec::<String>::new());
    assert!(!asks_for_another_copy(json));
}

#[track_caller]
pub fn assert_defect(json: &Value, code: &str) {
    let found = problems(json);
    assert!(
        found.contains(&format!("defect {code}")),
        "expected {code}: {found:?}, {}",
        json["verdict"]
    );
    assert!(asks_for_another_copy(json), "{}", json["verdict"]);
}
