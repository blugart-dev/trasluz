//! Whose the reports, annotations, plans and models of a copy are. They have a
//! patient as the images do, and are compared with them by the same rules.

use std::collections::{BTreeMap, BTreeSet};

use crate::doctor::media::MediaInput;
use crate::doctor::{FileIssue, Issue, Language, Severity};
use crate::identity::{Identities, Match, Person, field_label};
use crate::privacy::Privacy;

use super::Studies;
use super::failures::{FailedRecord, file_issue};

/// The fields that differ, in the order in which they are told.
type Fields = [Option<&'static str>; 3];

/// Why an object is told apart from the images.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    Another(Fields),
    /// It may be of the same person or not.
    Unclear(Fields),
    /// Nothing differs because too little is said.
    NotSaid,
}

/// An object that is not, or may not be, of the patient of the images.
#[derive(Debug, Clone)]
pub(super) struct Strange {
    pub(super) file_index: usize,
    whose: Whose,
}

/// The objects to tell apart, by the images that they were compared with.
#[derive(Debug, Default)]
pub(super) struct StrangeObjects {
    /// Those of a study with images here.
    of_studies: BTreeMap<Option<String>, Vec<Strange>>,
    /// Compared with all the images.
    pub(super) of_copy: Vec<Strange>,
    of_another: BTreeSet<usize>,
    all: BTreeSet<usize>,
}

/// Who some images are of, ready to compare many objects with them.
struct People<'a> {
    known: Vec<&'a Person>,
    /// For each one, those that may be the same person: two images may each
    /// say a part of who it is.
    alike: BTreeSet<Vec<usize>>,
    /// With so many, whether an object is of one of them is not known.
    too_many: bool,
}

impl<'a> People<'a> {
    fn new(identities: &'a Identities) -> Self {
        let known: Vec<_> = identities
            .people()
            .filter(|person| person.known() > 0)
            .collect();
        let too_many = identities.is_full();
        let alike = |person: &&Person| {
            let may_be = |at: &usize| person.compare(known[*at]) != Match::Different;
            (0..known.len()).filter(may_be).collect()
        };
        let alike = match too_many {
            true => BTreeSet::new(),
            false => known.iter().map(alike).collect(),
        };
        Self {
            known,
            alike,
            too_many,
        }
    }

    /// Being of the study of the images is enough when nothing is against it.
    /// Otherwise the name or the number has to be the same.
    fn judge(&self, object: &Person, in_study: bool) -> Option<Whose> {
        if self.too_many {
            return None;
        }
        let said = in_study || object.is_someone();
        if said && self.known.iter().any(|person| object.is_within(person)) {
            return None;
        }
        let matches: Vec<Match> = self
            .known
            .iter()
            .map(|person| person.compare(object))
            .collect();
        let worst = |group: &Vec<usize>| group.iter().map(|&at| matches[at]).max();
        // The patient that it is most like, if there are several.
        let nearest = self.alike.iter().min_by_key(|group| worst(group));
        let fields = |group: &Vec<usize>| {
            let mut fields = Fields::default();
            for &at in group {
                for (field, apart) in fields.iter_mut().zip(self.known[at].fields_apart(object)) {
                    *field = field.or(apart);
                }
            }
            fields
        };
        match nearest.and_then(|group| Some((group, worst(group)?))) {
            Some((group, Match::Different)) => Some(Whose::Another(fields(group))),
            Some((group, Match::Unclear)) => Some(Whose::Unclear(fields(group))),
            _ if in_study => None,
            _ => {
                let mut same = self.known.iter().zip(&matches);
                let is_one = same.any(|(person, how)| *how == Match::Same && person.shares(object));
                (!is_one).then_some(Whose::NotSaid)
            }
        }
    }
}

