//! In what the values of a series are, only if its files leave no doubt: a
//! wrong number is worse than none.

use std::ops::RangeInclusive;

use crate::dicom::{Details, DicomImage};
use crate::doctor::{Datum, NoUptake, Unit};

const DAY: f64 = 24.0 * 3600.0;
/// Seconds that two clocks of one scanner may differ in.
const SAME_TIME: f64 = 1.0;
/// How far the decay that a file says may be from the one that its times give.
const SAME_DECAY: f64 = 0.01;
/// The same for the uptake that Philips gives and the one that is worked out.
const SAME_UPTAKE: f64 = 0.02;

/// Of images without colour and of one series. Of a PET that is not in uptake, why
/// it is not too.
pub(super) fn unit_of(modality: &str, images: &[&DicomImage]) -> (Unit, Option<NoUptake>) {
    let all = |has: &dyn Fn(&DicomImage) -> bool| {
        !images.is_empty() && images.iter().all(|image| !image.is_color() && has(image))
    };
    match modality {
        "CT" if all(&is_hounsfield) => (Unit::Hounsfield, None),
        "PT" => match suv_of_all(images) {
            Ok(factor) => (Unit::Suv(factor), None),
            Err(why) => {
                let activity = all(&|image| is_in(&image.details, "BQML"));
                let unit = if activity {
                    Unit::Activity
                } else {
                    Unit::Unknown
                };
                (unit, Some(why))
            }
        },
        _ => (Unit::Unknown, None),
    }
}

fn is_hounsfield(image: &DicomImage) -> bool {
    let kind = image.details.rescale_type.as_deref();
    image.details.has_rescale && kind.is_none_or(|kind| kind == "HU")
}

fn is_in(details: &Details, units: &str) -> bool {
    details.has_rescale && details.pet.units.as_deref() == Some(units)
}

fn suv_of_all(images: &[&DicomImage]) -> Result<f64, NoUptake> {
    let mut factors = Vec::with_capacity(images.len());
    for image in images {
        factors.push(suv_factor(image)?);
    }
    let first = *factors.first().ok_or(NoUptake::Missing(Datum::Units))?;
    let is_first = |factor: &f64| (factor / first - 1.0).abs() < 1e-6;
    if !factors.iter().all(is_first) {
        return Err(NoUptake::SlicesDiffer);
    }
    // Where two places of the bed meet, a slice may have the hour of one and
    // the decay of the other. In counts, the factor is of the scanner itself.
    let checked: Vec<Option<NoUptake>> = images
        .iter()
        .filter(|image| is_in(&image.details, "BQML"))
        .filter_map(|image| wrong_decay(image))
        .collect();
    let bad = checked.iter().flatten().count();
    match checked.iter().flatten().next() {
        Some(why) if 2 * bad >= checked.len() => Err(why.clone()),
        _ => Ok(first),
    }
}

/// What the values of an image are multiplied by to get the standardized
/// uptake value by body weight, in g/ml: the activity of a place, over the
/// dose shared out evenly in the whole body.
fn suv_factor(image: &DicomImage) -> Result<f64, NoUptake> {
    let details = &*image.details;
    let pet = &details.pet;
    let units = pet.units.as_deref().unwrap_or_default();
    if units.is_empty() || image.is_color() {
        return Err(NoUptake::Missing(Datum::Units));
    }
    if !details.has_rescale {
        return Err(NoUptake::Missing(Datum::Rescale));
    }
    match units {
        "GML" => match pet.suv_type.as_deref() {
            None | Some("BW") => Ok(1.0),
            Some(_) => Err(NoUptake::NotByWeight),
        },
        "BQML" => uptake_of_activity(image),
        // The scanner of Philips says it apart, and also how to get the
        // activity. What is private is not in the standard: it is believed only
        // if both ways lead to the same.
        "CNTS" => {
            let [to_uptake, to_activity] = [pet.philips.to_uptake, pet.philips.to_activity];
            if to_uptake.or(to_activity).is_none() {
                return Err(NoUptake::OtherUnits(units.to_string()));
            }
            let positive = |factor: Option<f64>| {
                let good = factor.filter(|by| by.is_finite() && *by > 0.0);
                good.ok_or(NoUptake::Missing(Datum::PhilipsFactors))
            };
            let said = positive(to_uptake)?;
            let worked_out = positive(to_activity)? * uptake_of_activity(image)?;
            match (worked_out / said - 1.0).abs() <= SAME_UPTAKE {
                true => Ok(said),
                false => Err(NoUptake::PhilipsDisagrees),
            }
        }
        other => Err(NoUptake::OtherUnits(other.to_string())),
    }
}

