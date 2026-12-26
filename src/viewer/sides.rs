//! Towards which part of the patient each side of an image is, with the
//! letters of the standard: right and left, front (anterior) and back
//! (posterior), head and feet.

use crate::dicom::DicomImage;

/// Left, right, top and bottom.
pub(super) type Sides = [String; 4];

/// Of a direction, the parts under this one are not said: ten degrees.
const SLIGHT: f64 = 0.1736;

const OPPOSITES: [(char, char); 3] = [('L', 'R'), ('P', 'A'), ('H', 'F')];

fn opposite(letter: char) -> Option<char> {
    OPPOSITES.iter().find_map(|&(a, b)| match letter {
        _ if letter == a => Some(b),
        _ if letter == b => Some(a),
        _ => None,
    })
}

/// The letters of a direction, those that weigh the most first.
fn letters(direction: &[f64]) -> Option<String> {
    let mut parts: Vec<(f64, char)> = direction
        .iter()
        .zip(OPPOSITES)
        .map(|(&part, (more, less))| (part.abs(), if part > 0.0 { more } else { less }))
        .filter(|(size, _)| *size > SLIGHT)
        .collect();
    parts.sort_by(|a, b| b.0.total_cmp(&a.0));
    (!parts.is_empty()).then(|| parts.into_iter().map(|(_, letter)| letter).collect())
}

/// Letters that a file gives, if they are a direction.
fn is_direction(letters: &str) -> bool {
    !letters.is_empty()
        && letters.chars().enumerate().all(|(at, letter)| {
            let before = &letters[..at];
            opposite(letter)
                .is_some_and(|other| !before.contains(letter) && !before.contains(other))
        })
}

/// From where the rows and the columns go to.
fn from_ends(right: &str, bottom: &str) -> Option<Sides> {
    let other = |letters: &str| letters.chars().map(opposite).collect::<Option<String>>();
    Some([other(right)?, right.into(), other(bottom)?, bottom.into()])
}

/// Nothing if the file does not say it. In an animal, front and back are not
/// those of a person.
pub(super) fn sides(image: &DicomImage, frame: usize) -> Option<Sides> {
    if !image.details.is_person {
        return None;
    }
    if image.has_geometry {
        let orientation = image.frame_metadata.get(frame)?.image_orientation;
        let (row, column) = orientation.split_at(3);
        return from_ends(&letters(row)?, &letters(column)?);
    }
    match image.details.patient_orientation.as_slice() {
        [row, column] if is_direction(row) && is_direction(column) => from_ends(row, column),
        _ => None,
    }
}

/// Of the whole body, from the front and from the side.
pub(super) const OVERALL: [[&str; 4]; 2] = [["R", "L", "H", "F"], ["A", "P", "H", "F"]];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_a_direction() {
        for (direction, expected) in [
            ([1.0, 0.0, 0.0], Some("L")),
            ([0.0, -1.0, 0.0], Some("A")),
            ([0.0, 0.0, -1.0], Some("F")),
            ([0.0, 0.8, 0.6], Some("PH")),
            ([-0.6, 0.0, 0.8], Some("HR")),
            ([-0.5, -0.6, -0.62], Some("FAR")),
            // Six degrees, and twelve.
            ([0.9945, 0.0, 0.1045], Some("L")),
            ([0.9781, 0.0, 0.2079], Some("LH")),
            ([0.0, 0.0, 0.0], None),
        ] {
            assert_eq!(letters(&direction).as_deref(), expected, "{direction:?}");
        }
    }

    #[test]
    fn only_letters_that_can_be() {
        for good in ["L", "AF", "PFL"] {
            assert!(is_direction(good), "{good}");
        }
        for wrong in ["", "X", "LR", "LL", "HAF", "l", "LEFT", "Ñ"] {
            assert!(!is_direction(wrong), "{wrong}");
        }
        assert_eq!(from_ends("PF", "L").unwrap(), ["AH", "PF", "R", "L"]);
    }
}
