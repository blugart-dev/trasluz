//! The languages of the texts for people.
//!
//! Every language is one module with one [`Catalog`]: a struct without
//! defaults, so a text missing in one language does not compile. Texts with
//! data are functions, and one that forgets its data does not compile either.
//! Nothing is looked up by name. A catalogue holds plain text: whoever writes
//! it into HTML escapes it.
//!
//! Names of commands, options, JSON keys and codes, and everything an MCP
//! client reads, are not here: they are the same in every language.

mod catalog;
mod os;

/// A text with data in it: `say!(name; "Option --{name} is repeated.")`.
macro_rules! say {
    ($($name:ident),+; $text:literal) => {
        |$($name: &str),+| format!($text, $($name = $name),+)
    };
}

/// The singular and the plural of a text about `{n}` things. `only` marks a
/// singular that does not say the number, and `unnumbered` that neither does;
/// other data goes before a `;`.
macro_rules! plural {
    (unnumbered $one:literal, $many:literal) => {
        $crate::i18n::catalog::Plural {
            one: |_| $one.to_string(),
            many: |_| $many.to_string(),
        }
    };
    (only $one:literal, $many:literal) => {
        $crate::i18n::catalog::Plural {
            one: |_| $one.to_string(),
            many: say!(n; $many),
        }
    };
    ($one:literal, $many:literal) => {
        plural!(; $one, $many)
    };
    ($($name:ident),*; $one:literal, $many:literal) => {
        $crate::i18n::catalog::Plural {
            one: say!(n $(, $name)*; $one),
            many: say!(n $(, $name)*; $many),
        }
    };
}

mod de;
mod en;
mod es;
mod fr;
mod it;
mod pt;

pub(crate) use catalog::{Catalog, Plural};

use crate::error::Error;

/// A language of the texts for people.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    En,
    Es,
    Fr,
    De,
    /// Brazilian Portuguese.
    Pt,
    It,
}

