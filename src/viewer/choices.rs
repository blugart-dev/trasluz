//! The list of what can be seen. A disc may have dozens of series of one image,
//! made to plan the others or computed from them: those of a study are one
//! entry, after what is worth going through.

use std::fmt::Write;

use serde_json::{Value, json};

use super::cuts::Cut;
use super::images::{goes_over, usable_grid};
use super::places::Places;
use super::solid::Solid;
use super::uptake::why;
use crate::doctor::{
    Album, Clip, DoctorReport, Gap, Language, SeriesReport, Unit, colour, esc, number, ranges,
    title,
};

/// Images per second of a clip that does not say them: a usual number.
const USUAL_RATE: f64 = 20.0;

/// A list for the script, as an attribute, if there is something in it.
fn attribute(name: &str, list: Vec<Value>) -> String {
    match list.is_empty() {
        true => String::new(),
        false => format!(" data-{name}=\"{}\"", esc(&Value::from(list).to_string())),
    }
}

/// Where each clip begins, how many images it has, how fast they go and what
/// is said of that.
fn clips(clips: &[Clip], lang: Language) -> Vec<Value> {
    let texts = &lang.texts().viewer;
    let clip = |clip: &Clip| {
        let rate = clip.rate.unwrap_or(USUAL_RATE);
        // Many are 1000 divided by 33.
        let decimals = usize::from((rate - rate.round()).abs() >= 0.05);
        let number = lang.decimal(rate, decimals);
        let text = match clip.rate {
            Some(_) => (texts.pace)(&number),
            None => (texts.pace_unknown)(&number),
        };
        json!([clip.start, clip.length, rate, text])
    };
    clips.iter().map(clip).collect()
}

/// Before which image something is missing, and what is said of it.
fn gaps(gaps: &[Gap], count: usize, lang: Language) -> Vec<Value> {
    let (texts, impact) = (&lang.texts().viewer, &lang.texts().impact);
    let gap = |gap: &Gap| {
        let place = match gap.at {
            0 => texts.gap_before.to_string(),
            at if at == count => texts.gap_after.to_string(),
            at => (texts.gap_between)(&lang.integer(at), &lang.integer(at + 1)),
        };
        let mut wrong = Vec::new();
        if gap.missing > 0 {
            wrong.push(lang.count(&impact.missing_slices, gap.missing));
        }
        if gap.unreadable > 0 {
            wrong.push(lang.count(&impact.not_open, gap.unreadable));
        }
        if wrong.is_empty() {
            wrong.push(texts.gap_wide.to_string());
        }
        let text = format!("{}.", lang.labelled(&place, &lang.join(&wrong)));
        json!([gap.at, text])
    };
    gaps.iter().map(gap).collect()
}

/// Slices enough for somebody to look for their three planes.
const A_FEW: usize = 8;
/// From here on, what a series takes in memory is said.
const HEAVY_MB: usize = 500;

/// The planes that a series can be seen in, for `cross.js`: that of its slices,
/// and for each of the others its name in an address, how many images it has and
/// what it is called.
fn planes(series: &SeriesReport, album: &Album, lang: Language) -> String {
    let texts = &lang.texts().viewer;
    let Some(grid) = usable_grid(album) else {
        let is_stack = series.role_code == "primary_volume" && album.measurable;
        let some = is_stack && album.slices.len() >= A_FEW;
        return if some { " data-noplanes" } else { "" }.to_string();
    };
    let own = Value::from(texts.planes[Cut::own_kind(grid)]);
    let others = Cut::all(grid).map(|cut| {
        let route = format!("{}-{}", number(series), cut.name());
        json!([route, cut.count(grid), texts.planes[cut.kind]])
    });
    let mut out = attribute("planes", [own].into_iter().chain(others).collect());
    let mb = Solid::bytes(album, grid) >> 20;
    if mb >= HEAVY_MB {
        let heavy = (texts.heavy_planes)(&lang.integer(mb));
        let _ = write!(out, " data-heavy=\"{}\"", esc(&heavy));
    }
    out
}

