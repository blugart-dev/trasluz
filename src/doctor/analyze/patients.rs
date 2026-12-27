//! Whose each series is, as a number: the images of two people must not be
//! taken for those of one. Names never leave [`Person`].
//!
//! A study is of one person, so its doubts are settled inside it. Between
//! studies only those who are surely the same are put together, and a doubt is
//! told.

use std::collections::{BTreeMap, BTreeSet};

use crate::doctor::{Language, PatientReport};
use crate::identity::{MAX_COMPARED, Match, Person};

/// A doubt about more people than this does not name them.
const MAX_NAMED: usize = 3;

/// What the files of a series say about whose it is.
pub(super) struct Claim<'a> {
    pub(super) study: Option<&'a str>,
    pub(super) first_file: usize,
    pub(super) people: &'a BTreeSet<Person>,
}

/// Where a series is: its study or, if the files do not say it, itself.
type Home<'a> = (Option<&'a str>, usize);

impl<'a> Claim<'a> {
    fn home(&self) -> Home<'a> {
        match self.study {
            Some(study) => (Some(study), 0),
            None => (None, self.first_file),
        }
    }
}

/// The patients of a copy.
pub(super) struct Told {
    /// Empty without anything to tell apart.
    pub(super) patients: Vec<PatientReport>,
    /// The number of the one of each claim.
    pub(super) of_claims: Vec<Option<usize>>,
    /// Whether two of them may be the same person, or nobody says who one is.
    pub(super) doubt: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    /// Set of people who are the same one.
    One(usize),
    NotStated,
    Several,
}

/// How two go together.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Link {
    /// Surely one person.
    Sure,
    /// Nothing is against it, but nothing says it either.
    Possible,
    /// Two people, or it is not clear.
    Apart,
}

/// Puts together those who are surely the same, and says the group of each.
/// Who may be either of two who are apart is left alone.
fn join_the_same(count: usize, link: impl Fn(usize, usize) -> Link) -> Vec<usize> {
    let row = |a| (0..count).map(|b| link(a, b)).collect();
    let links: Vec<Vec<Link>> = (0..count).map(row).collect();
    let any_apart = |some: &[usize]| {
        some.iter()
            .any(|&a| some.iter().any(|&b| links[a][b] == Link::Apart))
    };
    let near = |a: usize| (0..count).filter(move |&b| b != a);
    let near: Vec<Vec<usize>> = (0..count)
        .map(|a| near(a).filter(|&b| links[a][b] == Link::Sure).collect())
        .collect();
    let mut seen: Vec<bool> = near.iter().map(|near| any_apart(near)).collect();
    let mut group: Vec<usize> = (0..count).collect();
    for first in 0..count {
        if std::mem::replace(&mut seen[first], true) {
            continue;
        }
        let mut set = vec![first];
        let mut at = 0;
        while let Some(&one) = set.get(at) {
            for &other in &near[one] {
                if !std::mem::replace(&mut seen[other], true) {
                    set.push(other);
                }
            }
            at += 1;
        }
        // The two ends of a long chain may still be apart.
        if !any_apart(&set) {
            for one in set {
                group[one] = first;
            }
        }
    }
    group
}

/// The people of one study, in sets of those who are one there. Each of
/// `series` has the people of a series.
fn within(people: &[&Person], series: &[BTreeSet<usize>]) -> Vec<Vec<usize>> {
    let everyone: BTreeSet<usize> = series.iter().flatten().copied().collect();
    let all: Vec<usize> = everyone.iter().copied().collect();
    if all.len() > MAX_COMPARED {
        return all.into_iter().map(|one| vec![one]).collect();
    }
    let row = |a: &usize| {
        let compare = |b: &usize| people[*a].compare(people[*b]);
        all.iter().map(compare).collect()
    };
    let pairs: Vec<Vec<Match>> = all.iter().map(row).collect();
    let mut group = join_the_same(all.len(), |a, b| match pairs[a][b] {
        Match::Same if people[all[a]].shares(people[all[b]]) => Link::Sure,
        // A name alone and a number alone do not contradict each other, but
        // nothing says that they go together.
        Match::Same => Link::Possible,
        Match::Unclear | Match::Different => Link::Apart,
    });
    // A series and a study are of one person, unless someone in them is surely
    // another.
    for together in series.iter().chain([&everyone]) {
        let touched: BTreeSet<usize> = (0..all.len())
            .filter(|&at| together.contains(&all[at]))
            .map(|at| group[at])
            .collect();
        let Some(first) = touched.first().filter(|_| touched.len() > 1) else {
            continue;
        };
        let members: Vec<usize> = (0..all.len())
            .filter(|&at| touched.contains(&group[at]))
            .collect();
        let differ = |&a: &usize| members.iter().any(|&b| pairs[a][b] == Match::Different);
        if !members.iter().any(differ) {
            for at in &members {
                group[*at] = *first;
            }
        }
    }
    let mut sets: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (one, group) in all.into_iter().zip(group) {
        sets.entry(group).or_default().push(one);
    }
    sets.into_values().collect()
}

