//! Compares who the images belong to, without ever printing it. The check and
//! what makes volumes tell people apart with this same comparison.

use std::cell::OnceCell;
use std::collections::BTreeSet;

use crate::dicom::{DicomImage, DicomSummary, is_unknown_character};
use crate::i18n::Language;

/// Identity of one image, normalised so that spelling differences between
/// machines ("García^Ana", "GARCIA ANA") do not look like two people.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Person {
    name: Option<String>,
    /// The same name in characters, when `name` is in letters.
    characters: Option<String>,
    /// Whether the name only fills the place of one: "Anonymous".
    nameless: bool,
    id: Option<String>,
    birth_date: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Match {
    Same,
    /// Something differs, but it may well be one person.
    Unclear,
    Different,
}

/// More distinct identities than this are not even kept: by then the answer
/// is already known.
pub(crate) const MAX_COMPARED: usize = 200;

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

/// Words that programs and hospitals write when they take a name out.
const FILLING: [&str; 36] = [
    "ANON",
    "ANONIMA",
    "ANONIMIZADA",
    "ANONIMIZADO",
    "ANONIMIZZATA",
    "ANONIMIZZATO",
    "ANONIMO",
    "ANONYM",
    "ANONYME",
    "ANONYMISE",
    "ANONYMISED",
    "ANONYMISIERT",
    "ANONYMIZED",
    "ANONYMOUS",
    "DEIDENTIFIED",
    "DESCONHECIDA",
    "DESCONHECIDO",
    "DESCONOCIDA",
    "DESCONOCIDO",
    "INCONNU",
    "INCONNUE",
    "NONAME",
    "NONE",
    "NULL",
    "PACIENTE",
    "PATIENT",
    "PATIENTID",
    "PATIENTNAME",
    "PAZIENTE",
    "REDACTED",
    "REMOVED",
    "SCONOSCIUTA",
    "SCONOSCIUTO",
    "UNBEKANNT",
    "UNKNOWN",
    "UNNAMED",
];

/// Whether a normal name or number says nothing of anyone.
fn is_filling(text: &str) -> bool {
    // The words are in order.
    matches!(text, "DE IDENTIFIED" | "NAME NO")
        || text.chars().all(|ch| matches!(ch, 'X' | '0' | ' '))
        || text.split(' ').all(|word| FILLING.contains(&word))
}

/// The name in letters and in characters, if it has both.
fn normal_names(text: &str) -> (Option<String>, Option<String>) {
    // The groups are alphabetic=ideographic=phonetic; any may be empty.
    let mut groups = text.split('=').map(normal_name);
    match groups.next().flatten() {
        Some(name) => (Some(name), groups.next().flatten()),
        None => (groups.flatten().next(), None),
    }
}

