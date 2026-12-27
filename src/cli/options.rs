//! Options of the commands for images: `--name value` or `--name=value`.

use std::collections::BTreeMap;
use std::ffi::OsString;

use crate::error::Error;
use crate::i18n::{Catalog, Language};
use crate::render::{Plane, Window};

use super::messages::said;

/// Options that take no value and show the free text of the files.
pub(super) fn shows_free_text(name: &str) -> bool {
    matches!(
        name,
        "show-free-text"
            | "expose-free-text"
            | "allow-free-text"
            | "include-free-text"
            | "free-text"
            | "show-real-text"
            | "show-private-text"
            | "show-paths"
    )
}

/// Of the commands for images, the options that take no value, unless it is after
/// a `=`.
const FLAGS: [&str; 2] = ["all", "force"];

/// The value of an option that is on by just being there.
pub(super) fn parse_flag(lang: Language, name: &str, value: Option<&str>) -> Result<bool, Error> {
    match value
        .map(|value| value.trim().to_ascii_lowercase())
        .as_deref()
    {
        None | Some("true" | "1" | "yes" | "on") => Ok(true),
        Some("false" | "0" | "no" | "off") => Ok(false),
        Some(_) => Err(said((lang.texts().cli.true_or_false)(&format!("--{name}")))),
    }
}

/// Splits an argument into the name of an option and its inline value.
pub(super) fn split_option(lang: Language, text: &str) -> Result<(String, Option<String>), Error> {
    let option = text
        .strip_prefix("--")
        .filter(|option| !option.is_empty() && !option.starts_with('='))
        .ok_or_else(|| said((lang.texts().cli.not_understood)(text)))?;
    Ok(match option.split_once('=') {
        Some((name, value)) => (name.to_string(), Some(value.to_string())),
        None => (option.to_string(), None),
    })
}

/// The value of an option: the inline one, or the next argument.
pub(super) fn option_value<'a>(
    lang: Language,
    name: &str,
    inline: Option<String>,
    args: &mut impl Iterator<Item = &'a OsString>,
) -> Result<OsString, Error> {
    match inline {
        Some(value) => Ok(value.into()),
        None => args
            .next()
            .filter(|next| !next.to_string_lossy().starts_with("--"))
            .cloned()
            .ok_or_else(|| said((lang.texts().cli.needs_a_value)(&format!("--{name}")))),
    }
}

pub(super) struct Options {
    lang: Language,
    values: BTreeMap<String, OsString>,
}

impl Options {
    pub(super) fn parse(lang: Language, args: &[OsString]) -> Result<Self, Error> {
        let mut values = BTreeMap::new();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let (name, inline) = split_option(lang, &arg.to_string_lossy())?;
            let value = match inline {
                None if FLAGS.contains(&name.as_str()) => "true".into(),
                inline => option_value(lang, &name, inline, &mut args)?,
            };
            let option = format!("--{name}");
            if values.insert(name, value).is_some() {
                return Err(said((lang.texts().cli.repeated)(&option)));
            }
        }
        Ok(Self { lang, values })
    }

    fn texts(&self) -> &'static Catalog {
        self.lang.texts()
    }

    pub(super) fn required(&mut self, name: &str) -> Result<OsString, Error> {
        let texts = &self.texts().cli;
        let option = format!("--{name}");
        match self.values.remove(name) {
            None => Err(said((texts.required)(&option))),
            Some(value) if value.is_empty() => Err(said((texts.needs_a_value)(&option))),
            Some(value) => Ok(value),
        }
    }

    pub(super) fn text(&mut self, name: &str) -> Result<String, Error> {
        let value = self.required(name)?;
        value
            .into_string()
            .map_err(|raw| said((self.texts().cli.not_understood)(&raw.to_string_lossy())))
    }

    pub(super) fn plane(&mut self) -> Result<Plane, Error> {
        let text = self.text("plane")?;
        Plane::parse(&text).map_err(|_| said((self.texts().cli.bad_plane)(&text)))
    }

    pub(super) fn window(&mut self) -> Result<Window, Error> {
        let text = self.text("window")?;
        Window::parse(&text).map_err(|_| said((self.texts().cli.bad_window)(&text)))
    }

    pub(super) fn index(&mut self) -> Result<usize, Error> {
        let text = self.text("index")?;
        whole_number(&text).ok_or_else(|| said((self.texts().cli.whole_number)("--index", &text)))
    }

    pub(super) fn voxel(&mut self) -> Result<[usize; 3], Error> {
        let text = self.text("voxel")?;
        let numbers: Option<Vec<usize>> = text.split(',').map(whole_number).collect();
        numbers
            .and_then(|numbers| numbers.try_into().ok())
            .ok_or_else(|| said((self.texts().cli.bad_voxel)(&text)))
    }

    /// A place of the patient, in mm.
    pub(super) fn point(&mut self) -> Result<[f64; 3], Error> {
        let text = self.text("point")?;
        let numbers: Option<Vec<f64>> = text.split(',').map(real_number).collect();
        numbers
            .and_then(|numbers| numbers.try_into().ok())
            .ok_or_else(|| said((self.texts().cli.bad_point)(&text)))
    }

    /// A number above 0 and up to `most`.
    pub(super) fn measure(&mut self, name: &str, most: f64) -> Result<f64, Error> {
        let text = self.text(name)?;
        let texts = &self.texts().cli;
        let option = format!("--{name}");
        match real_number(&text).filter(|number| *number > 0.0) {
            Some(number) if number <= most => Ok(number),
            Some(_) => Err(said((texts.at_most)(&option, &most.to_string()))),
            None => Err(said((texts.above_zero)(&option, &text))),
        }
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    /// Whether an option without a value is there.
    pub(super) fn flag(&mut self, name: &str) -> Result<bool, Error> {
        if !self.values.contains_key(name) {
            return Ok(false);
        }
        let value = self.text(name)?;
        parse_flag(self.lang, name, Some(&value))
    }

    /// What one of these words stands for, if the option is there.
    pub(super) fn one_of<T: Copy>(
        &mut self,
        name: &str,
        words: &[(&str, T)],
    ) -> Result<Option<T>, Error> {
        if !self.values.contains_key(name) {
            return Ok(None);
        }
        let text = self.text(name)?;
        let found = words.iter().find(|(word, _)| *word == text);
        found.map(|(_, meaning)| Some(*meaning)).ok_or_else(|| {
            let names: Vec<String> = words.iter().map(|(word, _)| word.to_string()).collect();
            let option = format!("--{name}");
            said((self.texts().cli.one_of)(
                &option,
                &self.lang.either(&names),
                &text,
            ))
        })
    }

    /// Fails if there is any option that nobody asked for.
    pub(super) fn finish(&self) -> Result<(), Error> {
        match self.values.keys().next() {
            Some(name) => Err(said((self.texts().cli.no_such_option)(&format!(
                "--{name}"
            )))),
            None => Ok(()),
        }
    }
}

/// Digits only: no sign, no decimals.
fn whole_number(text: &str) -> Option<usize> {
    let text = text.trim();
    (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// With a point for its decimals in every language, and never infinite.
fn real_number(text: &str) -> Option<f64> {
    let number: f64 = text.trim().parse().ok()?;
    number.is_finite().then_some(number)
}

/// `name` is an option or a variable of the environment.
pub(super) fn positive_number(lang: Language, name: &str, text: &str) -> Result<usize, Error> {
    whole_number(text)
        .filter(|number| *number > 0)
        .ok_or_else(|| said((lang.texts().cli.positive_number)(name, text)))
}
