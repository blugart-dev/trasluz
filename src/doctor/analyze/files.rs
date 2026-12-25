//! What the files that are not readable DICOM images are: normal company of
//! a study (viewer, manual, licence) or images that were destroyed.

use std::collections::BTreeSet;

use crate::doctor::Language;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Category {
    Autorun,
    Viewer,
    Pdf,
    Jpeg,
    Text,
    Archive,
    System,
    Other,
    Empty,
    Truncated,
    Zeroed,
    Unrecognized,
}

fn file_name(key: &str) -> &str {
    key.rsplit('/').next().unwrap_or(key)
}

pub(super) fn extension(key: &str) -> String {
    file_name(key)
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

pub(super) fn is_dicomdir(key: &str) -> bool {
    file_name(key).eq_ignore_ascii_case("DICOMDIR")
}

pub(super) fn has_dicom_extension(key: &str) -> bool {
    matches!(extension(key).as_str(), "dcm" | "dicom") && !is_system_file(key, &[])
}

/// Files that operating systems scatter around, such as the `._IM0001.dcm`
/// companions macOS adds to every file of a ZIP.
fn is_system_file(key: &str, prefix: &[u8]) -> bool {
    let name = file_name(key).to_ascii_lowercase();
    matches!(name.as_str(), ".ds_store" | "thumbs.db" | "desktop.ini")
        || key.split('/').any(|part| part == "__MACOSX")
        || (name.starts_with("._") && (prefix.is_empty() || prefix.starts_with(&[0, 5, 0x16, 7])))
}

/// Whether a file with this name should have been an image: DICOM media name
/// images without extension, with a number, or like the rest of the images.
fn named_like_an_image(key: &str, image_extensions: &BTreeSet<String>) -> bool {
    let ext = extension(key);
    ext.is_empty()
        || matches!(ext.as_str(), "dcm" | "dicom" | "dic" | "ima")
        || ext.bytes().all(|byte| byte.is_ascii_digit())
        || image_extensions.contains(&ext)
}

/// Whether the name has a number, as images do on discs: `IM0001`,
/// `1.2.840.17`, `00000001`.
pub(super) fn has_number(key: &str) -> bool {
    file_name(key).bytes().any(|byte| byte.is_ascii_digit())
}

/// Whether the file is inside a program that came with the copy, such as the
/// Java of a viewer, with hundreds of files of any name.
pub(super) fn in_program_folder(key: &str) -> bool {
    const NAMES: &[&str] = &[
        "bin", "java", "jdk", "jre", "lib", "lib32", "lib64", "plugins", "runtime", "zi",
        "zoneinfo",
    ];
    key.rsplit_once('/').is_some_and(|(folders, _)| {
        folders
            .split('/')
            .any(|folder| NAMES.contains(&folder.to_ascii_lowercase().as_str()))
    })
}

fn is_text(prefix: &[u8]) -> bool {
    let printable = |byte: &u8| *byte >= 0x20 || matches!(byte, b'\t' | b'\r' | b'\n');
    !prefix.is_empty()
        && prefix.iter().all(printable)
        // The prefix may end inside a character.
        && std::str::from_utf8(prefix).map_or_else(|error| error.error_len().is_none(), |_| true)
}

/// `expected` marks files the disc's index lists as images.
pub(super) fn categorize(
    key: &str,
    prefix: &[u8],
    expected: bool,
    image_extensions: &BTreeSet<String>,
) -> Category {
    if !expected {
        if is_system_file(key, prefix) {
            return Category::System;
        }
        let ext = extension(key);
        match ext.as_str() {
            "inf" => return Category::Autorun,
            "pdf" => return Category::Pdf,
            "jpg" | "jpeg" => return Category::Jpeg,
            "exe" | "msi" | "bat" | "cmd" | "com" | "scr" | "app" | "dmg" | "sh" | "run"
            | "dll" | "so" | "jar" => return Category::Viewer,
            "zip" => return Category::Archive,
            "txt" | "md" | "nfo" | "rst" | "log" | "html" | "htm" | "xml" | "csv" | "json" => {
                return Category::Text;
            }
            _ => {}
        }
        for (magic, category) in [
            (&b"%PDF-"[..], Category::Pdf),
            (&[0xFF, 0xD8, 0xFF], Category::Jpeg),
            (b"MZ", Category::Viewer),
            (b"\x7FELF", Category::Viewer),
            (&[0xCF, 0xFA, 0xED, 0xFE], Category::Viewer),
            (&[0xCA, 0xFE, 0xBA, 0xBE], Category::Viewer),
            (b"PK\x03\x04", Category::Archive),
            (b"TZif", Category::Other),
            (b"SQLite format 3\0", Category::Other),
            (b"\x89PNG", Category::Other),
            (b"GIF8", Category::Other),
        ] {
            if prefix.starts_with(magic) {
                return category;
            }
        }
        if !named_like_an_image(key, image_extensions) {
            return Category::Other;
        }
        if is_text(prefix) {
            return Category::Text;
        }
    }
    if prefix.is_empty() {
        Category::Empty
    } else if prefix.iter().all(|&byte| byte == 0) && prefix.len() == 132 {
        Category::Zeroed
    } else if prefix.len() < 132 {
        Category::Truncated
    } else {
        Category::Unrecognized
    }
}

impl Category {
    /// These should have been images.
    pub(super) fn is_damage(self) -> bool {
        matches!(
            self,
            Self::Empty | Self::Truncated | Self::Zeroed | Self::Unrecognized
        )
    }

    pub(super) fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Autorun => lang.pick("archivo de inicio automático", "startup information file"),
            Self::Viewer => lang.pick("programa o visor", "viewer or executable"),
            Self::Pdf => lang.pick("documento PDF", "PDF document"),
            Self::Jpeg => lang.pick("imagen JPEG", "JPEG image"),
            Self::Text => lang.pick("documento de texto", "text document"),
            Self::Archive => lang.pick("ZIP", "ZIP file"),
            Self::System => lang.pick("archivo del sistema", "system file"),
            Self::Other => lang.pick("otro archivo", "other file"),
            Self::Empty => lang.pick("archivo vacío", "empty file"),
            Self::Truncated => lang.pick("archivo cortado", "truncated file"),
            Self::Zeroed => lang.pick("archivo en blanco", "blank file"),
            Self::Unrecognized => lang.pick("archivo irreconocible", "unrecognized file"),
        }
    }

    pub(super) fn message(self, lang: Language) -> &'static str {
        match self {
            Self::Empty => lang.pick(
                "Está vacío; debería ser una imagen.",
                "It is empty; it should be an image.",
            ),
            Self::Truncated => lang.pick(
                "Está cortado; debería ser una imagen.",
                "It is truncated; it should be an image.",
            ),
            Self::Zeroed => lang.pick(
                "Está relleno de ceros; debería ser una imagen.",
                "It is filled with zeros; it should be an image.",
            ),
            Self::Unrecognized => lang.pick(
                "Su contenido es irreconocible; debería ser una imagen.",
                "Its content is unrecognized; it should be an image.",
            ),
            Self::Archive => lang.pick(
                "Es un ZIP dentro de la copia; su contenido no se ha comprobado.",
                "It is a ZIP inside the copy; its content was not checked.",
            ),
            _ => lang.pick(
                "Es normal que esté; no es una imagen médica.",
                "It is normal to find it; it is not a medical image.",
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn category(key: &str, content: &[u8]) -> Category {
        let known = BTreeSet::from(["foo".to_string()]);
        categorize(key, &content[..content.len().min(132)], false, &known)
    }

    #[test]
    fn normal_disc_files_are_not_damage() {
        let binary: Vec<u8> = (0..200u8).map(|n| n.wrapping_mul(37) | 0x80).collect();
        for (key, content) in [
            ("LICENSE", &b"Creative Commons"[..]),
            ("viewer/icon.ico", &binary),
            ("viewer/data.dat", &[0; 200]),
            ("viewer/empty.cfg", b""),
            ("__MACOSX/A/._IM1", &[0, 5, 0x16, 7, 0, 2]),
            ("A/._IM1.dcm", &[0, 5, 0x16, 7, 0, 2]),
            (".DS_Store", &binary),
            ("photo.png", b"\x89PNG"),
        ] {
            assert!(!category(key, content).is_damage(), "{key}");
        }
    }

    #[test]
    fn files_that_should_be_images_are_damage() {
        let binary: Vec<u8> = (0..200u8).map(|n| n.wrapping_mul(37) | 0x80).collect();
        assert_eq!(category("A/IM0001", b""), Category::Empty);
        assert_eq!(category("A/IM0001", &[0; 500]), Category::Zeroed);
        assert_eq!(category("A/IM0001", &[0; 100]), Category::Truncated);
        assert_eq!(category("A/1.2.840.17", &binary), Category::Unrecognized);
        // The same extension as the images that do open.
        assert_eq!(category("A/x.foo", &binary), Category::Unrecognized);
        // Listed as an image by the index, whatever it looks like now.
        let listed = categorize("A/note.txt", b"hello", true, &BTreeSet::new());
        assert!(listed.is_damage());
    }
}