/// A day as nobody can take for another.
fn day((year, month, day): (u32, u32, u32)) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

/// A series with something to show.
#[derive(Clone, Copy)]
struct Shown<'a> {
    series: &'a SeriesReport,
    album: &'a Album,
}

impl<'a> Shown<'a> {
    fn new(series: &'a SeriesReport, albums: &'a [Album]) -> Option<Self> {
        let place = number(series).parse::<usize>().ok()?.checked_sub(1)?;
        let album = albums.get(place).filter(|album| !album.slices.is_empty())?;
        Some(Self { series, album })
    }

    /// Whether it is, and always was, one image.
    fn is_single(&self) -> bool {
        self.series.image_count == 1 && self.album.clips.is_empty() && self.album.gaps.is_empty()
    }

    fn short(&self) -> String {
        format!("{}. {}", number(self.series), self.series.plain_name)
    }

    /// What the files call it, in one line of a sensible length.
    fn description(&self) -> Option<String> {
        const MOST: usize = 100;
        let text = self.album.description.as_deref()?;
        let words: Vec<&str> = text
            .split(|letter: char| letter.is_whitespace() || letter.is_control())
            .filter(|word| !word.is_empty())
            .collect();
        let text: String = words.join(" ").chars().take(MOST).collect();
        (!text.is_empty()).then_some(text)
    }

    /// Of what and from when it is. The page is only for this computer: the
    /// report does not have it.
    fn about(&self) -> String {
        let parts = [self.description(), self.album.date.map(day)];
        parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }

    /// The smaller, the more there is to see in it. The volumes go in the
    /// order in which the report recommends them.
    fn rank(&self, report: &DoctorReport) -> (usize, usize) {
        let recommended = &report.recommended_series;
        if let Some(place) = recommended
            .iter()
            .position(|id| *id == self.series.series_id)
        {
            return (0, place);
        }
        let kind = match (self.series.role_code, self.is_single()) {
            ("blank", _) => 7,
            ("localizer", _) => 6,
            ("derived", true) => 5,
            (_, true) => 4,
            ("derived", false) => 3,
            ("unordered", false) => 1,
            _ => 2,
        };
        (kind, usize::MAX - self.album.slices.len())
    }
}

/// What goes together in the list: what one study has of one patient.
struct Group<'a> {
    /// The place of its study in the report.
    study: usize,
    /// Whether some image of the study may be of someone else.
    doubt: bool,
    title: Option<String>,
    patient: Option<usize>,
    several: Vec<Shown<'a>>,
    singles: Vec<Shown<'a>>,
}

struct List<'a> {
    report: &'a DoctorReport,
    places: &'a Places,
    lang: Language,
    /// The number of the series that is most worth seeing.
    best: &'a str,
    out: String,
}

