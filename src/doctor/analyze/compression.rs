//! Names of transfer syntaxes for people.

use crate::doctor::Language;

pub(super) fn compression_name_for_uid(uid: &str, lang: Language) -> Option<&'static str> {
    Some(match (uid, lang) {
        ("1.2.840.10008.1.2.1.99", _) => "DEFLATE",
        ("1.2.840.10008.1.2.1.98", Language::Es) => "sin compresión encapsulada",
        ("1.2.840.10008.1.2.1.98", Language::En) => "Encapsulated Uncompressed",
        ("1.2.840.10008.1.2.5", Language::Es) => "RLE sin pérdida",
        ("1.2.840.10008.1.2.5", Language::En) => "RLE Lossless",
        ("1.2.840.10008.1.2.4.50", Language::Es) => "JPEG básico",
        ("1.2.840.10008.1.2.4.50", Language::En) => "JPEG Baseline",
        ("1.2.840.10008.1.2.4.51", Language::Es) => "JPEG extendido secuencial",
        ("1.2.840.10008.1.2.4.51", Language::En) => "JPEG Extended Sequential",
        (
            "1.2.840.10008.1.2.4.52" | "1.2.840.10008.1.2.4.53" | "1.2.840.10008.1.2.4.55",
            Language::Es,
        ) => "JPEG sin pérdida",
        (
            "1.2.840.10008.1.2.4.52" | "1.2.840.10008.1.2.4.53" | "1.2.840.10008.1.2.4.55",
            Language::En,
        ) => "JPEG Lossless",
        ("1.2.840.10008.1.2.4.57", Language::Es) => "JPEG sin pérdida proceso 14",
        ("1.2.840.10008.1.2.4.57", Language::En) => "JPEG Lossless Process 14",
        ("1.2.840.10008.1.2.4.70", Language::Es) => "JPEG sin pérdida SV1",
        ("1.2.840.10008.1.2.4.70", Language::En) => "JPEG Lossless SV1",
        ("1.2.840.10008.1.2.4.80", Language::Es) => "JPEG-LS sin pérdida",
        ("1.2.840.10008.1.2.4.80", Language::En) => "JPEG-LS Lossless",
        ("1.2.840.10008.1.2.4.81", Language::Es) => "JPEG-LS casi sin pérdida",
        ("1.2.840.10008.1.2.4.81", Language::En) => "JPEG-LS Near-Lossless",
        ("1.2.840.10008.1.2.4.90", Language::Es) => "JPEG 2000 sin pérdida",
        ("1.2.840.10008.1.2.4.90", Language::En) => "JPEG 2000 Lossless",
        ("1.2.840.10008.1.2.4.91", _) => "JPEG 2000",
        ("1.2.840.10008.1.2.4.92", Language::Es) => "JPEG 2000 Parte 2",
        ("1.2.840.10008.1.2.4.92", Language::En) => "JPEG 2000 Part 2",
        ("1.2.840.10008.1.2.4.93", Language::Es) => "JPIP referenciado",
        ("1.2.840.10008.1.2.4.93", Language::En) => "JPIP Referenced",
        ("1.2.840.10008.1.2.4.94", Language::Es) => "JPIP referenciado con DEFLATE",
        ("1.2.840.10008.1.2.4.94", Language::En) => "JPIP Referenced Deflate",
        ("1.2.840.10008.1.2.4.100", Language::Es) => "MPEG2 perfil principal / nivel principal",
        ("1.2.840.10008.1.2.4.100", Language::En) => "MPEG2 Main Profile / Main Level",
        ("1.2.840.10008.1.2.4.101", Language::Es) => "MPEG2 perfil principal / nivel alto",
        ("1.2.840.10008.1.2.4.101", Language::En) => "MPEG2 Main Profile / High Level",
        ("1.2.840.10008.1.2.4.102", Language::Es) => "MPEG-4 AVC/H.264 perfil alto / nivel 4.1",
        ("1.2.840.10008.1.2.4.102", Language::En) => "MPEG-4 AVC/H.264 High Profile / Level 4.1",
        ("1.2.840.10008.1.2.4.103", Language::Es) => {
            "MPEG-4 AVC/H.264 perfil alto compatible con BD / nivel 4.1"
        }
        ("1.2.840.10008.1.2.4.103", Language::En) => {
            "MPEG-4 AVC/H.264 BD-compatible High Profile / Level 4.1"
        }
        ("1.2.840.10008.1.2.4.104", Language::Es) => {
            "MPEG-4 AVC/H.264 perfil alto / nivel 4.2 para vídeo 2D"
        }
        ("1.2.840.10008.1.2.4.104", Language::En) => {
            "MPEG-4 AVC/H.264 High Profile / Level 4.2 For 2D Video"
        }
        ("1.2.840.10008.1.2.4.105", Language::Es) => {
            "MPEG-4 AVC/H.264 perfil alto / nivel 4.2 para vídeo 3D"
        }
        ("1.2.840.10008.1.2.4.105", Language::En) => {
            "MPEG-4 AVC/H.264 High Profile / Level 4.2 For 3D Video"
        }
        ("1.2.840.10008.1.2.4.106", Language::Es) => {
            "MPEG-4 AVC/H.264 perfil alto estéreo / nivel 4.2"
        }
        ("1.2.840.10008.1.2.4.106", Language::En) => {
            "MPEG-4 AVC/H.264 Stereo High Profile / Level 4.2"
        }
        ("1.2.840.10008.1.2.4.107", Language::Es) => "HEVC/H.265 perfil principal / nivel 5.1",
        ("1.2.840.10008.1.2.4.107", Language::En) => "HEVC/H.265 Main Profile / Level 5.1",
        ("1.2.840.10008.1.2.4.108", Language::Es) => {
            "HEVC/H.265 perfil principal 10 bits / nivel 5.1"
        }
        ("1.2.840.10008.1.2.4.108", Language::En) => "HEVC/H.265 Main 10 Profile / Level 5.1",
        ("1.2.840.10008.1.2.4.201", Language::Es) => "JPEG 2000 de alto rendimiento sin pérdida",
        ("1.2.840.10008.1.2.4.201", Language::En) => "High-Throughput JPEG 2000 Lossless",
        ("1.2.840.10008.1.2.4.202", Language::Es) => "JPEG 2000 de alto rendimiento con RPCL",
        ("1.2.840.10008.1.2.4.202", Language::En) => "High-Throughput JPEG 2000 with RPCL",
        ("1.2.840.10008.1.2.4.203", Language::Es) => "JPEG 2000 de alto rendimiento",
        ("1.2.840.10008.1.2.4.203", Language::En) => "High-Throughput JPEG 2000",
        _ => return None,
    })
}
