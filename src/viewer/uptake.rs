//! Why a PET has no uptake, in words. With the name that the standard gives each
//! datum: who can put it right looks for it in the files.

use crate::doctor::{Datum, Language, NoUptake};

/// Codes of the files, which should be short, as they are.
const LONGEST: usize = 24;

fn datum(datum: Datum, lang: Language) -> String {
    let texts = &lang.texts().uptake;
    let (name, element) = match datum {
        Datum::Units => (texts.units, "Units"),
        Datum::Rescale => (texts.rescale, "RescaleSlope"),
        Datum::Weight => (texts.weight, "PatientWeight"),
        Datum::Injection => (texts.injection, "RadiopharmaceuticalInformationSequence"),
        Datum::Dose => (texts.dose, "RadionuclideTotalDose"),
        Datum::HalfLife => (texts.half_life, "RadionuclideHalfLife"),
        Datum::InjectionTime => (texts.injection_time, "RadiopharmaceuticalStartTime"),
        Datum::DecayCorrection => (texts.decay_correction, "DecayCorrection"),
        Datum::SeriesTime => (texts.series_time, "SeriesDate, SeriesTime"),
        Datum::AcquisitionTime => (texts.acquisition_time, "AcquisitionTime"),
        Datum::PhilipsFactors => (texts.philips_factors, "(7053,1000), (7053,1009)"),
    };
    format!("{name} ({element})")
}

/// The same as `why`, for an answer that may go further than this computer: without
/// what the files have written there, such as an hour or a weight.
pub(super) fn why_covered(reason: &NoUptake, lang: Language) -> String {
    const COVERED: &str = "…";
    let texts = &lang.texts().uptake;
    let covered = match reason {
        NoUptake::Wrong(what, _) => (texts.wrong)(&datum(*what, lang), COVERED),
        NoUptake::OtherUnits(_) => (texts.other_units)(COVERED),
        NoUptake::OtherMoment(_) => (texts.other_moment)(COVERED),
        NoUptake::FarApart { .. } => (texts.far_apart)(COVERED, COVERED),
        // The rest have only names of the standard, and how much something decayed.
        _ => return why(reason, lang),
    };
    (texts.without)(&covered)
}

pub(super) fn why(reason: &NoUptake, lang: Language) -> String {
    let texts = &lang.texts().uptake;
    let code = |text: &str| -> String {
        let text = text.chars().filter(|letter| !letter.is_control());
        text.take(LONGEST).collect()
    };
    let number = |value: f64| {
        let whole = value.fract() == 0.0;
        lang.decimal(value, if whole { 0 } else { 3 })
    };
    let reason = match reason {
        NoUptake::Missing(what) => (texts.missing)(&datum(*what, lang)),
        NoUptake::Wrong(what, value) => {
            let unit = match what {
                Datum::Weight => "kg",
                Datum::Dose => "Bq",
                _ => "s",
            };
            let value = format!("{} {unit}", number(*value));
            (texts.wrong)(&datum(*what, lang), &value)
        }
        NoUptake::OtherUnits(units) => (texts.other_units)(&code(units)),
        NoUptake::NotByWeight => texts.not_by_weight.to_string(),
        NoUptake::NotCorrected("ATTN") => texts.no_attenuation.to_string(),
        NoUptake::NotCorrected(_) => texts.no_decay.to_string(),
        NoUptake::OtherMoment(moment) => (texts.other_moment)(&code(moment)),
        NoUptake::SeveralInjections => texts.several_injections.to_string(),
        NoUptake::TwoInjectionTimes => texts.two_injection_times.to_string(),
        NoUptake::FarApart { injection, series } => (texts.far_apart)(injection, series),
        NoUptake::AcquiredApart => texts.acquired_apart.to_string(),
        NoUptake::Decay { said, expected } => {
            (texts.decay)(&lang.decimal(*said, 3), &lang.decimal(*expected, 3))
        }
        NoUptake::PhilipsDisagrees => texts.philips_disagrees.to_string(),
        NoUptake::SlicesDiffer => texts.slices_differ.to_string(),
    };
    (texts.without)(&reason)
}