impl List<'_> {
    /// Whose something is, for the page to say it always, and to know next to
    /// which others it may be seen (`samePerson` in `link.js`).
    fn marks(&self, group: &Group<'_>) -> String {
        let mut marks = format!(" data-study=\"{}\"", group.study + 1);
        if group.doubt {
            marks.push_str(" data-doubt");
        }
        let patient = group.patient.and_then(|n| self.report.patients.get(n - 1));
        let Some(patient) = patient else {
            return marks;
        };
        let (number, colour) = (patient.number, colour(patient.number));
        marks.push_str(&format!(
            " data-patient=\"{number}\" data-colour=\"{colour}\""
        ));
        match patient.kind_code {
            "several" => marks.push_str(" data-who=\"several\""),
            "not_stated" => marks.push_str(" data-who=\"none\""),
            _ => {}
        }
        // Without it, those who were not compared are different.
        let may_be = patient.may_be.iter().flatten();
        marks.push_str(&attribute("maybe", may_be.map(|&n| n.into()).collect()));
        marks
    }

    /// The PET that can go over a series, with their names and whether they have SUV:
    /// of the same person without a doubt, of the same study, and told from the same
    /// point.
    fn over(&self, group: &Group<'_>, one: &Shown<'_>) -> String {
        let place = |one: &Shown<'_>| number(one.series).parse::<usize>().ok()?.checked_sub(1);
        let patient = group.patient.and_then(|n| self.report.patients.get(n - 1));
        let is_one = patient.is_none_or(|patient| patient.kind_code != "several");
        let Some(under) = place(one).filter(|_| is_one && !group.doubt) else {
            return String::new();
        };
        let fits = |pet: &&Shown<'_>| {
            goes_over(pet.album, one.album)
                && place(pet).is_some_and(|pet| self.places.together(pet, under))
        };
        let names = group.several.iter().filter(fits).map(|pet| {
            let parts = [Some(pet.short()), pet.description()];
            let name = parts.into_iter().flatten().collect::<Vec<_>>();
            let has_suv = matches!(pet.album.unit, Unit::Suv(_));
            json!([number(pet.series), name.join(" · "), has_suv])
        });
        attribute("over", names.collect())
    }

    /// The name in the list: of a closed one only this is seen, so whose it is
    /// goes here too.
    fn name(&self, group: &Group<'_>, name: &str) -> String {
        let patient = group.patient.and_then(|n| self.report.patients.get(n - 1));
        match patient {
            Some(patient) => format!("{} · {name}", patient.label),
            None => name.to_string(),
        }
    }

    fn selected(&self, series: &[Shown<'_>]) -> &'static str {
        match series.iter().any(|one| number(one.series) == self.best) {
            true => " selected",
            false => "",
        }
    }

    fn series(&mut self, group: &Group<'_>, one: &Shown<'_>) {
        let Shown { series, album } = one;
        let (lang, number, short) = (self.lang, number(series), one.short());
        let count = album.slices.len();
        let mut name = self.name(group, &format!("{short} · {}", series.role));
        // The name of those says already that there is one.
        if series.role_code != "single_image" {
            name.push_str(&format!(" · {}", lang.images(count, series.image_count)));
        }
        if let Some(description) = one.description() {
            name.push_str(&format!(" · {description}"));
        }
        let mut marks = self.marks(group);
        let whose = match &group.title {
            Some(title) => format!("{title} · {short}"),
            None => {
                marks.push_str(" data-alone");
                short.clone()
            }
        };
        let whose = esc(&whose);
        let mut about = match one.about() {
            about if about.is_empty() => about,
            about => format!(" data-about=\"{}\"", esc(&about)),
        };
        if album.is_pet {
            match &album.no_uptake {
                Some(reason) => {
                    let _ = write!(about, " data-nosuv=\"{}\"", esc(&why(reason, lang)));
                }
                None => about.push_str(" data-suv"),
            }
        }
        // Writing to a String cannot fail.
        let _ = write!(
            self.out,
            "<option value=\"{number}\"{} data-count=\"{count}\"{}{}{}{}{}{}{marks}{about} data-whose=\"{whose}\">{}</option>",
            self.selected(&[*one]),
            if album.alike { " data-alike" } else { "" },
            if album.unit == Unit::Hounsfield {
                " data-ct"
            } else {
                ""
            },
            attribute("clips", clips(&album.clips, lang)),
            attribute("gaps", gaps(&album.gaps, count, lang)),
            planes(series, album, lang),
            self.over(group, one),
            esc(&name)
        );
        if let Some(overall) = &album.overall {
            let texts = &lang.texts().viewer;
            let views = attribute(
                "views",
                vec![texts.from_front.into(), texts.from_side.into()],
            );
            // To go from a height of it to its slice.
            let rows = overall.rows.iter().map(|&row| row.into()).collect();
            let rows = attribute("rows", rows);
            let _ = write!(
                self.out,
                "<option value=\"{number}-all\" data-count=\"2\"{views}{rows}{marks}{about} data-whose=\"{whose}\">{}</option>",
                esc(&format!("{short} · {}", texts.overall))
            );
        }
    }

    /// Some images, each one with its number, whose it is and what it is.
    fn singles(&mut self, group: &Group<'_>) {
        let lang = self.lang;
        let part = |one: &Shown<'_>| {
            let mut whose = one.short();
            if let Some(title) = &group.title {
                whose = format!("{title} · {whose}");
            }
            // The usual one tells nothing.
            if one.series.role_code != "single_image" {
                whose.push_str(&format!(" · {}", one.series.role));
            }
            let is_ct = one.album.unit == Unit::Hounsfield;
            json!([number(one.series), whose, u8::from(is_ct), one.about()])
        };
        let parts: Vec<Value> = group.singles.iter().map(part).collect();
        let first = group.singles[0].series;
        let alike = |one: &Shown<'_>| one.series.plain_name == first.plain_name;
        let kind = match group.singles.iter().all(alike) {
            true => first.plain_name.as_str(),
            false => lang.texts().viewer.singles,
        };
        let count = parts.len();
        let images = lang.count(&lang.texts().words.images, count);
        let mut numbers: Vec<usize> = group
            .singles
            .iter()
            .filter_map(|one| number(one.series).parse().ok())
            .collect();
        numbers.sort_unstable();
        let numbers = (lang.texts().words.numbers)(&ranges(&numbers));
        let name = self.name(group, &format!("{kind} · {images} · {numbers}"));
        let _ = write!(
            self.out,
            "<option value=\"g{}\"{} data-count=\"{count}\"{}{}>{}</option>",
            number(first),
            self.selected(&group.singles),
            attribute("parts", parts),
            self.marks(group),
            esc(&name)
        );
    }

    fn group(&mut self, group: &Group<'_>) {
        if let Some(title) = &group.title {
            let mut all = group.several.iter().chain(&group.singles);
            let date = all.find_map(|one| one.album.date).map(day);
            let title = match date {
                Some(date) => format!("{title} · {date}"),
                None => title.clone(),
            };
            let _ = write!(self.out, "<optgroup label=\"{}\">", esc(&title));
        }
        for one in &group.several {
            self.series(group, one);
        }
        match group.singles.as_slice() {
            [] => {}
            [one] => self.series(group, one),
            _ => self.singles(group),
        }
        if group.title.is_some() {
            self.out.push_str("</optgroup>");
        }
    }
}

