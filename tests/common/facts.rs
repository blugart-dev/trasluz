//! Images that say more of themselves: the dose of a PET, and the scale of the
//! parts of an ultrasound.

use super::color::ColorSpec;
use super::*;

/// What a PET says of the dose.
#[derive(Clone)]
pub struct Dose {
    pub units: &'static str,
    pub corrected: &'static str,
    pub decay: &'static str,
    pub weight: &'static str,
    pub dose: &'static str,
    pub half_life: &'static str,
    /// Hour of the injection, and the same with its day.
    pub start: &'static str,
    pub start_date_time: &'static str,
    pub series: [&'static str; 2],
    pub acquired: [&'static str; 2],
    pub decay_factor: &'static str,
    pub injections: usize,
    pub suv_type: &'static str,
}

pub const USUAL: Dose = Dose {
    units: "BQML",
    corrected: "DECY\\ATTN\\SCAT",
    decay: "START",
    weight: "70",
    dose: "370000000",
    half_life: "6586.2",
    start: "100000.00",
    start_date_time: "20240305100000",
    series: ["20240305", "110000"],
    acquired: ["20240305", "111000.00"],
    decay_factor: "1.0787",
    injections: 1,
    suv_type: "",
};

pub fn dosed(spec: &mut ImageSpec, slice: usize, dose: &Dose) {
    spec.modality = "PT".to_string();
    // Each slice has its own scale, as usual.
    (spec.slope, spec.intercept) = (2.0 + slice as f64, 0.0);
    for (tag, vr, text) in [
        ((0x0008, 0x0021), "DA", dose.series[0]),
        ((0x0008, 0x0022), "DA", dose.acquired[0]),
        ((0x0008, 0x0031), "TM", dose.series[1]),
        ((0x0008, 0x0032), "TM", dose.acquired[1]),
        ((0x0010, 0x1030), "DS", dose.weight),
        ((0x0018, 0x1242), "IS", "240000"),
        ((0x0028, 0x0051), "CS", dose.corrected),
        ((0x0054, 0x1001), "CS", dose.units),
        ((0x0054, 0x1006), "CS", dose.suv_type),
        ((0x0054, 0x1102), "CS", dose.decay),
        ((0x0054, 0x1321), "DS", dose.decay_factor),
    ] {
        if !text.is_empty() {
            extra_text(spec, tag, vr, text);
        }
    }
    let inside: Vec<u8> = [
        ((0x0018, 0x1072), "TM", dose.start),
        ((0x0018, 0x1074), "DS", dose.dose),
        ((0x0018, 0x1075), "DS", dose.half_life),
        ((0x0018, 0x1078), "DT", dose.start_date_time),
    ]
    .into_iter()
    .filter(|(.., text)| !text.is_empty())
    .flat_map(|(tag, vr, text)| explicit_elem(tag, vr, text.as_bytes()))
    .collect();
    let items = vec![item_defined(&inside); dose.injections];
    spec.extra_elements
        .push(sequence_explicit((0x0054, 0x0016), &items, false));
}

pub fn region(bounds: [u32; 4], format: u16, units: u16, cm: [f64; 2]) -> Vec<u8> {
    let whole = |tag, value: u32| explicit_elem((0x0018, tag), "UL", &value.to_le_bytes());
    let short = |tag, value: u16| explicit_elem((0x0018, tag), "US", &value.to_le_bytes());
    let real = |tag, value: f64| explicit_elem((0x0018, tag), "FD", &value.to_le_bytes());
    let elements = [
        short(0x6012, format),
        whole(0x6018, bounds[0]),
        whole(0x601A, bounds[1]),
        whole(0x601C, bounds[2]),
        whole(0x601E, bounds[3]),
        short(0x6024, units),
        short(0x6026, units),
        real(0x602C, cm[1]),
        real(0x602E, cm[0]),
    ];
    item_defined(&elements.concat())
}

pub fn ultrasound(rows: usize, cols: usize, regions: &[Vec<u8>]) -> ColorSpec {
    let mut spec = ColorSpec::new(rows, cols, vec![90; rows * cols * 3]);
    spec.modality = "US".to_string();
    spec.extra
        .push(sequence_explicit((0x0018, 0x6011), regions, false));
    spec
}
