//! Whose each series is, as a number: the images of two people must not be
//! taken for those of one. Names never leave [`Person`].

use std::collections::{BTreeMap, BTreeSet};

use super::identity::{MAX_COMPARED, Match, Person};
use crate::doctor::{Language, PatientReport};

/// What the files of a series say about whose it is.
pub(super) struct Claim<'a> {
    pub(super) study: Option<&'a str>,
    pub(super) first_file: usize,
    pub(super) people: &'a BTreeSet<Person>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    /// Set of people who are the same one.
    One(usize),
    NotStated,
    Several,
}

/// The people of a copy, in sets of those who are the same one.
struct Sets<'a> {
    people: Vec<&'a Person>,
    place: BTreeMap<&'a Person, usize>,
    /// The set of each of them.
    set: Vec<usize>,
    /// How each pair compares; empty if there are too many to compare.
    pairs: Vec<Vec<Match>>,
}

impl<'a> Sets<'a> {
    fn new(claims: &[&Claim<'a>]) -> Self {
        let mut place = BTreeMap::new();
        let mut people: Vec<&Person> = Vec::new();
        for person in claims.iter().flat_map(|claim| claim.people) {
            if person.known() > 0 && !place.contains_key(person) {
                place.insert(person, people.len());
                people.push(person);
            }
        }
        let mut sets = Self {
            set: (0..people.len()).collect(),
            pairs: Vec::new(),
            people,
            place,
        };
        if sets.people.len() <= MAX_COMPARED {
            let row = |a: &&Person| sets.people.iter().map(|b| a.compare(b)).collect();
            sets.pairs = sets.people.iter().map(row).collect();
            sets.join_the_same();
            for claim in claims {
                sets.join_doubtful(&sets.of(claim));
            }
            // A study is of one person, unless something says otherwise.
            for together in studies(claims, &sets).values() {
                sets.join_doubtful(together);
            }
        }
        sets
    }

    /// Who says less joins who says more, if there is only one they can be.
    fn join_the_same(&mut self) {
        let mut order: Vec<usize> = (0..self.people.len()).collect();
        order.sort_by_key(|&at| usize::MAX - self.people[at].known());
        let mut found: Vec<Vec<usize>> = Vec::new();
        for at in order {
            let fits = |set: &&mut Vec<usize>| {
                set.iter().all(|&other| self.pairs[at][other] == Match::Same)
                    // A name alone and a number alone do not contradict each
                    // other, but nothing says that they go together.
                    && set.iter().any(|&other| self.people[at].shares(self.people[other]))
            };
            let mut places = found.iter_mut().filter(fits);
            match (places.next(), places.next()) {
                (Some(only), None) => only.push(at),
                _ => found.push(vec![at]),
            }
        }
        for (number, set) in found.iter().enumerate() {
            for &at in set {
                self.set[at] = number;
            }
        }
    }

    /// Joins these sets, unless someone in them is surely another person.
    fn join_doubtful(&mut self, sets: &BTreeSet<usize>) {
        let Some(first) = sets.first().filter(|_| sets.len() > 1) else {
            return;
        };
        let members = self.members(|set| sets.contains(&set));
        if !self.any_different(&members, &members) {
            for at in members {
                self.set[at] = *first;
            }
        }
    }

    fn members(&self, wanted: impl Fn(usize) -> bool) -> Vec<usize> {
        (0..self.set.len())
            .filter(|&at| wanted(self.set[at]))
            .collect()
    }

    fn any_different(&self, some: &[usize], others: &[usize]) -> bool {
        some.iter()
            .any(|&a| others.iter().any(|&b| self.pairs[a][b] == Match::Different))
    }

    /// The people of a series; none if its files do not say it.
    fn of(&self, claim: &Claim<'_>) -> BTreeSet<usize> {
        claim
            .people
            .iter()
            .filter_map(|person| self.place.get(person))
            .map(|&at| self.set[at])
            .collect()
    }
}

/// The people of each study with a name of its own.
fn studies<'a>(claims: &[&Claim<'a>], sets: &Sets<'_>) -> BTreeMap<&'a str, BTreeSet<usize>> {
    let mut found: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for claim in claims {
        if let Some(study) = claim.study {
            found.entry(study).or_default().extend(sets.of(claim));
        }
    }
    found
}

