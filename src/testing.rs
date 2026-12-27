//! A small study for the tests that look inside the program. Those of `tests` have more.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A folder that is there as long as this is.
pub(crate) struct Folder(PathBuf);

impl Folder {
    pub(crate) fn new() -> Self {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let made = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("trasluz-inside-{}-{made}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a folder for the test");
        Self(path)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    pub(crate) fn write(&self, name: &str, bytes: &[u8]) {
        std::fs::write(self.0.join(name), bytes).expect("a file for the test");
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A slice of 8 by 8 with its place: somebody's `name`, and values from `first` on.
pub(crate) fn slice(series: &str, at: usize, name: &str, first: u16) -> Vec<u8> {
    let mut out = vec![0; 128];
    out.extend(b"DICM");
    let mut put = |group: u16, element: u16, vr: &str, value: &[u8]| {
        let mut value = value.to_vec();
        if value.len() % 2 == 1 {
            value.push(if vr == "UI" { 0 } else { b' ' });
        }
        out.extend(group.to_le_bytes());
        out.extend(element.to_le_bytes());
        out.extend(vr.as_bytes());
        match vr {
            "OW" | "OB" => {
                out.extend([0, 0]);
                out.extend((value.len() as u32).to_le_bytes());
            }
            _ => out.extend((value.len() as u16).to_le_bytes()),
        }
        out.extend(value);
    };
    put(0x0002, 0x0010, "UI", b"1.2.840.10008.1.2.1");
    put(0x0008, 0x0060, "CS", b"CT");
    put(0x0010, 0x0010, "PN", name.as_bytes());
    put(0x0010, 0x0020, "LO", name.as_bytes());
    put(0x0020, 0x000D, "UI", b"1.2.3");
    put(0x0020, 0x000E, "UI", series.as_bytes());
    put(0x0020, 0x0013, "IS", (at + 1).to_string().as_bytes());
    put(0x0020, 0x0032, "DS", format!("0\\0\\{at}").as_bytes());
    put(0x0020, 0x0037, "DS", b"1\\0\\0\\0\\1\\0");
    put(0x0028, 0x0002, "US", &1_u16.to_le_bytes());
    put(0x0028, 0x0004, "CS", b"MONOCHROME2");
    put(0x0028, 0x0010, "US", &8_u16.to_le_bytes());
    put(0x0028, 0x0011, "US", &8_u16.to_le_bytes());
    put(0x0028, 0x0030, "DS", b"1\\1");
    put(0x0028, 0x0100, "US", &16_u16.to_le_bytes());
    put(0x0028, 0x0101, "US", &16_u16.to_le_bytes());
    put(0x0028, 0x0102, "US", &15_u16.to_le_bytes());
    put(0x0028, 0x0103, "US", &0_u16.to_le_bytes());
    let pixels = (0..64).flat_map(|pixel| (first + pixel * 7).to_le_bytes());
    put(0x7FE0, 0x0010, "OW", &pixels.collect::<Vec<u8>>());
    out
}
