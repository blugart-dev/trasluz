//! In what the values of a series are, only if its files leave no doubt: a
//! wrong number is worse than none.

use crate::dicom::{Details, DicomImage};
use crate::doctor::Unit;

const DAY: f64 = 24.0 * 3600.0;
/// Seconds that two clocks of one scanner may differ in.
const SAME_TIME: f64 = 1.0;
/// How far the decay that a file says may be from the one that its times give.
const SAME_DECAY: f64 = 0.01;
/// The same for the uptake that Philips gives and the one that is worked out.
const SAME_UPTAKE: f64 = 0.02;

/// Of images without colour and of one series.
pub(super) fn unit_of(modality: &str, images: &[&DicomImage]) -> Unit {
    let all = |has: &dyn Fn(&DicomImage) -> bool| {
        !images.is_empty() && images.iter().all(|image| !image.is_color() && has(image))
    };
    match modality {
        "CT" if all(&is_hounsfield) => Unit::Hounsfield,
        "PT" => {
            if let Some(factor) = suv_of_all(images) {
                Unit::Suv(factor)
            } else if all(&|image| is_in(&image.details, "BQML")) {
                Unit::Activity
            } else {
                Unit::Unknown
            }
        }
        _ => Unit::Unknown,
    }
}

fn is_hounsfield(image: &DicomImage) -> bool {
    let kind = image.details.rescale_type.as_deref();
    image.details.has_rescale && kind.is_none_or(|kind| kind == "HU")
}

fn is_in(details: &Details, units: &str) -> bool {
    details.has_rescale && details.pet.units.as_deref() == Some(units)
}

fn suv_of_all(images: &[&DicomImage]) -> Option<f64> {
    let first = suv_factor(images.first()?)?;
    let same = |factor: f64| (factor / first - 1.0).abs() < 1e-6;
    if !images
        .iter()
        .all(|image| suv_factor(image).is_some_and(same))
    {
        return None;
    }
    // Where two places of the bed meet, a slice may have the hour of one and
    // the decay of the other. In counts, the factor is of the scanner itself.
    let (good, bad): (Vec<_>, Vec<_>) = images
        .iter()
        .filter(|image| is_in(&image.details, "BQML"))
        .filter_map(|image| decay_fits(image))
        .partition(|fits| *fits);
    (bad.is_empty() || good.len() > bad.len()).then_some(first)
}

/// What the values of an image are multiplied by to get the standardized
/// uptake value by body weight, in g/ml: the activity of a place, over the
/// dose shared out evenly in the whole body.
fn suv_factor(image: &DicomImage) -> Option<f64> {
    let details = &*image.details;
    let pet = &details.pet;
    if image.is_color() {
        return None;
    }
    if is_in(details, "GML") {
        let by_weight = pet.suv_type.as_deref().is_none_or(|kind| kind == "BW");
        by_weight.then_some(1.0)
    } else if is_in(details, "BQML") {
        uptake_of_activity(image)
    } else if is_in(details, "CNTS") {
        // The scanner of Philips says it apart, and also how to get the
        // activity. What is private is not in the standard: it is believed only
        // if both ways lead to the same.
        let positive = |factor: Option<f64>| factor.filter(|by| by.is_finite() && *by > 0.0);
        let said = positive(pet.philips.to_uptake)?;
        let worked_out = positive(pet.philips.to_activity)? * uptake_of_activity(image)?;
        ((worked_out / said - 1.0).abs() <= SAME_UPTAKE).then_some(said)
    } else {
        None
    }
}

/// The same, of an image that is in Bq/ml.
fn uptake_of_activity(image: &DicomImage) -> Option<f64> {
    let pet = &image.details.pet;
    let corrected = |what: &str| pet.corrected.iter().any(|one| one == what);
    // With two doses, nobody knows which one is seen.
    if !corrected("ATTN") || !corrected("DECY") || pet.doses != 1 {
        return None;
    }
    let grams = 1000.0 * pet.weight_kg.filter(|kg| (0.2..=500.0).contains(kg))?;
    // Some write it in MBq.
    let dose = pet.dose_bq.filter(|dose| (1e5..=1e11).contains(dose))?;
    let half_life = pet.half_life_s.filter(|time| (1.0..=1e8).contains(time))?;
    let elapsed = match pet.decay_correction.as_deref()? {
        // The values are already as they were when it was given.
        "ADMIN" => 0.0,
        "START" => until_start(image)?,
        _ => return None,
    };
    Some(grams / (dose * (-elapsed / half_life).exp2()))
}

/// When the series begins, and how long after it each frame does, in seconds.
fn start_of(image: &DicomImage) -> Option<(f64, Vec<f64>)> {
    let details = &*image.details;
    let day = days(details.series_date.as_deref()?)?;
    let start = day + seconds(details.series_time.as_deref()?)?;
    let day_of_images = match details.acquisition_date.as_deref() {
        Some(date) => days(date)?,
        None => day,
    };
    let mut waited = Vec::new();
    for frame in &image.frame_metadata {
        waited.push(day_of_images + seconds(frame.acquisition_time.as_deref()?)? - start);
    }
    Some((start, waited))
}

/// Whether the decay that the scanner took into account is the one until the
/// series begins, if it says it.
fn decay_fits(image: &DicomImage) -> Option<bool> {
    let pet = &image.details.pet;
    if pet.decay_correction.as_deref() != Some("START") {
        return None;
    }
    let (said, half_life) = (pet.decay_factor?, pet.half_life_s?);
    let (_, waited) = start_of(image)?;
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
    Some(fits(at_start) || fits(at_start * during))
}

/// Seconds from the injection to the moment to which the values are
/// corrected, if it is the one of the series. Programs that make the series
/// again may write another one there: then it does not fit the rest.
fn until_start(image: &DicomImage) -> Option<f64> {
    let details = &*image.details;
    let pet = &details.pet;
    let (start, waited) = start_of(image)?;
    if waited.is_empty() || !waited.iter().all(|wait| (-SAME_TIME..DAY).contains(wait)) {
        return None;
    }
    let time = match pet.start_time.as_deref() {
        Some(time) => Some(seconds(time)?),
        None => None,
    };
    let injected = match pet.start_date_time.as_deref() {
        // With an hour of another place, only the one without date can tell.
        Some(moment) if !moment.contains(['+', '-']) => {
            let (date, hour) = moment.split_at_checked(8)?;
            let hour = seconds(hour)?;
            if time.is_some_and(|time| (time - hour).abs() > SAME_TIME) {
                return None;
            }
            days(date)? + hour
        }
        _ => days(details.series_date.as_deref()?)? + time?,
    };
    Some(start - injected).filter(|elapsed| (0.0..DAY).contains(elapsed))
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