/// The patients of a copy, and the number of the one of each claim. Without
/// anything to tell apart, there are none.
pub(super) fn tell_apart(
    claims: &[Claim<'_>],
    lang: Language,
) -> (Vec<PatientReport>, Vec<Option<usize>>) {
    let mut in_order: Vec<&Claim<'_>> = claims.iter().collect();
    in_order.sort_by_key(|claim| claim.first_file);
    let sets = Sets::new(&in_order);
    let studies = studies(&in_order, &sets);
    let owner = |claim: &Claim<'_>| {
        let mut people = sets.of(claim);
        // The others of its study say whose it is.
        if people.is_empty()
            && let Some(study) = claim.study
            && studies[study].len() == 1
        {
            people.clone_from(&studies[study]);
        }
        match (people.first(), people.len()) {
            (None, _) => Owner::NotStated,
            (Some(only), 1) => Owner::One(*only),
            _ => Owner::Several,
        }
    };
    let mut seen = BTreeSet::new();
    let mut owners: Vec<Owner> = in_order
        .iter()
        .map(|claim| owner(claim))
        .filter(|owner| seen.insert(*owner))
        .collect();
    if owners.len() < 2 && owners != [Owner::Several] {
        return (Vec::new(), vec![None; claims.len()]);
    }
    // People go first.
    owners.sort_by_key(|owner| match owner {
        Owner::One(_) => 0,
        Owner::NotStated => 1,
        Owner::Several => 2,
    });
    let words = &lang.texts().words;
    let reports = owners
        .iter()
        .enumerate()
        .map(|(index, owner)| {
            let number = index + 1;
            let (kind_code, label) = match owner {
                Owner::One(set) => {
                    let label = match who_may_be(&sets, &owners[..index], *set) {
                        Some(other) => (words.maybe_same_patient)(
                            &number.to_string(),
                            &(other + 1).to_string(),
                        ),
                        None => (words.patient)(&number.to_string()),
                    };
                    ("patient", label)
                }
                Owner::NotStated => ("not_stated", words.patient_not_stated.to_string()),
                Owner::Several => ("several", words.several_patients.to_string()),
            };
            PatientReport {
                number,
                kind_code,
                label,
            }
        })
        .collect();
    let numbers: BTreeMap<Owner, usize> = owners.iter().copied().zip(1..).collect();
    let of_claims = claims
        .iter()
        .map(|claim| numbers.get(&owner(claim)).copied())
        .collect();
    (reports, of_claims)
}

