//! Compares who the images belong to, without ever printing it.

use std::cell::OnceCell;
use std::collections::BTreeSet;

use crate::dicom::is_unknown_character;
use crate::doctor::Language;

/// Identity of one image, normalised so that spelling differences between
/// machines ("García^Ana", "GARCIA ANA") do not look like two people.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Person {
    name: Option<String>,
    id: Option<String>,
    birth_date: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Match {
    Same,
    /// Something differs, but it may well be one person.
    Unclear,
    Different,
}

/// More distinct identities than this are not even kept: by then the answer
/// is already known.
pub(super) const MAX_COMPARED: usize = 200;

fn fold(upper: char) -> char {
    match upper {
        'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' | 'Ă' | 'Ą' | 'Ā' => 'A',
        'Ć' | 'Č' | 'Ç' | 'Ĉ' | 'Ċ' => 'C',
        'Ď' | 'Đ' | 'Ð' => 'D',
        'É' | 'È' | 'Ê' | 'Ë' | 'Ě' | 'Ę' | 'Ē' | 'Ė' => 'E',
        'Ğ' | 'Ģ' | 'Ĝ' | 'Ġ' => 'G',
        'Í' | 'Ì' | 'Î' | 'Ï' | 'İ' | 'Ī' | 'Į' => 'I',
        'Ķ' => 'K',
        'Ł' | 'Ĺ' | 'Ľ' | 'Ļ' => 'L',
        'Ñ' | 'Ń' | 'Ň' | 'Ņ' => 'N',
        'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' | 'Ő' | 'Ø' | 'Ō' => 'O',
        'Ŕ' | 'Ř' | 'Ŗ' => 'R',
        'Ś' | 'Š' | 'Ş' | 'Ș' | 'Ŝ' => 'S',
        'Ť' | 'Ţ' | 'Ț' => 'T',
        'Ú' | 'Ù' | 'Û' | 'Ü' | 'Ů' | 'Ű' | 'Ū' | 'Ų' | 'Ŭ' => 'U',
        'Ý' | 'Ÿ' => 'Y',
        'Ź' | 'Ž' | 'Ż' => 'Z',
        other => other,
    }
}

/// Accents written as characters of their own, after the letter.
fn is_combining_accent(ch: char) -> bool {
    ('\u{300}'..='\u{36F}').contains(&ch)
}

fn normal_name(text: &str) -> Option<String> {
    // Only the first of the alphabetic=ideographic=phonetic groups.
    let first = text.split('=').next().unwrap_or("");
    let folded: String = first
        .chars()
        .filter(|ch| !is_combining_accent(*ch))
        .flat_map(char::to_uppercase)
        .map(fold)
        .collect();
    let mut words: Vec<&str> = folded
        .split(|ch: char| !ch.is_alphanumeric() && !is_unknown_character(ch))
        .filter(|word| !word.is_empty())
        .collect();
    words.sort_unstable();
    (!words.is_empty()).then(|| words.join(" "))
}