fn normal_name(text: &str) -> Option<String> {
    let folded: String = text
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

/// A patient number, unless it is one that everybody has.
fn normal_id(text: &str) -> Option<String> {
    normal_code(text).filter(|_| !normal_name(text).is_some_and(|text| is_filling(&text)))
}

/// A birth date, unless it is one that programs write to say nothing.
fn normal_date(text: &str) -> Option<String> {
    normal_code(text).filter(|date| {
        let digits: String = date.chars().filter(char::is_ascii_digit).collect();
        !matches!(digits.as_str(), "00010101" | "18000101" | "19000101")
            && !digits.chars().all(|digit| digit == '0')
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    /// How a Japanese name sounds.
    Kana,
    Other,
    /// Written in a character set that Trasluz does not know.
    Unknown,
}

fn script(name: &str) -> Script {
    if name.chars().any(is_unknown_character) {
        Script::Unknown
    } else if name.chars().all(|ch| ch < '\u{250}') {
        Script::Latin
    } else if name
        .chars()
        .all(|ch| matches!(ch, ' ' | '\u{3040}'..='\u{30FF}' | '\u{FF66}'..='\u{FF9F}'))
    {
        Script::Kana
    } else {
        Script::Other
    }
}

/// Whether one name has all the words of the other, as when a hospital
/// leaves out the second surname.
fn extends(a: &str, b: &str) -> bool {
    fn words(name: &str) -> BTreeSet<&str> {
        name.split(' ').collect()
    }
    let (a, b) = (words(a), words(b));
    a.is_subset(&b) || b.is_subset(&a)
}

/// How two names compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Likeness {
    Same,
    /// "Wang" and its Chinese form cannot be told equal or different, nor two
    /// names in characters that are written with the same letters.
    Incomparable,
    /// One has all the words of the other.
    Longer,
    Other,
}

fn differ(a: &Option<String>, b: &Option<String>) -> Option<bool> {
    Some(a.as_ref()? != b.as_ref()?)
}

impl Person {
    pub(crate) fn new(name: Option<&str>, id: Option<&str>, birth_date: Option<&str>) -> Self {
        let (mut name, mut characters) = name.map(normal_names).unwrap_or_default();
        let filled = name.as_deref().is_some_and(is_filling);
        if filled {
            name = characters.take();
        }
        Self {
            nameless: filled && name.is_none(),
            name,
            characters,
            id: id.and_then(normal_id),
            birth_date: birth_date.and_then(normal_date),
        }
    }

    /// How many things are known of them.
    pub(crate) fn known(&self) -> usize {
        [&self.name, &self.id, &self.birth_date]
            .into_iter()
            .flatten()
            .count()
    }

    /// Whether there is something that few others have: many people were born
    /// on the same day.
    pub(crate) fn is_someone(&self) -> bool {
        self.name.is_some() || self.id.is_some()
    }

    /// Whether the name or the number is said of both, and is the same.
    pub(crate) fn shares(&self, other: &Self) -> bool {
        self.names(other) == Some(Likeness::Same) || differ(&self.id, &other.id) == Some(false)
    }

    /// Whether the other says all that this one does, in the same way.
    pub(crate) fn is_within(&self, other: &Self) -> bool {
        [
            (&self.name, &other.name),
            (&self.characters, &other.characters),
            (&self.id, &other.id),
            (&self.birth_date, &other.birth_date),
        ]
        .into_iter()
        .all(|(own, theirs)| own.is_none() || own == theirs)
    }

    /// Names of the fields that both say and do not agree.
    pub(crate) fn fields_apart(&self, other: &Self) -> [Option<&'static str>; 3] {
        let names = self.names(other).map(|names| names != Likeness::Same);
        [
            ("patient_name", names),
            ("patient_id", differ(&self.id, &other.id)),
            (
                "patient_birth_date",
                differ(&self.birth_date, &other.birth_date),
            ),
        ]
        .map(|(field, apart)| (apart == Some(true)).then_some(field))
    }

    /// How the names compare, if both are known.
    fn names(&self, other: &Self) -> Option<Likeness> {
        let (a, b) = (self.name.as_ref()?, other.name.as_ref()?);
        let characters = differ(&self.characters, &other.characters);
        Some(if a == b {
            match characters {
                Some(true) => Likeness::Incomparable,
                _ => Likeness::Same,
            }
        } else if self.characters.as_ref() == Some(b) || other.characters.as_ref() == Some(a) {
            Likeness::Same
        } else if characters == Some(false) || script(a) != script(b) {
            Likeness::Incomparable
        } else if extends(a, b) {
            Likeness::Longer
        } else {
            Likeness::Other
        })
    }

    pub(crate) fn compare(&self, other: &Self) -> Match {
        let names = self.names(other);
        let id = differ(&self.id, &other.id);
        let birth = differ(&self.birth_date, &other.birth_date);
        if let Some(names @ (Likeness::Incomparable | Likeness::Longer)) = names {
            // It may be one person, unless something else says otherwise.
            return match (id, birth) {
                (Some(false), Some(false)) if names == Likeness::Incomparable => Match::Same,
                (Some(false), _) => Match::Unclear,
                (_, Some(true)) => Match::Different,
                _ => Match::Unclear,
            };
        }
        let name = names.map(|names| names == Likeness::Other);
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
            // Who takes the names out may also give new numbers.
            (1, 0) if self.nameless && other.nameless => Match::Unclear,
            (1, 0) | (2.., _) => Match::Different,
            // Also when only the number differs. Each hospital has its own,
            // but it may be all that tells two people apart.
            _ => Match::Unclear,
        }
    }
}

impl From<&DicomImage> for Person {
    fn from(image: &DicomImage) -> Self {
        Self::new(
            image.patient_name.as_deref(),
            image.patient_id.as_deref(),
            image.patient_birth_date.as_deref(),
        )
    }
}

impl From<&DicomSummary> for Person {
    fn from(summary: &DicomSummary) -> Self {
        Self::new(
            summary.patient_name.as_deref(),
            summary.patient_id.as_deref(),
            summary.patient_birth_date.as_deref(),
        )
    }
}

#[derive(Debug, Default)]
pub(crate) struct Identities {
    people: BTreeSet<Person>,
    accession_numbers: BTreeSet<String>,
    worst: OnceCell<Match>,
}

impl Identities {
    pub(crate) fn add(&mut self, person: Person, accession_number: Option<&str>) {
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
    pub(crate) fn add_people(&mut self, other: &Self) {
        for person in &other.people {
            self.add(person.clone(), None);
        }
    }

    pub(crate) fn people(&self) -> impl Iterator<Item = &Person> {
        self.people.iter()
    }

    /// Whether there may be more people than those that are kept.
    pub(crate) fn is_full(&self) -> bool {
        self.people.len() >= MAX_COMPARED
    }

    /// The most different pair within this set.
    pub(crate) fn worst(&self) -> Match {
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
    pub(crate) fn differing_fields(&self) -> Vec<&'static str> {
        let several = |field: fn(&Person) -> &Option<String>| {
            self.people
                .iter()
                .filter_map(|person| field(person).as_ref())
                .collect::<BTreeSet<_>>()
                .len()
                > 1
        };
        [
            (
                "patient_name",
                several(|person| &person.name) || several(|person| &person.characters),
            ),
            ("patient_id", several(|person| &person.id)),
            ("patient_birth_date", several(|person| &person.birth_date)),
            ("accession_number", self.accession_numbers.len() > 1),
        ]
        .into_iter()
        .filter_map(|(field, differs)| differs.then_some(field))
        .collect()
    }
}

pub(crate) fn field_label(lang: Language, field: &str) -> &'static str {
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
            ("García López^Ana", "HOSP-9", "19800101", Match::Unclear),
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

    #[test]
    fn what_fills_a_place_says_nothing() {
        for (name, id, birth_date) in [
            ("Anonymous", "", ""),
            ("ANONYMOUS^PATIENT", "0000", "19000101"),
            ("No^Name", "anon", "00000000"),
            ("De-identified", "XXXX", "1900.01.01"),
            ("Anónimo", "Anonymous", ""),
        ] {
            assert_eq!(person(name, id, birth_date).known(), 0, "{name:?}");
        }
        // These do say something.
        for name in ["Patient^Lucy", "ANON-17", "Name3", "X^Malcolm"] {
            assert_eq!(person(name, "", "").known(), 1, "{name:?}");
        }
        assert_eq!(person("", "A-0", "19700101").known(), 2);

        let base = person("Anonymous", "P1", "19500505");
        for (name, id, birth_date, expected) in [
            ("ANON", "P1", "19000101", Match::Same),
            ("Anonymous", "P2", "", Match::Unclear),
            ("Anonymous", "P2", "19500505", Match::Unclear),
            ("Anonymous", "", "19600606", Match::Unclear),
            ("Anonymous", "P2", "19600606", Match::Different),
            ("García^Ana", "P1", "", Match::Same),
            ("García^Ana", "P2", "", Match::Different),
        ] {
            let other = person(name, id, birth_date);
            assert_eq!(base.compare(&other), expected, "{name:?} {id:?}");
            assert_eq!(other.compare(&base), expected, "{name:?} {id:?}");
        }
    }

    #[test]
    fn a_name_may_be_in_letters_and_in_characters() {
        let both = person("Wang^Xiao=王^小", "", "");
        for (name, expected, shares) in [
            ("Wang^Xiao=王^小", Match::Same, true),
            ("Wang^Xiao", Match::Same, true),
            ("=王^小", Match::Same, true),
            ("王^小", Match::Same, true),
            ("Wang^Xiao=王^晓", Match::Unclear, false),
            ("Wong^Siu=王^小", Match::Unclear, false),
            ("=王^晓", Match::Unclear, false),
            ("Li^Da=李^大", Match::Different, false),
        ] {
            let other = person(name, "", "");
            for (a, b) in [(&both, &other), (&other, &both)] {
                assert_eq!(a.compare(b), expected, "{name:?}");
                assert_eq!(a.shares(b), shares, "{name:?}");
            }
        }
        for (a, b, expected) in [
            // How it is written and how it sounds, and two that sound different.
            ("=王^小", "==おう^しょう", Match::Unclear),
            ("==おう^しょう", "==すずき^はな", Match::Different),
            // A name behind one that says nothing.
            ("Anonymous=王^小", "=王^小", Match::Same),
            ("Anonymous=王^小", "=李^大", Match::Different),
        ] {
            assert_eq!(
                person(a, "", "").compare(&person(b, "", "")),
                expected,
                "{a}"
            );
        }
    }
}