/// The first of the others that may be the same person.
fn who_may_be(sets: &Sets<'_>, others: &[Owner], set: usize) -> Option<usize> {
    if sets.pairs.is_empty() {
        return None;
    }
    let own = sets.members(|one| one == set);
    others.iter().position(|other| {
        matches!(other, Owner::One(other)
            if !sets.any_different(&own, &sets.members(|one| one == *other)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Study and, for each person in the series, name, number and birth date.
    type Series<'a> = (&'a str, &'a [(&'a str, &'a str, &'a str)]);

    fn told_apart(series: &[Series<'_>]) -> (Vec<String>, Vec<usize>) {
        let people: Vec<BTreeSet<Person>> = series
            .iter()
            .map(|(_, people)| {
                let person = |(name, id, birth): &(&str, &str, &str)| {
                    Person::new(Some(name), Some(id), Some(birth))
                };
                people.iter().map(person).collect()
            })
            .collect();
        let claims: Vec<Claim<'_>> = series
            .iter()
            .zip(&people)
            .enumerate()
            .map(|(first_file, ((study, _), people))| Claim {
                study: (!study.is_empty()).then_some(*study),
                first_file,
                people,
            })
            .collect();
        let (reports, numbers) = tell_apart(&claims, Language::En);
        let labels = reports.into_iter().map(|report| report.label).collect();
        let numbers = numbers.into_iter().map(|one| one.unwrap_or(0)).collect();
        (labels, numbers)
    }

    const ANA: (&str, &str, &str) = ("García López^Ana", "1", "19800101");
    const LUIS: (&str, &str, &str) = ("Pérez^Luis", "2", "19500505");

    #[test]
    fn one_person_written_in_many_ways_is_one() {
        for other in [
            ("GARCIA LOPEZ^ANA", "1", ""),
            ("GARCIA LOPEZ^ANA", "HOSP-9", "19800101"),
            ("", "1", ""),
        ] {
            let (labels, numbers) = told_apart(&[("a", &[ANA]), ("b", &[other])]);
            assert!(labels.is_empty(), "{labels:?}");
            assert_eq!(numbers, [0, 0]);
        }
    }

    #[test]
    fn two_people_are_two_whatever_the_order() {
        let (labels, numbers) =
            told_apart(&[("a", &[LUIS]), ("b", &[ANA]), ("c", &[LUIS]), ("b", &[ANA])]);
        assert_eq!(labels, ["Patient 1", "Patient 2"]);
        assert_eq!(numbers, [1, 2, 1, 2]);
    }

    #[test]
    fn a_doubt_joins_only_what_is_of_one_study() {
        let shorter = ("García^Ana", "", "");
        let (labels, numbers) = told_apart(&[("a", &[ANA]), ("b", &[shorter])]);
        assert_eq!(
            labels,
            [
                "Patient 1",
                "Patient 2 (may be the same person as patient 1)"
            ]
        );
        assert_eq!(numbers, [1, 2]);
        let (labels, _) = told_apart(&[("a", &[ANA]), ("a", &[shorter])]);
        assert!(labels.is_empty(), "{labels:?}");
        // Studies without a name are not one study.
        let (labels, _) = told_apart(&[("", &[ANA]), ("", &[shorter])]);
        assert_eq!(labels.len(), 2);
        // Nor is it hers if it may be of two people.
        let (labels, numbers) = told_apart(&[
            ("a", &[("García^Ana", "1", "")]),
            ("b", &[("García^Ana", "2", "")]),
            ("c", &[("García^Ana", "", "")]),
        ]);
        assert_eq!(numbers, [1, 2, 3], "{labels:?}");
    }

    /// A number without a name and a name without a number say nothing of each
    /// other.
    #[test]
    fn nothing_in_common_is_not_the_same() {
        let (labels, numbers) =
            told_apart(&[("a", &[("García^Ana", "", "")]), ("b", &[("", "7", "")])]);
        assert_eq!(numbers, [1, 2]);
        assert!(labels[1].contains("may be the same"), "{labels:?}");
    }

    #[test]
    fn what_is_not_said_is_not_guessed() {
        let nobody = ("", "", "");
        let (labels, numbers) = told_apart(&[("a", &[nobody]), ("b", &[ANA]), ("c", &[LUIS, ANA])]);
        assert_eq!(
            labels,
            [
                "Patient 1",
                "Patient not stated",
                "Images of more than one patient"
            ]
        );
        assert_eq!(numbers, [2, 1, 3]);
        // In a study of one person, it is of that person.
        assert!(told_apart(&[("a", &[nobody]), ("a", &[ANA])]).0.is_empty());
        // In one of two, it is not known.
        let (_, numbers) = told_apart(&[("a", &[nobody]), ("a", &[ANA]), ("a", &[LUIS])]);
        assert_eq!(numbers, [3, 1, 2]);
        // Two people in the only series there is must be said too.
        let (labels, numbers) = told_apart(&[("a", &[ANA, LUIS])]);
        assert_eq!(labels, ["Images of more than one patient"]);
        assert_eq!(numbers, [1]);
        // And nothing when nobody is named.
        assert!(told_apart(&[("a", &[nobody]), ("b", &[])]).0.is_empty());
    }

    /// More than can be compared one by one.
    #[test]
    fn a_crowd_does_not_take_for_ever() {
        let names: Vec<String> = (0..5000).map(|n| format!("P{n}")).collect();
        let people: Vec<[(&str, &str, &str); 1]> =
            names.iter().map(|name| [(name.as_str(), "", "")]).collect();
        let series: Vec<Series<'_>> = people.iter().map(|one| ("a", &one[..])).collect();
        let start = std::time::Instant::now();
        let (labels, numbers) = told_apart(&series);
        assert_eq!(labels.len(), 5000);
        assert_eq!(numbers[4999], 5000);
        assert!(start.elapsed().as_secs() < 20);
    }
}
