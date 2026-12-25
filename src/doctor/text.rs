//! Small helpers to write whole sentences instead of `archivo(s)`.

use super::Language;

/// "1 imagen" or "300 imágenes".
pub(crate) fn count(
    lang: Language,
    n: usize,
    spanish: (&str, &str),
    english: (&str, &str),
) -> String {
    let (one, many) = match lang {
        Language::Es => spanish,
        Language::En => english,
    };
    format!("{n} {}", if n == 1 { one } else { many })
}

pub(crate) fn images(lang: Language, n: usize) -> String {
    count(lang, n, ("imagen", "imágenes"), ("image", "images"))
}

/// Picks the singular or plural sentence and puts the number where `{}` is.
pub(crate) fn sentence(
    lang: Language,
    n: usize,
    spanish: (&str, &str),
    english: (&str, &str),
) -> String {
    let (one, many) = match lang {
        Language::Es => spanish,
        Language::En => english,
    };
    (if n == 1 { one } else { many }).replace("{}", &n.to_string())
}

/// "a, b y c".
pub(crate) fn join(lang: Language, items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [start @ .., last] => {
            // "e" before the sound "i", as Spanish requires.
            let starts_with_i = last.to_lowercase().starts_with('i');
            let and = match lang {
                Language::En => "and",
                Language::Es if starts_with_i => "e",
                Language::Es => "y",
            };
            format!("{} {and} {last}", start.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_agree_with_their_nouns() {
        assert_eq!(images(Language::Es, 1), "1 imagen");
        assert_eq!(images(Language::En, 2), "2 images");
        let list = ["a", "b", "imagen"].map(str::to_string);
        assert_eq!(join(Language::Es, &list), "a, b e imagen");
        assert_eq!(join(Language::En, &list), "a, b and imagen");
    }
}
