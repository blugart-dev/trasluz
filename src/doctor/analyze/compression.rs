//! Names of transfer syntaxes for people.

use crate::doctor::Language;

pub(super) fn compression_name_for_uid(uid: &str, lang: Language) -> Option<&'static str> {
    let texts = &lang.texts().compressions;
    Some(match uid {
        "1.2.840.10008.1.2.1.99" => "DEFLATE",
        "1.2.840.10008.1.2.1.98" => texts.encapsulated,
        "1.2.840.10008.1.2.5" => texts.rle,
        "1.2.840.10008.1.2.4.50" => texts.jpeg_baseline,
        "1.2.840.10008.1.2.4.51" => texts.jpeg_extended,
        "1.2.840.10008.1.2.4.52" | "1.2.840.10008.1.2.4.53" | "1.2.840.10008.1.2.4.55" => {
            texts.jpeg_lossless
        }
        "1.2.840.10008.1.2.4.57" => texts.jpeg_lossless_14,
        "1.2.840.10008.1.2.4.70" => texts.jpeg_lossless_sv1,
        "1.2.840.10008.1.2.4.80" => texts.jpeg_ls_lossless,
        "1.2.840.10008.1.2.4.81" => texts.jpeg_ls_near,
        "1.2.840.10008.1.2.4.90" => texts.j2k_lossless,
        "1.2.840.10008.1.2.4.91" => "JPEG 2000",
        "1.2.840.10008.1.2.4.92" => texts.j2k_part_2,
        "1.2.840.10008.1.2.4.93" => texts.jpip,
        "1.2.840.10008.1.2.4.94" => texts.jpip_deflate,
        "1.2.840.10008.1.2.4.100" => texts.mpeg2_main,
        "1.2.840.10008.1.2.4.101" => texts.mpeg2_high,
        "1.2.840.10008.1.2.4.102" => texts.h264_high,
        "1.2.840.10008.1.2.4.103" => texts.h264_bd,
        "1.2.840.10008.1.2.4.104" => texts.h264_2d,
        "1.2.840.10008.1.2.4.105" => texts.h264_3d,
        "1.2.840.10008.1.2.4.106" => texts.h264_stereo,
        "1.2.840.10008.1.2.4.107" => texts.hevc_main,
        "1.2.840.10008.1.2.4.108" => texts.hevc_main_10,
        "1.2.840.10008.1.2.4.201" => texts.htj2k_lossless,
        "1.2.840.10008.1.2.4.202" => texts.htj2k_rpcl,
        "1.2.840.10008.1.2.4.203" => texts.htj2k,
        _ => return None,
    })
}