impl StrangeObjects {
    pub(super) fn find(studies: &Studies, objects: &[FailedRecord]) -> Self {
        let mut out = Self::default();
        if studies.is_empty() || objects.is_empty() {
            return out;
        }
        let mut everyone = Identities::default();
        for study in studies.values() {
            everyone.add_people(&study.identities);
        }
        let everyone = People::new(&everyone);
        let mut of_studies: BTreeMap<&Option<String>, People<'_>> = BTreeMap::new();
        // Many annotations say the same.
        let mut judged: BTreeMap<(&Option<String>, Person), Option<Whose>> = BTreeMap::new();
        for record in objects {
            let summary = &record.summary;
            let person = Person::from(summary);
            let study = studies.get_key_value(&summary.study_uid);
            // The index of the disc, and what is of nobody, such as a protocol.
            if summary.is_index() || person.known() == 0 && summary.study_uid.is_none() {
                continue;
            }
            let of_study = study.map(|(uid, draft)| {
                let people = of_studies.entry(uid);
                (
                    uid,
                    &*people.or_insert_with(|| People::new(&draft.identities)),
                )
            });
            // The images of its study may not say whose they are.
            let compared = of_study.filter(|(_, people)| !people.known.is_empty());
            let people = compared.map_or(&everyone, |(_, people)| people);
            let key = (&summary.study_uid, person);
            let whose = match judged.get(&key) {
                Some(whose) => *whose,
                None => {
                    let whose = people.judge(&key.1, study.is_some());
                    judged.insert(key, whose);
                    whose
                }
            };
            let Some(whose) = whose else { continue };
            let file_index = record.file_index;
            out.all.insert(file_index);
            if matches!(whose, Whose::Another(_)) {
                out.of_another.insert(file_index);
            }
            let list = match compared {
                Some((uid, _)) => out.of_studies.entry(uid.clone()).or_default(),
                None => &mut out.of_copy,
            };
            list.push(Strange { file_index, whose });
        }
        out
    }

    pub(super) fn of_study(&self, uid: &Option<String>) -> &[Strange] {
        self.of_studies.get(uid).map_or(&[], Vec::as_slice)
    }

    pub(super) fn has(&self, record: &FailedRecord) -> bool {
        self.all.contains(&record.file_index)
    }

    pub(super) fn is_of_another(&self, record: &FailedRecord) -> bool {
        self.of_another.contains(&record.file_index)
    }
}

/// Names of the fields that differ in any of them.
pub(super) fn fields_of(objects: &[Strange]) -> Vec<&'static str> {
    merged(objects.iter().filter_map(|object| match &object.whose {
        Whose::Another(fields) | Whose::Unclear(fields) => Some(fields),
        Whose::NotSaid => None,
    }))
}

fn merged<'a>(all: impl Iterator<Item = &'a Fields>) -> Vec<&'static str> {
    let mut fields = Fields::default();
    for more in all {
        for (field, one) in fields.iter_mut().zip(more) {
            *field = field.or(*one);
        }
    }
    fields.into_iter().flatten().collect()
}

/// What is said of these, by how sure it is.
pub(super) fn object_issues(objects: &[Strange], lang: Language) -> Vec<Issue> {
    let texts = &lang.texts().findings;
    let told = |fields: &[&Fields]| {
        let fields = merged(fields.iter().copied()).into_iter();
        let labels: Vec<_> = fields.map(|field| field_label(lang, field)).collect();
        labels.join(", ")
    };
    let (mut another, mut unclear, mut not_said) = (Vec::new(), Vec::new(), 0usize);
    for object in objects {
        match &object.whose {
            Whose::Another(fields) => another.push(fields),
            Whose::Unclear(fields) => unclear.push(fields),
            Whose::NotSaid => not_said += 1,
        }
    }
    let mut issues = Vec::new();
    if !another.is_empty() {
        let n = another.len();
        issues.push(Issue::counted(
            "objects_of_another_patient",
            Severity::Defect,
            n,
            lang.count_with(&texts.objects_of_another, n, &told(&another)),
        ));
    }
    let mut doubt = |n: usize, message: String| {
        issues.push(Issue::counted(
            "objects_identity_unclear",
            Severity::Notice,
            n,
            message,
        ));
    };
    if !unclear.is_empty() {
        let n = unclear.len();
        doubt(
            n,
            lang.count_with(&texts.objects_unclear, n, &told(&unclear)),
        );
    }
    if not_said > 0 {
        doubt(not_said, lang.count(&texts.objects_unknown, not_said));
    }
    issues
}

/// Which files they are.
pub(super) fn object_files(
    objects: &[Strange],
    media: &MediaInput,
    lang: Language,
    privacy: &Privacy,
) -> Vec<FileIssue> {
    let texts = &lang.texts().files;
    let one = |object: &Strange| {
        let message = match object.whose {
            Whose::Another(_) => texts.of_another_patient,
            Whose::Unclear(_) | Whose::NotSaid => texts.maybe_of_another,
        };
        let key = &media.files[object.file_index].key;
        file_issue(lang, privacy, object.file_index, key, message)
    };
    objects.iter().map(one).collect()
}