fn normal_code(text: &str) -> Option<String> {
    let trimmed = text.trim().to_uppercase();
    (!trimmed.is_empty()).then_some(trimmed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Other,
    /// Written in a character set that Trasluz does not know.
    Unknown,
}

fn script(name: &str) -> Script {
    if name.chars().any(is_unknown_character) {
        Script::Unknown
    } else if name.chars().all(|ch| ch < '\u{250}') {
        Script::Latin
    } else {
        Script::Other
    }
}

/// Whether one name has all the words of the other, as when a hospital
/// leaves out the second surname.
fn extends(a: &str, b: &str) -> bool {
    let words = |name: &str| -> BTreeSet<String> { name.split(' ').map(String::from).collect() };
    let (a, b) = (words(a), words(b));
    a.is_subset(&b) || b.is_subset(&a)
}

fn differ(a: &Option<String>, b: &Option<String>) -> Option<bool> {
    Some(a.as_ref()? != b.as_ref()?)
}

impl Person {
    pub(super) fn new(name: Option<&str>, id: Option<&str>, birth_date: Option<&str>) -> Self {
        Self {
            name: name.and_then(normal_name),
            id: id.and_then(normal_code),
            birth_date: birth_date.and_then(normal_code),
        }
    }

    /// How many things are known of them.
    pub(super) fn known(&self) -> usize {
        [&self.name, &self.id, &self.birth_date]
            .into_iter()
            .flatten()
            .count()
    }

    /// Whether something is said of both, and is the same.
    pub(super) fn shares(&self, other: &Self) -> bool {
        let equal = |a: &Option<String>, b: &Option<String>| differ(a, b) == Some(false);
        equal(&self.name, &other.name)
            || equal(&self.id, &other.id)
            || equal(&self.birth_date, &other.birth_date)
    }

    pub(super) fn compare(&self, other: &Self) -> Match {
        let name = differ(&self.name, &other.name);
        let id = differ(&self.id, &other.id);
        let birth = differ(&self.birth_date, &other.birth_date);
        if let (Some(a), Some(b), Some(true)) = (&self.name, &other.name, name) {
            // "Wang" and its Chinese form cannot be told equal or different.
            let incomparable = script(a) != script(b);
            if incomparable || extends(a, b) {
                // It may be one person, unless something else says otherwise.
                return match (id, birth) {
                    (Some(false), Some(false)) if incomparable => Match::Same,
                    (Some(false), _) => Match::Unclear,
                    (_, Some(true)) => Match::Different,
                    _ => Match::Unclear,
                };
            }
        }
        let differing = [name, id, birth]
            .iter()
            .filter(|field| **field == Some(true))
            .count();
        let agreeing = [name, id, birth]
            .iter()
            .filter(|field| **field == Some(false))
            .count();
        match (differing, agreeing) {
            (0, _) => Match::Same,
            // Each hospital has its own patient numbers.
            (1, 2) if id == Some(true) => Match::Same,
            (1, 0) | (2.., _) => Match::Different,
            _ => Match::Unclear,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Identities {
    people: BTreeSet<Person>,
    accession_numbers: BTreeSet<String>,
    worst: OnceCell<Match>,
}

impl Identities {
    pub(super) fn add(&mut self, person: Person, accession_number: Option<&str>) {
        self.worst.take();
        if self.people.len() < MAX_COMPARED {
            self.people.insert(person);
        }
        // Only whether there are several matters.
        if self.accession_numbers.len() < 2 {
            self.accession_numbers
                .extend(accession_number.and_then(normal_code));
        }
    }

    /// Adds the people of another study.
    pub(super) fn add_people(&mut self, other: &Self) {
        for person in &other.people {
            self.add(person.clone(), None);
        }
    }

    /// The most different pair within this set.
    pub(super) fn worst(&self) -> Match {
        *self.worst.get_or_init(|| {
            let mut worst = Match::Same;
            for (index, a) in self.people.iter().enumerate() {
                for b in self.people.iter().skip(index + 1) {
                    worst = worst.max(a.compare(b));
                    if worst == Match::Different {
                        return worst;
                    }
                }
            }
            worst
        })
    }

    /// Names of the fields with more than one value.
    pub(super) fn differing_fields(&self) -> Vec<&'static str> {
        let several = |field: fn(&Person) -> &Option<String>| {
            self.people
                .iter()
                .filter_map(|person| field(person).as_ref())
                .collect::<BTreeSet<_>>()
                .len()
                > 1
        };
        [
            ("patient_name", several(|person| &person.name)),
            ("patient_id", several(|person| &person.id)),
            ("patient_birth_date", several(|person| &person.birth_date)),
            ("accession_number", self.accession_numbers.len() > 1),
        ]
        .into_iter()
        .filter_map(|(field, differs)| differs.then_some(field))
        .collect()
    }
}

pub(super) fn field_label(lang: Language, field: &str) -> &'static str {
    let texts = &lang.texts().findings;
    match field {
        "patient_name" => texts.patient_name,
        "patient_id" => texts.patient_id,
        "patient_birth_date" => texts.birth_date,
        _ => texts.accession_number,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str, id: &str, birth_date: &str) -> Person {
        Person::new(Some(name), Some(id), Some(birth_date))
    }

    #[test]
    fn names_in_two_scripts_are_not_two_patients() {
        let latin = person("Wang^Xiao", "1", "19800101");
        for (name, id, birth_date, expected) in [
            ("王^小", "1", "19800101", Match::Same),
            ("王^小", "2", "19800101", Match::Unclear),
            ("王^小", "2", "", Match::Unclear),
            ("王^小", "1", "", Match::Unclear),
            ("王^小", "", "19800101", Match::Unclear),
            ("王^小", "", "", Match::Unclear),
            ("\u{E0CD}\u{E0F5}", "", "", Match::Unclear),
            ("王^小", "2", "19900101", Match::Different),
        ] {
            let other = person(name, id, birth_date);
            assert_eq!(latin.compare(&other), expected, "{name:?} {id:?}");
            assert_eq!(other.compare(&latin), expected, "{name:?} {id:?}");
        }
        assert_eq!(
            person("王^小", "", "").compare(&person("李^大", "", "")),
            Match::Different
        );
        assert_eq!(
            person("\u{E0CD}\u{E0F5}", "", "").compare(&person("\u{E0CD}\u{E0F6}", "", "")),
            Match::Different
        );
    }

    #[test]
    fn spelling_is_not_another_patient() {
        let base = person("García López^Ana", "123", "19800101");
        for (name, id, birth_date, expected) in [
            ("GARCIA LOPEZ^ANA^^", "123", "19800101", Match::Same),
            ("Ana García López", " 123 ", "", Match::Same),
            ("García López^Ana", "HOSP-9", "19800101", Match::Same),
            ("Garci\u{301}a Lo\u{301}pez^Ana", "123", "", Match::Same),
            ("García^Ana", "123", "19800101", Match::Unclear),
            ("García^Ana", "", "", Match::Unclear),
            ("García^Ana", "456", "19800101", Match::Unclear),
            ("García^Ana", "456", "19700101", Match::Different),
            ("García^Eva", "", "", Match::Different),
            ("García López^Ana", "123", "19810101", Match::Unclear),
            ("Pérez^Luis", "456", "19800101", Match::Different),
            ("Pérez^Luis", "123", "19700101", Match::Different),
            ("", "456", "", Match::Different),
            ("", "", "", Match::Same),
        ] {
            let other = person(name, id, birth_date);
            assert_eq!(base.compare(&other), expected, "{name:?} {id:?}");
            assert_eq!(other.compare(&base), expected, "{name:?} {id:?}");
        }
    }
}
