//! What the viewer tells a professional of each image: in what its values are,
//! towards where its sides are, where it can be measured, what it is and from
//! when. And nothing when the files do not say it.

mod common;

use common::cli::trasluz;
use common::doctor::*;
use common::facts::*;
use common::mcp::{Session, assert_ok};
use common::viewer::*;
use common::*;
use serde_json::json;
use trasluz::doctor::Language;

const SLICES: usize = 12;

fn study(label: &str, change: impl Fn(&mut ImageSpec, usize)) -> TempDir {
    let dir = TempDir::new(label);
    for slice in 0..SLICES {
        let mut spec = image("1", slice);
        change(&mut spec, slice);
        dir.write(&format!("IM{slice:02}"), &image_bytes(&spec));
    }
    dir
}

fn first_picture(dir: &TempDir) -> Picture {
    Open::new(dir.path(), Language::En).picture(1, 0)
}

#[test]
fn only_a_ct_that_says_so_has_hounsfield_units() {
    const RESCALE_TYPE: Tag = (0x0028, 0x1054);
    for (name, modality, kind, unit) in [
        ("usual", "CT", None, "HU"),
        ("said", "CT", Some("HU"), "HU"),
        ("another scale", "CT", Some("US"), ""),
        ("resonance", "MR", None, ""),
    ] {
        let dir = study("facts-unit", |spec, _| {
            spec.modality = modality.to_string();
            if let Some(kind) = kind {
                extra_text(spec, RESCALE_TYPE, "LO", kind);
            }
        });
        let open = Open::new(dir.path(), Language::En);
        assert_eq!(open.picture(1, 3).unit, unit, "{name}");
        let offered = open.page().contains("data-ct");
        assert_eq!(offered, unit == "HU", "{name}");
    }
    let removed = [TAG_RESCALE_INTERCEPT, TAG_RESCALE_SLOPE].map(|tag| (tag, Vec::new()));
    let dir = TempDir::new("facts-no-rescale");
    for slice in 0..SLICES {
        let bytes = image_bytes_with_tag_replacements(&image("1", slice), &removed);
        dir.write(&format!("IM{slice:02}"), &bytes);
    }
    let picture = first_picture(&dir);
    assert_eq!((picture.unit.as_str(), picture.slope), ("", 1.0));
}