/// The people of a copy, in sets of those who are the same one.
struct Sets<'a> {
    people: Vec<&'a Person>,
    place: BTreeMap<&'a Person, usize>,
    /// Those who are one person in some study.
    units: Vec<Vec<usize>>,
    /// The unit of each person in each study.
    unit_of: BTreeMap<(Home<'a>, usize), usize>,
    /// The set of each unit.
    set: Vec<usize>,
    /// How each pair of people compares; empty if there are too many.
    pairs: Vec<Vec<Match>>,
}

impl<'a> Sets<'a> {
    fn new(claims: &[&Claim<'a>]) -> Self {
        let mut sets = Self {
            people: Vec::new(),
            place: BTreeMap::new(),
            units: Vec::new(),
            unit_of: BTreeMap::new(),
            set: Vec::new(),
            pairs: Vec::new(),
        };
        // In the order of the files, to number them in the same one.
        let mut homes: Vec<(Home<'a>, Vec<BTreeSet<usize>>)> = Vec::new();
        let mut home_at: BTreeMap<Home<'a>, usize> = BTreeMap::new();
        for claim in claims {
            let known = claim.people.iter().filter(|person| person.known() > 0);
            let people = known.map(|person| sets.number(person)).collect();
            let at = *home_at.entry(claim.home()).or_insert_with(|| {
                homes.push((claim.home(), Vec::new()));
                homes.len() - 1
            });
            homes[at].1.push(people);
        }
        let mut same_unit: BTreeMap<Vec<usize>, usize> = BTreeMap::new();
        for (home, series) in &homes {
            for unit in within(&sets.people, series) {
                let new = sets.units.len();
                // Who is told in the same way is the same, unless only the day
                // of birth is told.
                let at = match unit.iter().any(|&one| sets.people[one].is_someone()) {
                    true => *same_unit.entry(unit.clone()).or_insert(new),
                    false => new,
                };
                for &one in &unit {
                    sets.unit_of.insert((*home, one), at);
                }
                if at == new {
                    sets.units.push(unit);
                }
            }
        }
        sets.set = (0..sets.units.len()).collect();
        if sets.people.len().max(sets.units.len()) <= MAX_COMPARED {
            let row = |a: &&Person| sets.people.iter().map(|b| a.compare(b)).collect();
            sets.pairs = sets.people.iter().map(row).collect();
            sets.set = sets.join_between_studies();
        }
        sets
    }

    fn number(&mut self, person: &'a Person) -> usize {
        *self.place.entry(person).or_insert_with(|| {
            self.people.push(person);
            self.people.len() - 1
        })
    }

    fn join_between_studies(&self) -> Vec<usize> {
        // Pairs that some study says to be one person.
        let mut settled = vec![vec![false; self.people.len()]; self.people.len()];
        for unit in &self.units {
            for &a in unit {
                for &b in unit {
                    settled[a][b] = true;
                }
            }
        }
        join_the_same(self.units.len(), |u, v| {
            let mut sure = false;
            for &a in &self.units[u] {
                for &b in &self.units[v] {
                    match self.pairs[a][b] {
                        Match::Same => sure |= self.people[a].shares(self.people[b]),
                        _ if settled[a][b] => {}
                        _ => return Link::Apart,
                    }
                }
            }
            if sure { Link::Sure } else { Link::Possible }
        })
    }

    /// The sets of a series; none if its files do not say whose it is.
    fn of(&self, claim: &Claim<'a>) -> BTreeSet<usize> {
        claim
            .people
            .iter()
            .filter_map(|person| self.place.get(person))
            .map(|&one| self.set[self.unit_of[&(claim.home(), one)]])
            .collect()
    }

    /// Whether nobody of one set is surely another person than one of the other.
    fn may_be_one(&self, a: usize, b: usize) -> bool {
        let members = |set: usize| {
            let units = self.units.iter().zip(&self.set);
            units
                .filter(move |(_, own)| **own == set)
                .flat_map(|(unit, _)| unit)
        };
        members(a).all(|&a| members(b).all(|&b| self.pairs[a][b] != Match::Different))
    }
}

/// The patients of a copy, and whose each claim is.
pub(super) fn tell_apart(claims: &[Claim<'_>], lang: Language) -> Told {
    let mut in_order: Vec<&Claim<'_>> = claims.iter().collect();
    in_order.sort_by_key(|claim| claim.first_file);
    let sets = Sets::new(&in_order);
    let mut studies: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for claim in claims {
        if let Some(study) = claim.study {
            studies.entry(study).or_default().extend(sets.of(claim));
        }
    }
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
    let nothing_to_tell = match owners.as_slice() {
        [] | [Owner::One(_)] => true,
        // Two studies that do not say whose they are may be of two people.
        [Owner::NotStated] => claims.iter().all(|claim| claim.study == claims[0].study),
        _ => false,
    };
    if nothing_to_tell {
        return Told {
            patients: Vec::new(),
            of_claims: vec![None; claims.len()],
            doubt: false,
        };
    }
    // People go first.
    owners.sort_by_key(|owner| match owner {
        Owner::One(_) => 0,
        Owner::NotStated => 1,
        Owner::Several => 2,
    });
    let words = &lang.texts().words;
    let mut doubt = false;
    let mut patients = Vec::new();
    for (index, owner) in owners.iter().enumerate() {
        let number = index + 1;
        let mut may_be = None;
        let (kind_code, label) = match owner {
            Owner::One(set) => {
                let others = who_may_be(&sets, &owners[..index], *set);
                let label = match others.as_deref() {
                    Some([]) => (words.patient)(&number.to_string()),
                    others => {
                        doubt = true;
                        maybe(lang, number, others.unwrap_or_default())
                    }
                };
                may_be = others;
                ("patient", label)
            }
            Owner::NotStated => {
                doubt = true;
                ("not_stated", words.patient_not_stated.to_string())
            }
            Owner::Several => ("several", words.several_patients.to_string()),
        };
        patients.push(PatientReport {
            number,
            kind_code,
            label,
            may_be,
        });
    }
    let numbers: BTreeMap<Owner, usize> = owners.iter().copied().zip(1..).collect();
    let of_claims = claims
        .iter()
        .map(|claim| numbers.get(&owner(claim)).copied())
        .collect();
    Told {
        patients,
        of_claims,
        doubt,
    }
}

/// The name of a patient who may be one of others.
fn maybe(lang: Language, number: usize, others: &[usize]) -> String {
    let words = &lang.texts().words;
    let number = number.to_string();
    if others.is_empty() || others.len() > MAX_NAMED {
        return (words.maybe_another)(&number);
    }
    let others: Vec<String> = others.iter().map(usize::to_string).collect();
    (words.maybe_same_patient)(&number, &lang.either(&others))
}

/// The numbers of those before who may be the same person. None when there are
/// too many people to compare them.
fn who_may_be(sets: &Sets<'_>, before: &[Owner], set: usize) -> Option<Vec<usize>> {
    if sets.pairs.is_empty() {
        return None;
    }
    let numbered = before.iter().zip(1..);
    let others = numbered
        .filter(|(other, _)| matches!(other, Owner::One(other) if sets.may_be_one(set, *other)))
        .map(|(_, number)| number);
    Some(others.collect())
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
        let told = tell_apart(&claims, Language::En);
        let labels: Vec<String> = told.patients.into_iter().map(|one| one.label).collect();
        let doubtful = |label: &String| label.contains("may be") || label.contains("not stated");
        assert_eq!(told.doubt, labels.iter().any(doubtful), "{labels:?}");
        let numbers = told.of_claims.into_iter();
        (labels, numbers.map(|one| one.unwrap_or(0)).collect())
    }

    const ANA: (&str, &str, &str) = ("García López^Ana", "1", "19800101");
    const LUIS: (&str, &str, &str) = ("Pérez^Luis", "2", "19500505");

    #[test]
    fn one_person_written_in_many_ways_is_one() {
        for other in [
            ("GARCIA LOPEZ^ANA", "1", ""),
            ("GARCIA LOPEZ^ANA", "", "19800101"),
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
        for doubtful in [
            ("García^Ana", "", ""),
            // Another hospital, or another person.
            ("García López^Ana", "HOSP-9", "19800101"),
        ] {
            let (labels, numbers) = told_apart(&[("a", &[ANA]), ("b", &[doubtful])]);
            assert_eq!(
                labels,
                [
                    "Patient 1",
                    "Patient 2 (may be the same person as patient 1)"
                ]
            );
            assert_eq!(numbers, [1, 2]);
            let (labels, _) = told_apart(&[("a", &[ANA]), ("a", &[doubtful])]);
            assert!(labels.is_empty(), "{labels:?}");
            // Studies without a name are not one study.
            let (labels, _) = told_apart(&[("", &[ANA]), ("", &[doubtful])]);
            assert_eq!(labels.len(), 2);
        }
    }

    /// Nor is it hers if it may be of two people, whatever the order and
    /// however much else is known.
    #[test]
    fn who_may_be_two_people_is_neither() {
        for third in [("García^Ana", "", ""), ("García^Ana", "", "19800101")] {
            let series: [Series<'_>; 3] = [
                ("a", &[("García^Ana", "1", "")]),
                ("b", &[("García^Ana", "2", "")]),
                ("c", &[third]),
            ];
            for order in [[0, 1, 2], [0, 2, 1], [2, 1, 0]] {
                let (labels, numbers) = told_apart(&order.map(|at| series[at]));
                assert_eq!(numbers, [1, 2, 3], "{labels:?}");
                assert_eq!(
                    labels[2],
                    "Patient 3 (may be the same person as patient 1 or 2)"
                );
            }
        }
        // Too many to name.
        let studies = ["1", "2", "3", "4", ""].map(|number| (number, [("García^Ana", number, "")]));
        let (labels, _) = told_apart(&studies.each_ref().map(|(study, one)| (*study, &one[..])));
        assert_eq!(
            labels[4],
            "Patient 5 (may be the same person as another one)"
        );
    }

    /// What one study says does not join the people of two.
    #[test]
    fn a_doubt_is_not_settled_through_a_third_one() {
        let short = ("García^Ana", "", "");
        let other = ("García^Ana", "2", "");
        let (labels, numbers) = told_apart(&[
            ("a", &[ANA]),
            ("a", &[short]),
            ("b", &[other]),
            ("a", &[ANA]),
        ]);
        assert_eq!(numbers, [1, 1, 2, 1]);
        assert_eq!(labels[1], "Patient 2 (may be the same person as patient 1)");
        // Nor if both have a series like that.
        let (_, numbers) = told_apart(&[("a", &[ANA, short]), ("b", &[other, short])]);
        assert_eq!(numbers, [1, 2]);
        // But who is in the study is known in others too.
        let (labels, _) = told_apart(&[("a", &[ANA, short]), ("b", &[ANA]), ("c", &[short])]);
        assert!(labels.is_empty(), "{labels:?}");
    }

    /// A number without a name and a name without a number say nothing of each
    /// other, and many people were born on one day.
    #[test]
    fn nothing_in_common_is_not_the_same() {
        for (one, other) in [
            (("García^Ana", "", ""), ("", "7", "")),
            (("García^Ana", "", "19800101"), ("", "7", "19800101")),
            (("", "", "19800101"), ("", "", "19800101")),
        ] {
            let (labels, numbers) = told_apart(&[("a", &[one]), ("b", &[other])]);
            assert_eq!(numbers, [1, 2]);
            assert!(labels[1].contains("may be the same"), "{labels:?}");
        }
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
        // When nobody is named, two studies may be of two people.
        for other in [&[][..], &[nobody], &[("Anonymous", "", "19000101")]] {
            let (labels, numbers) = told_apart(&[("a", &[nobody]), ("b", other)]);
            assert_eq!(labels, ["Patient not stated"]);
            assert_eq!(numbers, [1, 1]);
            assert!(told_apart(&[("a", &[nobody]), ("a", other)]).0.is_empty());
        }
        assert!(told_apart(&[]).0.is_empty());
    }

    /// More than can be compared one by one.
    #[test]
    fn a_crowd_does_not_take_for_ever() {
        let names: Vec<String> = (0..5000).map(|n| format!("P{n}")).collect();
        let people: Vec<[(&str, &str, &str); 1]> =
            names.iter().map(|name| [(name.as_str(), "", "")]).collect();
        let start = std::time::Instant::now();
        for in_one_study in [true, false] {
            let study = |at: usize| {
                if in_one_study {
                    "a"
                } else {
                    names[at].as_str()
                }
            };
            let mut series: Vec<Series<'_>> = (0..people.len())
                .map(|at| (study(at), &people[at][..]))
                .collect();
            series.push(series[0]);
            let (labels, numbers) = told_apart(&series);
            assert_eq!(labels.len(), 5000);
            assert_eq!(numbers[4999..], [5000, 1]);
            // Nobody has compared them.
            assert!(labels[4999].contains("as another one"), "{}", labels[4999]);
        }
        assert!(start.elapsed().as_secs() < 20);
    }
}