/// The same, of an image that is in Bq/ml.
fn uptake_of_activity(image: &DicomImage) -> Result<f64, NoUptake> {
    let pet = &image.details.pet;
    for correction in ["ATTN", "DECY"] {
        if !pet.corrected.iter().any(|one| one == correction) {
            return Err(NoUptake::NotCorrected(correction));
        }
    }
    // With two doses, nobody knows which one is seen.
    match pet.doses {
        0 => return Err(NoUptake::Missing(Datum::Injection)),
        1 => {}
        _ => return Err(NoUptake::SeveralInjections),
    }
    let within = |datum: Datum, value: Option<f64>, range: RangeInclusive<f64>| match value {
        Some(value) if range.contains(&value) => Ok(value),
        Some(value) if value.is_finite() => Err(NoUptake::Wrong(datum, value)),
        _ => Err(NoUptake::Missing(datum)),
    };
    let grams = 1000.0 * within(Datum::Weight, pet.weight_kg, 0.2..=500.0)?;
    // Some write it in MBq.
    let dose = within(Datum::Dose, pet.dose_bq, 1e5..=1e11)?;
    let half_life = within(Datum::HalfLife, pet.half_life_s, 1.0..=1e8)?;
    let elapsed = match pet.decay_correction.as_deref().unwrap_or_default() {
        "" => return Err(NoUptake::Missing(Datum::DecayCorrection)),
        // The values are already as they were when it was given.
        "ADMIN" => 0.0,
        "START" => until_start(image)?,
        other => return Err(NoUptake::OtherMoment(other.to_string())),
    };
    let factor = grams / (dose * (-elapsed / half_life).exp2());
    // With one so short, nothing would be left of the dose.
    match factor.is_finite() {
        true => Ok(factor),
        false => Err(NoUptake::Wrong(Datum::HalfLife, half_life)),
    }
}

/// When the series begins, and how long after it each frame does, in seconds.
fn start_of(image: &DicomImage) -> Result<(f64, Vec<f64>), NoUptake> {
    let details = &*image.details;
    let of = |date: Option<&str>, time: Option<&str>| Some(days(date?)? + seconds(time?)?);
    let date = details.series_date.as_deref();
    let start =
        of(date, details.series_time.as_deref()).ok_or(NoUptake::Missing(Datum::SeriesTime))?;
    let date_of_images = details.acquisition_date.as_deref().or(date);
    let mut waited = Vec::new();
    for frame in &image.frame_metadata {
        let moment = of(date_of_images, frame.acquisition_time.as_deref());
        waited.push(moment.ok_or(NoUptake::Missing(Datum::AcquisitionTime))? - start);
    }
    Ok((start, waited))
}

/// Whether the decay that the scanner took into account is not the one until the
/// series begins. `None` if it does not say it.
fn wrong_decay(image: &DicomImage) -> Option<Option<NoUptake>> {
    let pet = &image.details.pet;
    if pet.decay_correction.as_deref() != Some("START") {
        return None;
    }
    let (said, half_life) = (pet.decay_factor?, pet.half_life_s?);
    let (_, waited) = start_of(image).ok()?;
    let [wait] = waited.as_slice() else {
        return None;
    };
    let at_start = (wait / half_life).exp2();
    // It also decays while the image is made.
    let decay = std::f64::consts::LN_2 * pet.frame_ms.unwrap_or(0.0) / 1000.0 / half_life;
    let during = if decay > 0.0 {
        decay / -(-decay).exp_m1()
    } else {
        1.0
    };
    let fits = |expected: f64| (said / expected - 1.0).abs() < SAME_DECAY;
    let expected = at_start * during;
    let wrong = !fits(at_start) && !fits(expected);
    Some(wrong.then_some(NoUptake::Decay { said, expected }))
}

/// A day and an hour that were understood, for a person.
fn moment(date: &str, time: &str) -> String {
    let (date, time) = (date.trim(), time.trim());
    match (
        date.get(..4),
        date.get(4..6),
        date.get(6..),
        time.get(..2),
        time.get(2..4),
    ) {
        (Some(year), Some(month), Some(day), Some(hour), Some(minute)) => {
            format!("{year}-{month}-{day} {hour}:{minute}")
        }
        _ => format!("{date} {time}"),
    }
}