/// Letters of where each side is, worked out by hand from the directions of
/// the rows and of the columns: x grows to the left of the person, y to the
/// back and z to the head.
#[test]
fn the_sides_of_an_image_are_right_in_any_orientation() {
    let (sin, cos) = 0.35_f64.sin_cos();
    for (name, iop, sides) in [
        (
            "lying",
            [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            ["R", "L", "A", "P"],
        ),
        (
            "face down",
            [-1.0, 0.0, 0.0, 0.0, -1.0, 0.0],
            ["L", "R", "P", "A"],
        ),
        (
            "from the feet up",
            [-1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            ["L", "R", "A", "P"],
        ),
        (
            "from the side",
            [0.0, 1.0, 0.0, 0.0, 0.0, -1.0],
            ["A", "P", "H", "F"],
        ),
        (
            "from the front",
            [1.0, 0.0, 0.0, 0.0, 0.0, -1.0],
            ["R", "L", "H", "F"],
        ),
        // Twenty degrees.
        (
            "leaning",
            [1.0, 0.0, 0.0, 0.0, cos, -sin],
            ["R", "L", "AH", "PF"],
        ),
        (
            "turned",
            [cos, sin, 0.0, -sin, cos, 0.0],
            ["RA", "LP", "AL", "PR"],
        ),
        // Two degrees are not worth a letter.
        (
            "nearly lying",
            [1.0, 0.0, 0.0, 0.0, 0.999_390_827, -0.034_899_497],
            ["R", "L", "A", "P"],
        ),
    ] {
        let normal = [
            iop[1] * iop[5] - iop[2] * iop[4],
            iop[2] * iop[3] - iop[0] * iop[5],
            iop[0] * iop[4] - iop[1] * iop[3],
        ];
        let dir = study("facts-sides", |spec, slice| {
            spec.iop = iop;
            spec.ipp = normal.map(|part| part * slice as f64);
        });
        let expected = Some(sides.map(str::to_string));
        assert_eq!(first_picture(&dir).sides, expected, "{name}");
    }
}

/// Nothing is better than a wrong letter.
#[test]
fn without_a_doubt_or_without_letters() {
    const PATIENT_ORIENTATION: Tag = (0x0020, 0x0020);
    const ANATOMICAL_ORIENTATION: Tag = (0x0010, 0x2210);
    let radiograph = |orientation: &str, animal: bool| {
        let dir = TempDir::new("facts-no-sides");
        let mut spec = image("1", 0);
        spec.modality = "DX".to_string();
        if !orientation.is_empty() {
            extra_text(&mut spec, PATIENT_ORIENTATION, "CS", orientation);
        }
        if animal {
            extra_text(&mut spec, ANATOMICAL_ORIENTATION, "CS", "QUADRUPED");
        }
        dir.write("IM0", &without_position(&spec));
        first_picture(&dir).sides
    };
    let sides = |sides: [&str; 4]| Some(sides.map(str::to_string));
    assert_eq!(radiograph("L\\F", false), sides(["R", "L", "H", "F"]));
    assert_eq!(radiograph("P\\FR", false), sides(["A", "P", "HL", "FR"]));
    for wrong in ["", "L", "LEFT\\F", "LR\\F", "\\", "L\\F\\P"] {
        assert_eq!(radiograph(wrong, false), None, "{wrong}");
    }
    assert_eq!(radiograph("L\\F", true), None);

    let dog = study("facts-animal", |spec, _| {
        extra_text(spec, ANATOMICAL_ORIENTATION, "CS", "QUADRUPED");
    });
    assert_eq!(first_picture(&dog).sides, None);
    let person = study("facts-person", |spec, _| {
        extra_text(spec, ANATOMICAL_ORIENTATION, "CS", "BIPED");
    });
    assert!(first_picture(&person).sides.is_some());
}

fn pet(dose: &Dose) -> TempDir {
    study("facts-pet", |spec, slice| dosed(spec, slice, dose))
}

/// Worked out apart, in Python, from the definition: the activity by the
/// weight over the dose that is left when the scan begins.
const AFTER_AN_HOUR: f64 = 0.000_276_336_681_717_643_24;
const AT_INJECTION: f64 = 0.000_189_189_189_189_189_2;
const PAST_MIDNIGHT: f64 = 0.000_251_363_944_379_863_26;

#[test]
fn the_uptake_of_a_pet_is_that_of_its_dose_and_weight() {
    for (name, factor, dose) in [
        ("usual", AFTER_AN_HOUR, USUAL),
        (
            "without the day",
            AFTER_AN_HOUR,
            Dose {
                start_date_time: "",
                ..USUAL
            },
        ),
        (
            "without the hour alone",
            AFTER_AN_HOUR,
            Dose { start: "", ..USUAL },
        ),
        (
            "corrected to the injection",
            AT_INJECTION,
            Dose {
                decay: "ADMIN",
                ..USUAL
            },
        ),
        (
            "past midnight",
            PAST_MIDNIGHT,
            Dose {
                start: "234500",
                start_date_time: "20240305234500.00",
                series: ["20240306", "003000"],
                acquired: ["20240306", "004000"],
                ..USUAL
            },
        ),
        (
            "already done",
            1.0,
            Dose {
                units: "GML",
                suv_type: "BW",
                weight: "",
                ..USUAL
            },
        ),
    ] {
        let dir = pet(&dose);
        let open = Open::new(dir.path(), Language::En);
        for slice in [0, 7] {
            let picture = open.picture(1, slice);
            assert_eq!(picture.unit, "SUVbw", "{name}");
            let expected = (2.0 + slice as f64) * factor;
            let off = (picture.slope / expected - 1.0).abs();
            assert!(off < 1e-9, "{name}: {} and not {expected}", picture.slope);
            assert_eq!(picture.intercept, 0.0);
            // From air to what stands out.
            assert!(picture.low.abs() < 1e-9 && (picture.high - 7.0).abs() < 1e-9);
        }
        assert!(open.page().contains("data-suv"), "{name}");
        // The whole body is on the same scale.
        let answer = open.get("i/1-all/0");
        let overall = Picture::new(&answer.body);
        assert_eq!((overall.unit.as_str(), overall.high), ("SUVbw", 7.0));
        let highest = |picture: &Picture| {
            let top = picture.samples.iter().max().copied().unwrap();
            f64::from(top) * picture.slope + picture.intercept
        };
        let last = highest(&open.picture(1, SLICES - 1));
        assert!((highest(&overall) / last - 1.0).abs() < 1e-3, "{name}");
        let sides = ["R", "L", "H", "F"].map(str::to_string);
        assert_eq!(overall.sides, Some(sides));
    }
}

/// Where two places of the bed meet, some scanners give a slice the hour of one
/// and the decay of the other.
#[test]
fn a_few_slices_with_the_decay_of_their_neighbours_are_no_doubt() {
    for (odd, unit) in [(4, "SUVbw"), (8, "Bq/ml")] {
        let dir = study("facts-beds", |spec, slice| {
            let decay_factor = if slice < odd {
                "1.1065"
            } else {
                USUAL.decay_factor
            };
            let dose = Dose {
                decay_factor,
                ..USUAL
            };
            dosed(spec, slice, &dose);
        });
        assert_eq!(first_picture(&dir).unit, unit, "{odd}");
    }
}

#[test]
fn a_doubt_in_any_of_it_leaves_a_pet_without_uptake() {
    let changed = |change: &dyn Fn(&mut Dose)| {
        let mut dose = USUAL;
        change(&mut dose);
        dose
    };
    let cases: Vec<(&str, &str, Dose)> = vec![
        ("counts", "CNTS", changed(&|dose| dose.units = "CNTS")),
        ("no units", "Units", changed(&|dose| dose.units = "")),
        (
            "by surface",
            "SUVType",
            changed(&|dose| (dose.units, dose.suv_type) = ("GML", "BSA")),
        ),
        (
            "no weight",
            "PatientWeight",
            changed(&|dose| dose.weight = ""),
        ),
        (
            "weight 0",
            "PatientWeight): 0 kg",
            changed(&|dose| dose.weight = "0"),
        ),
        (
            "no dose",
            "RadionuclideTotalDose",
            changed(&|dose| dose.dose = ""),
        ),
        (
            "dose in MBq",
            "RadionuclideTotalDose): 370 Bq",
            changed(&|dose| dose.dose = "370"),
        ),
        (
            "no half-life",
            "RadionuclideHalfLife",
            changed(&|dose| dose.half_life = ""),
        ),
        (
            "half-life of a second",
            "RadionuclideHalfLife): 1 s",
            Dose {
                half_life: "1",
                decay_factor: "",
                ..USUAL
            },
        ),
        (
            "half-life 0",
            "RadionuclideHalfLife): 0 s",
            changed(&|dose| dose.half_life = "0"),
        ),
        (
            "two doses",
            "more than one injection",
            changed(&|dose| dose.injections = 2),
        ),
        (
            "not told of the dose",
            "RadiopharmaceuticalInformationSequence",
            changed(&|dose| dose.injections = 0),
        ),
        (
            "no attenuation",
            "ATTN",
            changed(&|dose| dose.corrected = "DECY"),
        ),
        ("no decay", "DECY", changed(&|dose| dose.corrected = "ATTN")),
        (
            "decay NONE",
            "DecayCorrection: NONE",
            changed(&|dose| dose.decay = "NONE"),
        ),
        (
            "decay unknown",
            "DecayCorrection",
            changed(&|dose| dose.decay = ""),
        ),
        (
            "no hour",
            "RadiopharmaceuticalStartTime",
            changed(&|dose| (dose.start, dose.start_date_time) = ("", "")),
        ),
        (
            "two hours",
            "two different times",
            changed(&|dose| dose.start = "093000"),
        ),
        (
            "another day",
            "2024-03-01 10:00",
            changed(&|dose| dose.start_date_time = "20240301100000"),
        ),
        (
            "after the scan",
            "12:00",
            changed(&|dose| (dose.start, dose.start_date_time) = ("120000", "")),
        ),
        // As a series that was made again hours later says.
        (
            "series made later",
            "before the time of their series",
            changed(&|dose| dose.series[1] = "150000"),
        ),
        (
            "series long before",
            "DecayFactor",
            changed(&|dose| dose.series[1] = "103000"),
        ),
        (
            "wrong hour",
            "SeriesTime",
            changed(&|dose| dose.series[1] = "11"),
        ),
        (
            "another decay",
            "DecayFactor 1.350",
            changed(&|dose| dose.decay_factor = "1.35"),
        ),
    ];
    for (name, why, dose) in cases {
        let dir = pet(&dose);
        let open = Open::new(dir.path(), Language::En);
        let picture = open.picture(1, 2);
        let expected = if dose.units == "BQML" { "Bq/ml" } else { "" };
        assert_eq!(
            (picture.unit.as_str(), picture.slope),
            (expected, 4.0),
            "{name}"
        );
        assert!(picture.high > picture.low, "{name}");
        // Which datum it is, by its name in the standard.
        let said = no_uptake(&open);
        assert!(said.contains(why), "{name}: {said}");
    }
    // Two weights in one series.
    let dir = study("facts-two-weights", |spec, slice| {
        let weight = if slice == 5 { "80" } else { "70" };
        dosed(spec, slice, &Dose { weight, ..USUAL });
    });
    let open = Open::new(dir.path(), Language::En);
    assert_eq!(open.picture(1, 0).unit, "Bq/ml");
    let said = no_uptake(&open);
    assert!(said.contains("not all the images"), "{said}");
}

/// Why the first series has no uptake, as the page has it.
fn no_uptake(open: &Open) -> String {
    let page = open.page();
    let (_, rest) = page.split_once("data-nosuv=\"").expect("a reason");
    let said = rest.split_once('"').unwrap().0;
    said.replace("&#39;", "'").replace("&amp;", "&")
}

/// Each reason in the words of who reads it, and the datum in those of the files.
#[test]
fn why_there_is_no_uptake_is_said_in_six_languages() {
    let doubts = [
        (
            "PatientWeight",
            Dose {
                weight: "",
                ..USUAL
            },
        ),
        (
            "370 Bq",
            Dose {
                dose: "370",
                ..USUAL
            },
        ),
        (
            "ATTN",
            Dose {
                corrected: "DECY",
                ..USUAL
            },
        ),
        (
            "2024-03-01",
            Dose {
                start_date_time: "20240301100000",
                ..USUAL
            },
        ),
        (
            "DecayFactor 1",
            Dose {
                decay_factor: "1.35",
                ..USUAL
            },
        ),
    ];
    let mut all = Vec::new();
    for (datum, dose) in &doubts {
        let dir = pet(dose);
        for lang in ["en", "es", "fr", "de", "pt", "it"] {
            let open = Open::new(dir.path(), Language::parse(lang).unwrap());
            let said = no_uptake(&open);
            assert!(
                said.contains(datum) && said.contains("SUV"),
                "{lang}: {said}"
            );
            all.push(said);
        }
    }
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 6 * doubts.len());
}

const PHILIPS: &str = "Philips PET Private Group";
const COUNTS: Dose = Dose {
    units: "CNTS",
    ..USUAL
};

/// The two private scales of a PET of Philips: from counts to uptake, and from
/// counts to activity.
fn philips(maker: &str, suv: &str, activity: &str, dose: &Dose) -> TempDir {
    study("facts-philips", |spec, slice| {
        dosed(spec, slice, dose);
        extra_text(spec, (0x7053, 0x0010), "LO", maker);
        extra_text(spec, (0x7053, 0x1000), "DS", suv);
        extra_text(spec, (0x7053, 0x1009), "DS", activity);
    })
}

/// With 11.5 Bq/ml a count, the dose, the weight and the hours give an uptake
/// of 0.0031779 a count: 11.5 times `AFTER_AN_HOUR`, which comes from Python.
/// What the scanner says is taken if it is less than a fiftieth away.
#[test]
fn a_pet_of_philips_has_uptake_if_its_two_scales_agree() {
    for (said, expected) in [
        ("0.0031779", Some(0.003_177_9)),
        ("0.003190", Some(0.003_19)),
        ("0.003120", Some(0.003_12)),
        ("0.003250", None),
        ("0.003100", None),
    ] {
        let dir = philips(PHILIPS, said, "11.5", &COUNTS);
        let open = Open::new(dir.path(), Language::En);
        let picture = open.picture(1, 7);
        let mark = match expected {
            Some(factor) => {
                assert_eq!(picture.unit, "SUVbw", "{said}");
                let off = (picture.slope / (9.0 * factor) - 1.0).abs();
                assert!(off < 1e-9, "{said}: {}", picture.slope);
                assert!((picture.high - 7.0).abs() < 1e-9, "{said}");
                "data-suv"
            }
            None => {
                let got = (picture.unit.as_str(), picture.slope);
                assert_eq!(got, ("", 9.0), "{said}");
                "data-nosuv"
            }
        };
        assert!(open.page().contains(mark), "{said}");
    }
    // As the public one does: it writes 1 in all its slices, whatever the hour.
    let unsaid = Dose {
        decay_factor: "1",
        ..COUNTS
    };
    let dir = philips(PHILIPS, "0.0031779", "11.5", &unsaid);
    assert_eq!(first_picture(&dir).unit, "SUVbw");
}

#[test]
fn a_pet_of_philips_with_a_doubt_has_no_uptake() {
    const SUV: &str = "0.0031779";
    let changed = |change: &dyn Fn(&mut Dose)| {
        let mut dose = COUNTS;
        change(&mut dose);
        dose
    };
    for (name, why, maker, suv, activity, dose) in [
        ("another maker", "CNTS", "ACME PET", SUV, "11.5", COUNTS),
        ("no maker", "CNTS", "", SUV, "11.5", COUNTS),
        ("not worked out", "7053", PHILIPS, "0", "11.5", COUNTS),
        ("negative", "7053", PHILIPS, "-0.0031779", "-11.5", COUNTS),
        ("no uptake", "7053", PHILIPS, "", "11.5", COUNTS),
        ("no activity", "7053", PHILIPS, SUV, "", COUNTS),
        ("no number", "7053", PHILIPS, "NaN", "11.5", COUNTS),
        (
            "no weight",
            "PatientWeight",
            PHILIPS,
            SUV,
            "11.5",
            changed(&|dose| dose.weight = ""),
        ),
        (
            "no dose",
            "RadionuclideTotalDose",
            PHILIPS,
            SUV,
            "11.5",
            changed(&|dose| dose.dose = ""),
        ),
        (
            "made again later",
            "their series",
            PHILIPS,
            SUV,
            "11.5",
            changed(&|dose| dose.series[1] = "150000"),
        ),
        (
            "no attenuation",
            "ATTN",
            PHILIPS,
            SUV,
            "11.5",
            changed(&|dose| dose.corrected = "DECY"),
        ),
    ] {
        let dir = philips(maker, suv, activity, &dose);
        let open = Open::new(dir.path(), Language::En);
        assert_eq!(open.picture(1, 0).unit, "", "{name}");
        let said = no_uptake(&open);
        assert!(said.contains(why), "{name}: {said}");
    }
    // One slice says another thing.
    let dir = study("facts-philips-one", |spec, slice| {
        dosed(spec, slice, &COUNTS);
        let suv = if slice == 5 { "0.003200" } else { SUV };
        extra_text(spec, (0x7053, 0x0010), "LO", PHILIPS);
        extra_text(spec, (0x7053, 0x1000), "DS", suv);
        extra_text(spec, (0x7053, 0x1009), "DS", "11.5");
    });
    assert_eq!(first_picture(&dir).unit, "");
}

/// A body of activity 1000 with organs of three times that and a spot of
/// twenty. The file asks for a window where nearly all is white.
#[test]
fn a_pet_does_not_open_all_white() {
    let dir = study("facts-pet-window", |spec, _| {
        spec.modality = "PT".to_string();
        (spec.rows, spec.cols) = (64, 64);
        spec.intercept = 0.0;
        spec.samples = (0..64 * 64)
            .map(|at| {
                let (x, y): (i32, i32) = (at % 64 - 32, at / 64 - 32);
                match x * x + y * y {
                    _ if (x + 12).pow(2) + y * y < 6 => 20_000,
                    _ if (x - 10).pow(2) + y * y < 50 => 3000,
                    far if far < 700 => 1000,
                    _ => 5,
                }
            })
            .collect();
        extra_text(spec, (0x0028, 0x1050), "DS", "500");
        extra_text(spec, (0x0028, 0x1051), "DS", "1000");
    });
    let picture = first_picture(&dir);
    assert_eq!(picture.low, 0.0);
    // Seven times the mean of the body, as with an uptake of 7.
    assert!(
        (6000.0..12_000.0).contains(&picture.high),
        "{}",
        picture.high
    );
}

#[test]
fn an_ultrasound_says_where_it_can_be_measured() {
    let dir = TempDir::new("facts-regions");
    let regions = [
        region([10, 20, 109, 79], 1, 3, [0.02, 0.01]),
        // Seconds against speed, and a scale of nothing.
        region([10, 80, 109, 99], 3, 4, [1.0, 1.0]),
        region([110, 0, 119, 9], 1, 3, [0.0, 0.0]),
    ];
    dir.write("US", &ultrasound(100, 120, &regions).bytes());
    let picture = first_picture(&dir);
    assert!(!picture.measurable);
    assert_eq!(
        picture.regions,
        [
            [10.0, 20.0, 110.0, 80.0, 0.2, 0.1],
            [10.0, 80.0, 110.0, 100.0, 0.0, 0.0],
            [110.0, 0.0, 120.0, 10.0, 0.0, 0.0],
        ]
    );
    assert_eq!((picture.unit.as_str(), picture.sides), ("", None));
    // Of a CT, all of it.
    let dir = study("facts-no-regions", |_, _| {});
    let picture = first_picture(&dir);
    assert!(picture.measurable && picture.regions.is_empty());
}

/// The image was made smaller after it was calibrated, as in a public one of
/// 320 x 240 whose region ends at 595: a measurement would be half of the real one.
#[test]
fn a_region_that_does_not_fit_gives_no_scale() {
    let within = region([10, 20, 59, 59], 1, 3, [0.02, 0.02]);
    for (right, bottom, valid) in [(120, 100, true), (121, 50, false), (50, 101, false)] {
        let dir = TempDir::new("facts-resampled");
        let regions = [
            within.clone(),
            region([5, 5, right, bottom], 1, 3, [0.05, 0.05]),
        ];
        dir.write("US", &ultrasound(100, 120, &regions).bytes());
        let picture = first_picture(&dir);
        assert!(!picture.measurable);
        let expected = if valid { 2 } else { 0 };
        assert_eq!(picture.regions.len(), expected, "{right} {bottom}");
    }
}

/// One that is too large is sent smaller, and its scale is still right.
#[test]
fn a_reduced_ultrasound_keeps_its_scale() {
    let dir = TempDir::new("facts-large-region");
    let regions = [region([1000, 2, 4999, 5], 1, 3, [0.02, 0.01])];
    dir.write("US", &ultrasound(8, 5000, &regions).bytes());
    let picture = first_picture(&dir);
    assert_eq!(
        (picture.width, picture.height, picture.reduced),
        (2500, 4, true)
    );
    assert_eq!(picture.regions, [[500.0, 1.0, 2500.0, 3.0, 0.4, 0.2]]);
}

const DESCRIBED: &str = "Torax PEREZ^JUAN 1.0";

fn described() -> TempDir {
    study("facts-about", |spec, _| {
        extra_text(spec, TAG_SERIES_DESCRIPTION, "LO", DESCRIBED);
        extra_text(spec, (0x0008, 0x0020), "DA", "20240229");
        extra_text(spec, TAG_STUDY_DESCRIPTION, "LO", "STUDY OF PEREZ");
    })
}

#[test]
fn the_viewer_says_what_a_series_is_and_from_when() {
    let dir = described();
    let open = Open::new(dir.path(), Language::En);
    let (_, attributes) = &open.series()[0];
    let about = attribute(attributes, "data-about");
    assert_eq!(about.unwrap(), format!("{DESCRIBED} · 2024-02-29"));
    assert!(
        attributes.ends_with(&format!(" · {DESCRIBED}")),
        "{attributes}"
    );

    // Dates that are none, and texts that would break the page or fill it.
    let odd = study("facts-odd", |spec, _| {
        let text = format!("<b>\"A\"</b>\u{7}  {}", "x".repeat(300));
        extra_text(spec, TAG_SERIES_DESCRIPTION, "LO", &text);
        extra_text(spec, (0x0008, 0x0020), "DA", "20240230");
    });
    let page = Open::new(odd.path(), Language::En).page();
    assert!(!page.contains("<b>") && !page.contains("2024-02"));
    assert!(page.contains("&lt;b&gt;") && !page.contains(&"x".repeat(100)));
    let nothing = study("facts-nothing", |_, _| {});
    let page = Open::new(nothing.path(), Language::En).page();
    assert!(!page.contains("data-about"));
}

/// People write names in descriptions, and a date says a lot of who it is.
/// Only who looks at the images in this computer sees them.
#[test]
fn descriptions_and_dates_do_not_leave_the_viewer() {
    let dir = described();
    let hidden = |name: &str, text: &str| {
        for private in ["PEREZ", "Torax", "2024-02-29", "20240229"] {
            assert!(!text.contains(private), "{private} in {name}");
        }
    };
    let open = Open::new(dir.path(), Language::En);
    hidden("the report of the viewer", &open.get("report").text());
    drop(open);

    let out = TempDir::new("facts-out");
    let path = |name: &str| out.path().join(name).display().to_string();
    let folder = dir.path().display().to_string();
    let (html, json) = (path("a.html"), path("a.json"));
    let args = ["doctor", &folder, "--out", &html, "--json-out", &json];
    let output = trasluz(&args.map(String::from));
    assert_eq!(output.status.code(), Some(0));
    for (name, bytes) in [
        ("the page", std::fs::read(&html).unwrap()),
        ("the JSON", std::fs::read(&json).unwrap()),
        ("the console", [output.stdout, output.stderr].concat()),
    ] {
        hidden(name, &String::from_utf8(bytes).unwrap());
    }

    let mut session = Session::start(dir.path());
    session.initialize();
    for tool in ["doctor", "list_studies", "list_series"] {
        let said = session.call_tool(tool, json!({}));
        assert_ok(&said, tool);
        let said = said.to_string();
        hidden(tool, &said);
    }
    session.finish();
}
