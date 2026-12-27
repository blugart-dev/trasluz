//! Where each image is in the body, for the page to put two series side by side.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::doctor::{Album, DoctorReport};

use super::cuts::Cut;

/// The number of each point of reference of each album.
///
/// The files name it with a UID that would tell which copy it is, and the page
/// only needs to know which ones are the same. In another study it is another
/// one, even with the same name: the person got up in between.
#[derive(Debug)]
pub(super) struct Places(Vec<Vec<usize>>);

impl Places {
    pub(super) fn new(report: &DoctorReport, albums: &[Album]) -> Self {
        // The albums are in the order of the report.
        let studies = report.studies.iter().enumerate();
        let studies = studies.flat_map(|(at, study)| study.series.iter().map(move |_| at));
        let mut known = BTreeMap::new();
        let numbers = albums.iter().zip(studies).map(|(album, study)| {
            let references = album.references.iter().map(|uid| {
                let next = known.len();
                *known.entry((study, uid.as_str())).or_insert(next)
            });
            references.collect()
        });
        Self(numbers.collect())
    }

    /// The number of the point of reference of an album, if it has only one.
    pub(super) fn reference(&self, at: usize) -> Option<usize> {
        match self.0[at].as_slice() {
            [one] => Some(*one),
            _ => None,
        }
    }

    /// Whether two albums have one point of reference, the same one: then a
    /// place in one is the same place in the other, if nobody moved.
    pub(super) fn together(&self, one: usize, other: usize) -> bool {
        self.reference(one).is_some() && self.reference(one) == self.reference(other)
    }

    /// Of each image of an album or of its cuts, nothing if it does not say it,
    /// or ten numbers: a corner, how far its rows go and how far its columns, in
    /// mm, and the number of its point of reference, if it has one.
    pub(super) fn of(&self, at: usize, album: &Album, cut: Option<Cut>) -> Vec<u8> {
        if let (Some(cut), Some(grid)) = (cut, &album.grid) {
            let planes = cut.places(grid, self.reference(at));
            return json!(planes).to_string().into_bytes();
        }
        let numbers = &self.0[at];
        let planes = album.places.iter().map(|place| {
            place.as_ref().map(|place| {
                let ends = [place.corner, place.across, place.down].concat();
                let mut plane: Vec<Value> = ends.into_iter().map(Value::from).collect();
                plane.push(json!(place.reference.map(|own| numbers[own])));
                plane
            })
        });
        json!(planes.collect::<Vec<_>>()).to_string().into_bytes()
    }
}
