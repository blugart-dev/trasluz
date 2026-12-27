//! The words that a machine writes. The text of an element is only seen if all
//! that it says is known: people write names in any field, also in one that is
//! for the code of a filter.

/// Of the standard, of the scanners and of their programs. Without those that
/// are also usual names of people, such as MAX, SHARP, GALAN, KO or ALLEGRA. Some
/// that a few people have are here, as the standard has them for how an image was
/// made: NORM, RAN, SING.
const WORDS: &str = "
ACQU ADC ADD ADDITION AERA ALIZA APPLIED AQUILION ASC ATTENUATION ATTN AUTO
AVANTO AVERAGE AXIAL BACK BINARY BIOGRAPH BIPED BLOB BLOOD BODY BONE BOTH BQML BRAIN
BREAST BRIGHTSPEED BRILLIANCE CANON CARDIAC CC CHEST CM CNTS COIL COL COLOR COLUMN
COMPLEX CONTRAST CONVOLUTION CORONAL COUNTS CR CSA CT CTAC CTP CW CYLINDRICAL DCAL DCM
DCMTK DD DECY DERIVED DETAIL DIFFUSION DIRECTIONAL DISCOVERY DLYD DTIM DUAL DX DYNAMIC
ECG EMISSION EMOTION EP EPI ER ES EXPONENTIAL FALSE FAST FDG FE FF FFDL FFDR FFE FFP FFS
FID FIL FILTER FILTERED FLAIR FLOW FM FORCE FP FS GATED GAUSS GDC GDCM GE GEMINI
GEMS GMBH GR GROUP GSE HDXT HEAD HEADER HEALTHCARE HEALTHINEERS HELICAL HELIOS HELIX
HFDL HFDR HFP HFS HISPEED HITACHI HR HU HYBRID HYPERSENSE IDEN IDENTITY IDT IMAG IMAGE
IMAGING IMATRON IMPS INC INFINION INFORMATION INGENIA INGENUITY INVERSE IO IR ISO
ISOTROPIC ITERATIVE IVUS JPEG KERNEL KNEE LARGE LCC LIGHTSPEED LINEAR LMLO LOCALIZER
LOG LOWER LPO LUNG LX MAGNETOM MAGNITUDE MAXIMUM MCT MEASURED MEC MED MEDCOM MEDICAL
MEDIUM MFSPLIT MG MINIP MIP MIXED ML MLEM MLO MM MODE MODEL MONOCHROME MOSAIC MP MPR
MR MRT MS MULTI MX NAME ND NM NO NONE NORM NORMAL NORMALIZED NPW NUCLEAR OB OCT OFF ON
OP ORIGINAL OSEM OSP OT OTHER OX PALETTE PARAMETER PARM PER PET PETCT PETD PFF PFP PHASE
PHASED PHILIPS PIXEL PLUS PMSPT PPG PR PRESTO PRIMARY PRIVATE PROJECTION PROPCNTS
PROPCPS PSF PT PX QD QUADRUPED QX RADL RAN RANDOM RANSNG RAO RCC RECON RECTANGLE
REFORMATTED RELA RELEASE RESAMPLED RF RGB RING RLL RLR RM RMLO ROW RPO RR RTDOSE RTIMAGE
RTPLAN RTSTRUCT SAFIRE SAG SAGITTAL SAT SC SCANNER SCAT SCATTER SDI SDR SDS SE SEG
SEGMENTED SENSATION SENSE SERS SFS SHOULDER SI SIEMENS SIGMOID SIGNA SIMUL SING SK SKYRA
SLSENS SM SMOOTH SOFT SOFTWARE SOM SOMATOM SP SPAIR SPI SPINE SPIR SPIRAL SPN SQUARE SR
SS ST START STATIC STD STDY STE STIR SUB SUBTRACTION SUPINE SYMPHONY SYNGO SYS SYSTEM
SYSTEMS TEST TF TFE TFL TIRM TITAN TOF TOMO TOSHIBA TRACE TRANSMISSION TRANSVERSE TRF
TRIOTIM TRUE TRUEX TSE UB UNKNOWN UNSPECIFIED UPPER US VCT VERIO VERSION VISION VOLUME
VPFX VPFXS VPHD WB WHOLE WITH XA XYZ YBR YES ZAXIS
";

/// Versions have digits, and so do the numbers of patients, telephones and
/// dates, which have more.
const MOST_DIGITS: usize = 7;
/// So many letters next to a digit are of a code: `B30f`, `VB13A`.
const LETTERS_OF_A_CODE: usize = 2;

/// Whether one value, and not a list, says only what is known.
pub(super) fn are_known(text: &str) -> bool {
    let bytes = text.as_bytes();
    let count = bytes.iter().filter(|byte| byte.is_ascii_digit()).count();
    if !text.is_ascii() || count > MOST_DIGITS || is_like_a_date(bytes) {
        return false;
    }
    let is_digit = |at: Option<usize>| {
        at.and_then(|at| bytes.get(at))
            .is_some_and(u8::is_ascii_digit)
    };
    let mut at = 0;
    while at < bytes.len() {
        let size = bytes[at..]
            .iter()
            .take_while(|byte| byte.is_ascii_alphabetic())
            .count();
        if size == 0 {
            at += 1;
            continue;
        }
        let end = at + size;
        let word = &text[at..end];
        let is_code = size <= LETTERS_OF_A_CODE
            && (is_digit(at.checked_sub(1)) || is_digit(Some(end)) || bytes.len() == 1);
        let is_word = || {
            WORDS
                .split_whitespace()
                .any(|one| one.eq_ignore_ascii_case(word))
        };
        if !is_code && !is_word() {
            return false;
        }
        at = end;
    }
    true
}

/// `31/01/50`, `1-1-1950`.
fn is_like_a_date(text: &[u8]) -> bool {
    text.windows(3).any(|three| {
        three[0].is_ascii_digit() && b"/-".contains(&three[1]) && three[2].is_ascii_digit()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_scanner_writes_is_known() {
        for text in [
            "",
            "CT",
            "M",
            "2D",
            "HFS",
            "WHOLE BODY",
            "Philips Medical Systems, Inc.",
            "GE MEDICAL SYSTEMS",
            "Biograph20_mCT",
            "LightSpeed16",
            "syngo MR B17",
            "syngo CT 2007C",
            "V4.77ER007",
            "B30f",
            "*fl2d1",
            "PSF+TOF 2i21s",
            "ISO_IR 100",
            "MONOCHROME2",
            "GEMS_IDEN_01",
            "SIEMENS CSA HEADER",
        ] {
            assert!(are_known(text), "{text}");
        }
    }

    #[test]
    fn what_a_person_writes_is_not() {
        for text in [
            "GARCIA",
            "GARCIA JUANA",
            "SIEMENS GARCIA",
            "HEAD GARCIA",
            "GARCIA1950",
            "LI",
            "WU LI",
            "J G",
            "José",
            "PETER",
            "12345678",
            "600 12 34 56",
            "19500131",
            "31/01/50",
            "1-1-50",
            "HC-778899 J",
            // Also what a scanner, a kind of file or a filter is called.
            "GALAN",
            "GALAN BONE",
            "KO",
            "HE MIN",
            "MIN HE",
            "ALLEGRA",
        ] {
            assert!(!are_known(text), "{text}");
        }
    }
}