impl Language {
    pub const ALL: [Self; 6] = [Self::En, Self::Es, Self::Fr, Self::De, Self::Pt, Self::It];

    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
            Self::Fr => "fr",
            Self::De => "de",
            Self::Pt => "pt",
            Self::It => "it",
        }
    }

    /// The language of a tag such as `es`, `pt-BR` or `de_AT.UTF-8`.
    fn from_tag(tag: &str) -> Option<Self> {
        let primary = tag.trim().split(['-', '_', '.', '@']).next()?;
        Self::ALL
            .into_iter()
            .find(|lang| primary.eq_ignore_ascii_case(lang.code()))
    }

    pub fn parse(text: &str) -> Result<Self, Error> {
        Self::from_tag(text).ok_or_else(|| {
            Error::Usage(format!(
                "invalid --lang '{}'; expected one of: {}",
                text.trim(),
                Self::codes()
            ))
        })
    }

    /// "en, es, fr, de, pt, it".
    pub(crate) fn codes() -> String {
        Self::ALL.map(Self::code).join(", ")
    }

    /// The first language of the user that there is here, or English.
    pub fn of_system() -> Self {
        Self::first_of(&os::preferred_languages())
    }

    fn first_of(tags: &[String]) -> Self {
        tags.iter()
            .find_map(|tag| Self::from_tag(tag))
            .unwrap_or(Self::En)
    }

    pub(crate) const fn texts(self) -> &'static Catalog {
        match self {
            Self::En => &en::CATALOG,
            Self::Es => &es::CATALOG,
            Self::Fr => &fr::CATALOG,
            Self::De => &de::CATALOG,
            Self::Pt => &pt::CATALOG,
            Self::It => &it::CATALOG,
        }
    }

    /// The singular or plural form for `n`, with the number written in.
    pub(crate) fn count(self, text: &Plural<fn(&str) -> String>, n: usize) -> String {
        self.form(text, n)(&self.integer(n))
    }

    /// Like `count`, with something else to write in.
    pub(crate) fn count_with(
        self,
        text: &Plural<fn(&str, &str) -> String>,
        n: usize,
        with: &str,
    ) -> String {
        self.form(text, n)(&self.integer(n), with)
    }

    pub(crate) fn form<F>(self, text: &Plural<F>, n: usize) -> &F {
        let zero_too = self.texts().numbers.zero_is_singular;
        if n == 1 || n == 0 && zero_too {
            &text.one
        } else {
            &text.many
        }
    }

    pub(crate) fn integer(self, n: usize) -> String {
        let numbers = &self.texts().numbers;
        let digits = n.to_string();
        if n < numbers.group_from {
            return digits;
        }
        let mut out = String::new();
        for (index, digit) in digits.chars().enumerate() {
            if index > 0 && (digits.len() - index).is_multiple_of(3) {
                out.push(numbers.group);
            }
            out.push(digit);
        }
        out
    }

    pub(crate) fn decimal(self, value: f64, decimals: usize) -> String {
        format!("{value:.decimals$}").replace('.', self.texts().numbers.decimal)
    }

    /// Millimetres without needless zeros: "0.5", "3".
    pub(crate) fn millimetres(self, value: f64) -> String {
        let text = format!("{value:.2}");
        let text = text.trim_end_matches('0').trim_end_matches('.');
        text.replace('.', self.texts().numbers.decimal)
    }

    /// How many images there are, and how many of them open if not all do.
    pub(crate) fn images(self, opened: usize, total: usize) -> String {
        let words = &self.texts().words;
        if opened == total {
            return self.count(&words.images, total);
        }
        self.count_with(&words.images_of, opened, &self.integer(total))
    }

    pub(crate) fn percent(self, value: usize) -> String {
        format!("{value}{}", self.texts().numbers.percent)
    }

    /// "a, b and c".
    pub(crate) fn join(self, items: &[String]) -> String {
        Self::list(items, self.texts().words.and)
    }

    /// "1, 2 or 3".
    pub(crate) fn either(self, items: &[String]) -> String {
        Self::list(items, self.texts().words.or)
    }

    /// A list with a word before the last item, which may depend on it.
    fn list(items: &[String], word: fn(&str) -> &'static str) -> String {
        match items {
            [] => String::new(),
            [only] => only.clone(),
            [start @ .., last] => {
                let word = word(&last.to_lowercase());
                format!("{} {word} {last}", start.join(", "))
            }
        }
    }

    /// "Study 2, CT of the chest: slices are missing".
    pub(crate) fn labelled(self, label: &str, text: &str) -> String {
        (self.texts().words.labelled)(label, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_as_in_each_language() {
        for (lang, thousands, millions, decimal, percent) in [
            (Language::En, "1,234", "1,234,567", "0.500", "50%"),
            (
                Language::Es,
                "1234",
                "1\u{a0}234\u{a0}567",
                "0,500",
                "50\u{a0}%",
            ),
            (
                Language::Fr,
                "1\u{a0}234",
                "1\u{a0}234\u{a0}567",
                "0,500",
                "50\u{a0}%",
            ),
            (Language::De, "1.234", "1.234.567", "0,500", "50\u{a0}%"),
            (Language::Pt, "1.234", "1.234.567", "0,500", "50%"),
            (Language::It, "1.234", "1.234.567", "0,500", "50%"),
        ] {
            assert_eq!(lang.integer(999), "999");
            assert_eq!(lang.integer(1234), thousands, "{lang:?}");
            assert_eq!(lang.integer(1_234_567), millions, "{lang:?}");
            assert_eq!(lang.decimal(0.5, 3), decimal, "{lang:?}");
            assert_eq!(lang.percent(50), percent, "{lang:?}");
            assert_eq!(lang.millimetres(3.0), "3", "{lang:?}");
        }
        assert_eq!(Language::Es.integer(12_345), "12\u{a0}345");
        assert_eq!(Language::De.millimetres(1.25), "1,25");
    }

    #[test]
    fn numbers_agree_with_their_nouns() {
        for (lang, none, one, two) in [
            (Language::En, "0 images", "1 image", "2 images"),
            (Language::Es, "0 imágenes", "1 imagen", "2 imágenes"),
            (Language::Fr, "0 image", "1 image", "2 images"),
            (Language::De, "0 Bilder", "1 Bild", "2 Bilder"),
            (Language::Pt, "0 imagem", "1 imagem", "2 imagens"),
            (Language::It, "0 immagini", "1 immagine", "2 immagini"),
        ] {
            let images = &lang.texts().words.images;
            assert_eq!(lang.count(images, 0), none);
            assert_eq!(lang.count(images, 1), one);
            assert_eq!(lang.count(images, 2), two);
        }
    }

    #[test]
    fn lists_end_with_the_right_word() {
        let list = |last: &str| ["a", "b", last].map(str::to_string);
        for (lang, last, expected) in [
            (Language::En, "c", "a, b and c"),
            (Language::Es, "c", "a, b y c"),
            (Language::Es, "imagen", "a, b e imagen"),
            (Language::Fr, "c", "a, b et c"),
            (Language::De, "c", "a, b und c"),
            (Language::Pt, "c", "a, b e c"),
            (Language::It, "c", "a, b e c"),
            (Language::It, "Ecografia", "a, b ed Ecografia"),
        ] {
            assert_eq!(lang.join(&list(last)), expected);
        }
        for (lang, last, expected) in [
            (Language::En, "3", "a, b or 3"),
            (Language::Es, "3", "a, b o 3"),
            (Language::Es, "8", "a, b u 8"),
            (Language::Es, "11", "a, b u 11"),
            (Language::Es, "110", "a, b o 110"),
            (Language::Fr, "3", "a, b ou 3"),
            (Language::De, "3", "a, b oder 3"),
            (Language::Pt, "3", "a, b ou 3"),
            (Language::It, "3", "a, b o 3"),
        ] {
            assert_eq!(lang.either(&list(last)), expected);
        }
    }

    #[test]
    fn the_first_known_language_of_the_user_is_chosen() {
        let first = |tags: &[&str]| {
            let tags: Vec<String> = tags.iter().map(|tag| tag.to_string()).collect();
            Language::first_of(&tags)
        };
        assert_eq!(first(&["es-ES", "en-US"]), Language::Es);
        assert_eq!(first(&["ca-ES", "es-ES", "en-GB"]), Language::Es);
        assert_eq!(first(&["pt_PT.UTF-8"]), Language::Pt);
        assert_eq!(first(&["DE"]), Language::De);
        assert_eq!(first(&["ja-JP", "zh-Hans-CN"]), Language::En);
        // Estonian and Filipino are not Spanish or Italian.
        assert_eq!(first(&["est", "fil", ""]), Language::En);
        assert_eq!(first(&[]), Language::En);
        for lang in Language::ALL {
            assert_eq!(Language::parse(lang.code()).unwrap(), lang);
        }
        assert!(Language::parse("xx").is_err());
    }

    /// `write!("\r{line:<60}")` hides the previous line only up to there.
    #[test]
    fn the_progress_line_fits_in_every_language() {
        for lang in Language::ALL {
            let console = &lang.texts().console;
            let number = lang.integer(1_000_000);
            let line = (console.checking)(&number, &number, &lang.percent(100));
            let line = line + &(console.time_left)(&lang.integer(9999));
            assert!(line.chars().count() <= 60, "{line}");
        }
    }

    /// The advice names a label of the report: it must be that label.
    #[test]
    fn advice_names_labels_as_they_are_written() {
        for lang in Language::ALL {
            let texts = lang.texts();
            let one = texts.viewing.three_d_one;
            let several = texts.viewing.three_d_several;
            assert!(one.contains(texts.roles.volume), "{one}");
            assert!(several.contains(texts.page.best_for_3d), "{several}");
        }
    }
}
