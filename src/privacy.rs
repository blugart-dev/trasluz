//! What may be shown of what the files say. The check, `tags` and the MCP server
//! ask here, so that they do not cover different things.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::hash::{fnv1a64, mix64};

/// Another one each time, so that a covered text cannot be guessed from its
/// digest nor followed from one run to the next.
pub(crate) fn fresh_salt() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let pid = u64::from(std::process::id());
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    let local = 0u8;
    let address = (&local as *const u8) as usize as u64;
    mix64(time ^ pid.rotate_left(17) ^ counter.rotate_left(33) ^ address)
}

pub(crate) fn salted_hash(salt: u64, domain: &[u8], text: &[u8]) -> u64 {
    mix64(fnv1a64(salt.to_le_bytes().iter().chain(domain).chain(text)))
}

pub(crate) fn is_valid_uid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && !value.starts_with('.')
        && !value.ends_with('.')
        && value
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
}

/// A warning of a series, without what may be of a file: some end with the text that
/// was not understood.
pub(crate) fn safe_warning(warning: &str) -> String {
    match warning.starts_with("ignoring malformed optional ") {
        true => warning.split(": ").next().unwrap_or_default().to_string(),
        false => warning.to_string(),
    }
}

/// A part of the body that the standard names. Anything else may have been typed
/// by hand, and may say whose it is.
pub(crate) fn is_known_body_part(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_uppercase().as_str(),
        "ABDOMEN"
            | "ABDOMENPELVIS"
            | "ADRENAL"
            | "ANKLE"
            | "AORTA"
            | "ARM"
            | "AXILLA"
            | "BLADDER"
            | "BRAIN"
            | "BREAST"
            | "CALF"
            | "CAROTID"
            | "CHEST"
            | "CLAVICLE"
            | "COCHLEA"
            | "COLON"
            | "CORNEA"
            | "CSPINE"
            | "ELBOW"
            | "EXTREMITY"
            | "EYE"
            | "FACE"
            | "FEMUR"
            | "FINGER"
            | "FOOT"
            | "FOREARM"
            | "GALLBLADDER"
            | "HAND"
            | "HEAD"
            | "HEADNECK"
            | "HEART"
            | "HIP"
            | "ILIAC"
            | "JAW"
            | "KNEE"
            | "KIDNEY"
            | "LARYNX"
            | "LEG"
            | "LIVER"
            | "LSPINE"
            | "LUNG"
            | "MANDIBLE"
            | "MASTOID"
            | "MAXILLA"
            | "NECK"
            | "NOSE"
            | "ORBIT"
            | "OVARY"
            | "PANCREAS"
            | "PAROTID"
            | "PELVIS"
            | "PENIS"
            | "PITUITARY"
            | "PROSTATE"
            | "RADIUS"
            | "RECTUM"
            | "RIB"
            | "SACRUM"
            | "SCAPULA"
            | "SHOULDER"
            | "SKULL"
            | "SPINE"
            | "SPINE LUMBAR"
            | "SPINE THORACIC"
            | "SPLEEN"
            | "STERNUM"
            | "THIGH"
            | "THORAX"
            | "THYROID"
            | "TIBIA"
            | "TOE"
            | "TSPINE"
            | "ULNA"
            | "URETER"
            | "URETHRA"
            | "UTERUS"
            | "VAGINA"
            | "WHOLEBODY"
            | "WRIST"
    )
}

#[derive(Debug, Clone)]
pub(crate) struct Privacy {
    pub(crate) show_free_text: bool,
    pub(crate) show_uids: bool,
    salt: u64,
}

impl Privacy {
    pub(crate) fn new(show_free_text: bool, show_uids: bool, salt: u64) -> Self {
        Self {
            show_free_text,
            show_uids,
            salt,
        }
    }

    pub(crate) fn uid(&self, raw: &str) -> String {
        if self.show_free_text || self.show_uids && is_valid_uid(raw) {
            return raw.to_string();
        }
        format!(
            "2.25.{}",
            salted_hash(self.salt, b"doctor-uid:", raw.as_bytes())
        )
    }

    pub(crate) fn body_part(&self, raw: Option<&str>) -> Option<String> {
        let raw = raw?;
        if self.show_free_text {
            return Some(raw.to_string());
        }
        is_known_body_part(raw).then(|| raw.trim().to_ascii_uppercase())
    }

    pub(crate) fn free_text(&self, raw: Option<&str>) -> Option<String> {
        if self.show_free_text {
            raw.filter(|value| !value.is_empty()).map(ToOwned::to_owned)
        } else {
            None
        }
    }

    pub(crate) fn file(&self, raw: &str) -> Option<String> {
        self.show_free_text.then(|| raw.to_string())
    }
}
