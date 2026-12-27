//! The scripts of the page, in the order in which it needs them.

macro_rules! scripts {
    ($($name:literal),* $(,)?) => {
        [$((concat!($name, ".js"), include_str!(concat!($name, ".js")))),*]
    };
}

/// The name of each one and what is in it.
pub(super) const SCRIPTS: [(&str, &str); 20] = scripts![
    "alive", "common", "cine", "grey", "roi", "measures", "outline", "voi", "ruler", "loader",
    "framing", "hands", "panel", "planes", "link", "match", "cross", "fusion", "saver", "viewer",
];

pub(super) fn named(name: &str) -> Option<&'static str> {
    let found = SCRIPTS.iter().find(|(one, _)| *one == name);
    found.map(|&(_, text)| text)
}