/// Seconds from the injection to the moment to which the values are
/// corrected, if it is the one of the series. Programs that make the series
/// again may write another one there: then it does not fit the rest.
fn until_start(image: &DicomImage) -> Result<f64, NoUptake> {
    let details = &*image.details;
    let pet = &details.pet;
    let (start, waited) = start_of(image)?;
    if waited.is_empty() || !waited.iter().all(|wait| (-SAME_TIME..DAY).contains(wait)) {
        return Err(NoUptake::AcquiredApart);
    }
    let unknown = NoUptake::Missing(Datum::InjectionTime);
    let read = |time: &str| seconds(time).ok_or(unknown.clone());
    let alone = pet.start_time.as_deref();
    let time = alone.map(read).transpose()?;
    let series_date = details.series_date.as_deref().unwrap_or_default();
    let (date, hour) = match pet.start_date_time.as_deref() {
        // With an hour of another place, only the one without date can tell.
        Some(moment) if !moment.contains(['+', '-']) => {
            let (date, hour) = moment.split_at_checked(8).ok_or(unknown.clone())?;
            let same = |time: f64| Ok((time - read(hour)?).abs() <= SAME_TIME);
            if !time.map_or(Ok(true), same)? {
                return Err(NoUptake::TwoInjectionTimes);
            }
            (date, hour)
        }
        _ => (series_date, alone.ok_or(unknown.clone())?),
    };
    let injected = days(date).ok_or(unknown.clone())? + read(hour)?;
    let elapsed = start - injected;
    if !(0.0..DAY).contains(&elapsed) {
        return Err(NoUptake::FarApart {
            injection: moment(date, hour),
            series: moment(
                series_date,
                details.series_time.as_deref().unwrap_or_default(),
            ),
        });
    }
    Ok(elapsed)
}

fn digits(text: &str) -> Option<u32> {
    let all = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    all.then(|| text.parse().ok()).flatten()
}

/// Seconds to the beginning of a day, from any fixed one.
fn days(date: &str) -> Option<f64> {
    let (year, month, day) = calendar(date)?;
    // From March, the days before a month follow a rule, and February is last.
    let (year, month) = match month {
        1 | 2 => (year - 1, month + 9),
        _ => (year, month - 3),
    };
    let leaps = year / 4 - year / 100 + year / 400;
    Some(f64::from(365 * year + leaps + (153 * month + 2) / 5 + day) * DAY)
}

/// Year, month and day of a date that exists.
pub(super) fn calendar(date: &str) -> Option<(u32, u32, u32)> {
    let date = date.trim();
    if date.len() != 8 {
        return None;
    }
    let number = digits(date)?;
    let (year, month, day) = (number / 10_000, number / 100 % 100, number % 100);
    let leap = year % 4 == 0 && year % 100 != 0 || year % 400 == 0;
    let last = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (year > 0 && (1..=last).contains(&day)).then_some((year, month, day))
}

/// Seconds from midnight, of an hour that says its minutes.
fn seconds(time: &str) -> Option<f64> {
    let time = time.trim();
    let (whole, part) = time.split_once('.').unwrap_or((time, "0"));
    let clock = digits(whole)?;
    digits(part)?;
    let (hours, minutes, seconds) = match whole.len() {
        4 => (clock / 100, clock % 100, 0),
        6 => (clock / 10_000, clock / 100 % 100, clock % 100),
        _ => return None,
    };
    let part: f64 = format!("0.{part}").parse().ok()?;
    (hours < 24 && minutes < 60 && seconds < 61)
        .then(|| f64::from(hours * 3600 + minutes * 60 + seconds) + part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_hours() {
        let between = |a: &str, b: &str| (days(b).unwrap() - days(a).unwrap()) / DAY;
        assert_eq!(between("20240228", "20240301"), 2.0);
        assert_eq!(between("20230228", "20230301"), 1.0);
        assert_eq!(between("19991231", "20000101"), 1.0);
        // As Python counts them.
        assert_eq!(between("19000101", "20240305"), 45_354.0);
        for wrong in [
            "", "2024031", "20241301", "20230229", "2024-3-5", "00000101",
        ] {
            assert_eq!(days(wrong), None, "{wrong}");
        }
        assert_eq!(seconds("101530.25"), Some(36_930.25));
        assert_eq!(seconds("1015 "), Some(36_900.0));
        for wrong in ["", "10", "10:15:30", "250000", "106000", "101530.", "10153"] {
            assert_eq!(seconds(wrong), None, "{wrong}");
        }
    }
}
