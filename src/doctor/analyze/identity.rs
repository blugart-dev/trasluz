//! Compares who the images belong to, without ever printing it.

use std::collections::BTreeSet;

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

/// More distinct identities than this are compared only among the first ones;
/// by then the answer is already known.
const MAX_COMPARED: usize = 200;

fn fold(ch: char) -> char {
    match ch.to_uppercase().next().unwrap_or(ch) {
        'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' => 'A',
        'É' | 'È' | 'Ê' | 'Ë' => 'E',
        'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
        'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' => 'O',
        'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
        'Ñ' => 'N',
        'Ç' => 'C',
        upper => upper,
    }
}

fn normal_name(text: &str) -> Option<String> {
    // Only the first of the alphabetic=ideographic=phonetic groups.
    let first = text.split('=').next().unwrap_or("");
    let folded: String = first.chars().map(fold).collect();
    let mut words: Vec<&str> = folded
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    words.sort_unstable();
    (!words.is_empty()).then(|| words.join(" "))
}

fn normal_code(text: &str) -> Option<String> {
    let trimmed = text.trim().to_uppercase();
    (!trimmed.is_empty()).then_some(trimmed)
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

    pub(super) fn compare(&self, other: &Self) -> Match {
        let name = differ(&self.name, &other.name);
        let id = differ(&self.id, &other.id);
        let birth = differ(&self.birth_date, &other.birth_date);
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
    pub(super) people: BTreeSet<Person>,
    accession_numbers: BTreeSet<String>,
}

impl Identities {
    pub(super) fn add(&mut self, person: Person, accession_number: Option<&str>) {
        self.people.insert(person);
        self.accession_numbers
            .extend(accession_number.and_then(normal_code));
    }

    /// The most different pair within this set.
    pub(super) fn worst(&self) -> Match {
        let people: Vec<&Person> = self.people.iter().take(MAX_COMPARED).collect();
        people
            .iter()
            .enumerate()
            .flat_map(|(index, a)| people[index + 1..].iter().map(move |b| a.compare(b)))
            .max()
            .unwrap_or(Match::Same)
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
    match field {
        "patient_name" => lang.pick("nombre", "patient name"),
        "patient_id" => lang.pick("número de paciente", "patient ID"),
        "patient_birth_date" => lang.pick("fecha de nacimiento", "date of birth"),
        _ => lang.pick("número de petición", "accession number"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str, id: &str, birth_date: &str) -> Person {
        Person::new(Some(name), Some(id), Some(birth_date))
    }

    #[test]
    fn spelling_is_not_another_patient() {
        let base = person("García López^Ana", "123", "19800101");
        for (name, id, birth_date, expected) in [
            ("GARCIA LOPEZ^ANA^^", "123", "19800101", Match::Same),
            ("Ana García López", " 123 ", "", Match::Same),
            ("García López^Ana", "HOSP-9", "19800101", Match::Same),
            ("García^Ana", "123", "19800101", Match::Unclear),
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