/// The series by study and patient, numbered as in the report. The studies
/// with something to go through are first, and those of a patient together.
pub(super) fn choices(
    report: &DoctorReport,
    albums: &[Album],
    places: &Places,
    lang: Language,
) -> String {
    let only = report.studies.len() < 2 && report.patients.is_empty();
    let mut groups = Vec::new();
    for (index, study) in report.studies.iter().enumerate() {
        let has = |code: &str| study.issues.iter().any(|issue| issue.code == code);
        let (unclear, mixed) = (has("identity_unclear"), has("multiple_patients"));
        for series in study.series.chunk_by(|a, b| a.patient == b.patient) {
            let shown = series.iter().filter_map(|one| Shown::new(one, albums));
            let (singles, several): (Vec<_>, Vec<_>) = shown.partition(Shown::is_single);
            if singles.is_empty() && several.is_empty() {
                continue;
            }
            let whose = series[0].patient.and_then(|n| report.patients.get(n - 1));
            let not_stated = whose.is_some_and(|whose| whose.kind_code == "not_stated");
            groups.push(Group {
                study: index,
                doubt: unclear || mixed && not_stated,
                title: (!only).then(|| title(report, lang, index, series)),
                patient: series[0].patient,
                several,
                singles,
            });
        }
    }
    groups.sort_by_key(|group| (group.patient, group.several.is_empty()));
    let all = groups
        .iter()
        .flat_map(|group| group.several.iter().chain(&group.singles));
    let best = all.min_by_key(|one| one.rank(report));
    let mut list = List {
        report,
        places,
        lang,
        best: best.map_or("", |one| number(one.series)),
        out: String::new(),
    };
    for group in &groups {
        list.group(group);
    }
    list.out
}
