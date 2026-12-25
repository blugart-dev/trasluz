//! Text in the character set that a file declares (0008,0005).

/// Bytes of sets that are not known here become `UNKNOWN + byte`, in the
/// private use area: equal texts stay equal and nothing is lost, but it is
/// plain that they were not understood.
const UNKNOWN: u32 = 0xE000;

pub(crate) fn is_unknown_character(ch: char) -> bool {
    (UNKNOWN..UNKNOWN + 0x100).contains(&u32::from(ch))
}

/// A set with one byte per character: what 0xA0 to 0xFF stand for. The rest
/// is ASCII.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Table(&'static str);

/// What most files without a declaration are really written in.
const LATIN_1: Table = Table(
    "\u{A0}¡¢£¤¥¦§¨©ª«¬\u{AD}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ",
);

/// Half-width Japanese.
const KATAKANA: Table = Table(
    "\u{FFFD}｡｢｣､･ｦｧｨｩｪｫｬｭｮｯｰｱｲｳｴｵｶｷｸｹｺｻｼｽｾｿﾀﾁﾂﾃﾄﾅﾆﾇﾈﾉﾊﾋﾌﾍﾎﾏﾐﾑﾒﾓﾔﾕﾖﾗﾘﾙﾚﾛﾜﾝﾞﾟ\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}",
);

/// ISO registration number, last byte of the escape sequence that selects the
/// set in the upper half, and table.
const TABLES: &[(u32, u8, Table)] = &[
    (100, b'A', LATIN_1),
    // Latin 2, Central Europe.
    (
        101,
        b'B',
        Table(
            "\u{A0}Ą˘Ł¤ĽŚ§¨ŠŞŤŹ\u{AD}ŽŻ°ą˛ł´ľśˇ¸šşťź˝žżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙",
        ),
    ),
    // Latin 3.
    (
        109,
        b'C',
        Table(
            "\u{A0}Ħ˘£¤\u{FFFD}Ĥ§¨İŞĞĴ\u{AD}\u{FFFD}Ż°ħ²³´µĥ·¸ışğĵ½\u{FFFD}żÀÁÂ\u{FFFD}ÄĊĈÇÈÉÊËÌÍÎÏ\u{FFFD}ÑÒÓÔĠÖ×ĜÙÚÛÜŬŜßàáâ\u{FFFD}äċĉçèéêëìíîï\u{FFFD}ñòóôġö÷ĝùúûüŭŝ˙",
        ),
    ),
    // Latin 4, Baltic.
    (
        110,
        b'D',
        Table(
            "\u{A0}ĄĸŖ¤ĨĻ§¨ŠĒĢŦ\u{AD}Ž¯°ą˛ŗ´ĩļˇ¸šēģŧŊžŋĀÁÂÃÄÅÆĮČÉĘËĖÍÎĪĐŅŌĶÔÕÖ×ØŲÚÛÜŨŪßāáâãäåæįčéęëėíîīđņōķôõö÷øųúûüũū˙",
        ),
    ),
    // Cyrillic.
    (
        144,
        b'L',
        Table(
            "\u{A0}ЁЂЃЄЅІЇЈЉЊЋЌ\u{AD}ЎЏАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя№ёђѓєѕіїјљњћќ§ўџ",
        ),
    ),
    // Arabic.
    (
        127,
        b'G',
        Table(
            "\u{A0}\u{FFFD}\u{FFFD}\u{FFFD}¤\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}،\u{AD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}؛\u{FFFD}\u{FFFD}\u{FFFD}؟\u{FFFD}ءآأؤإئابةتثجحخدذرزسشصضطظعغ\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}ـفقكلمنهوىي\u{64B}\u{64C}\u{64D}\u{64E}\u{64F}\u{650}\u{651}\u{652}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}",
        ),
    ),
    // Greek.
    (
        126,
        b'F',
        Table(
            "\u{A0}‘’£€₯¦§¨©ͺ«¬\u{AD}\u{FFFD}―°±²³΄΅Ά·ΈΉΊ»Ό½ΎΏΐΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡ\u{FFFD}ΣΤΥΦΧΨΩΪΫάέήίΰαβγδεζηθικλμνξοπρςστυφχψωϊϋόύώ\u{FFFD}",
        ),
    ),
    // Hebrew.
    (
        138,
        b'H',
        Table(
            "\u{A0}\u{FFFD}¢£¤¥¦§¨©×«¬\u{AD}®¯°±²³´µ¶·¸¹÷»¼½¾\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}‗אבגדהוזחטיךכלםמןנסעףפץצקרשת\u{FFFD}\u{FFFD}\u{200E}\u{200F}\u{FFFD}",
        ),
    ),
    // Latin 5, Turkish.
    (
        148,
        b'M',
        Table(
            "\u{A0}¡¢£¤¥¦§¨©ª«¬\u{AD}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏĞÑÒÓÔÕÖ×ØÙÚÛÜİŞßàáâãäåæçèéêëìíîïğñòóôõö÷øùúûüışÿ",
        ),
    ),
    // Latin 9.
    (
        203,
        b'b',
        Table(
            "\u{A0}¡¢£€¥Š§š©ª«¬\u{AD}®¯°±²³Žµ¶·ž¹º»ŒœŸ¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ",
        ),
    ),
    // Thai.
    (
        166,
        b'T',
        Table(
            "\u{A0}กขฃคฅฆงจฉชซฌญฎฏฐฑฒณดตถทธนบปผฝพฟภมยรฤลฦวศษสหฬอฮฯะ\u{E31}\u{E32}\u{E33}\u{E34}\u{E35}\u{E36}\u{E37}\u{E38}\u{E39}\u{E3A}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}฿เแโใไๅๆ\u{E47}\u{E48}\u{E49}\u{E4A}\u{E4B}\u{E4C}\u{E4D}\u{E4E}๏๐๑๒๓๔๕๖๗๘๙๚๛\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}",
        ),
    ),
    (13, b'I', KATAKANA),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Upper {
    Known(Table),
    /// Chinese, Korean and Japanese sets, with several bytes per character.
    Unknown,
}

impl Upper {
    fn decode(self, byte: u8) -> char {
        let table = match self {
            _ if byte < 0x80 => return char::from(byte),
            Self::Unknown => {
                return char::from_u32(UNKNOWN + u32::from(byte)).unwrap_or('\u{FFFD}');
            }
            Self::Known(table) => table,
        };
        usize::from(byte)
            .checked_sub(0xA0)
            .map_or(char::from(byte), |at| {
                table.0.chars().nth(at).unwrap_or('\u{FFFD}')
            })
    }
}

/// The value of Specific Character Set.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CharacterSet(Upper);

impl Default for CharacterSet {
    fn default() -> Self {
        Self(Upper::Known(LATIN_1))
    }
}

impl CharacterSet {
    pub(crate) fn from_value(value: &[u8]) -> Self {
        // Only the first value is in force from the start of each text; the
        // others are selected with escape sequences.
        let first = value.split(|byte| *byte == b'\\').next().unwrap_or(value);
        let name: String = first
            .iter()
            .filter(|byte| byte.is_ascii_alphanumeric())
            .map(|byte| char::from(byte.to_ascii_uppercase()))
            .collect();
        if name.starts_with("GB") {
            return Self(Upper::Unknown);
        }
        let number = name.rsplit("IR").next().and_then(|text| text.parse().ok());
        match TABLES.iter().find(|(known, ..)| Some(*known) == number) {
            Some((.., table)) => Self(Upper::Known(*table)),
            None => Self::default(),
        }
    }

    /// Never fails: a wrong declaration gives odd letters, not a lost text.
    pub(crate) fn decode(self, value: &[u8]) -> String {
        const ESCAPE: u8 = 0x1B;
        let text = match std::str::from_utf8(value) {
            // Text that is good UTF-8 by chance in another set is very rare;
            // UTF-8 under a wrong declaration is not.
            Ok(text) if !value.contains(&ESCAPE) => text.to_string(),
            _ => {
                let mut upper = self.0;
                // Sets of several bytes may also take the place of ASCII.
                let mut lower_unknown = false;
                let mut text = String::with_capacity(value.len());
                let mut at = 0;
                while at < value.len() {
                    if value[at] == ESCAPE {
                        let end = value[at + 1..]
                            .iter()
                            .position(|byte| (0x30..0x7F).contains(byte))
                            .map_or(value.len(), |last| at + last + 2);
                        match &value[at + 1..end] {
                            [b'(', _] => lower_unknown = false,
                            [b'-', set] => {
                                upper = TABLES
                                    .iter()
                                    .find(|(_, code, _)| code == set)
                                    .map_or(Upper::Unknown, |(.., table)| Upper::Known(*table));
                            }
                            [b')', b'I'] => upper = Upper::Known(KATAKANA),
                            [b'$', b')', _] => upper = Upper::Unknown,
                            [b'$', ..] => lower_unknown = true,
                            _ => {}
                        }
                        at = end;
                        continue;
                    }
                    let byte = value[at];
                    text.push(if lower_unknown && byte > b' ' {
                        Upper::Unknown.decode(byte | 0x80)
                    } else {
                        upper.decode(byte)
                    });
                    at += 1;
                }
                text
            }
        };
        text.trim_matches(|ch: char| ch == '\0' || ch.is_ascii_whitespace())
            .to_string()
    }

    /// For people to read: what is not understood shows as such.
    pub(crate) fn decode_readable(self, value: &[u8]) -> String {
        self.decode(value).replace(is_unknown_character, "\u{FFFD}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_in_their_set() {
        for (set, value, expected) in [
            (&b""[..], &b"PE\xD1A^JOS\xC9 "[..], "PEÑA^JOSÉ"),
            (b"ISO_IR 100", b"GARC\xCDA^ANA", "GARCÍA^ANA"),
            (b"ISO_IR 192 ", "PEÑA^JOSÉ".as_bytes(), "PEÑA^JOSÉ"),
            // Wrong declarations.
            (b"ISO_IR 100", "PEÑA".as_bytes(), "PEÑA"),
            (b"ISO_IR 192", b"PE\xD1A", "PEÑA"),
            (b"ISO 8859-1", b"PE\xD1A", "PEÑA"),
            (b"ISO_IR 101", b"KOWALSKI^\xA3UKASZ", "KOWALSKI^ŁUKASZ"),
            (b"ISO_IR 144", b"\xBB\xEEce\xDC\xD1yp\xD3", "Люceмбypг"),
            (
                b"ISO_IR 126",
                b"\xC4\xE9\xEF\xED\xF5\xF3\xE9\xEF\xF2",
                "Διονυσιος",
            ),
            (b"ISO_IR 148", b"\xDDZM\xDDR", "İZMİR"),
            (
                b"ISO 2022 IR 6\\ISO 2022 IR 100",
                b"GARC\x1B-A\xCDA^ANA",
                "GARCÍA^ANA",
            ),
        ] {
            let set_name = String::from_utf8_lossy(set);
            let text = CharacterSet::from_value(set).decode(value);
            assert_eq!(text, expected, "{set_name}");
        }
    }

    #[test]
    fn sets_that_are_not_known_keep_the_difference() {
        let japanese = CharacterSet::from_value(b"\\ISO 2022 IR 87");
        let one = japanese.decode(b"Yamada^Tarou=\x1B$B;3ED\x1B(B^\x1B$BB@O:\x1B(B");
        let other = japanese.decode(b"Yamada^Tarou=\x1B$B;3ED\x1B(B^\x1B$B<!O:\x1B(B");
        assert!(one.starts_with("Yamada^Tarou=") && one != other);
        assert!(one.chars().any(is_unknown_character) && one.contains('^'));
        let chinese = CharacterSet::from_value(b"GB18030");
        assert!(
            chinese
                .decode(b"\xCD\xF5")
                .chars()
                .all(is_unknown_character)
        );
        assert_eq!(
            chinese.decode_readable(b"CT \xCD\xF5"),
            "CT \u{FFFD}\u{FFFD}"
        );
    }

    #[test]
    fn any_bytes_give_some_text() {
        for (number, ..) in TABLES {
            let set = CharacterSet::from_value(format!("ISO_IR {number}").as_bytes());
            let all: Vec<u8> = (0..=255).chain([0x1B]).chain([0x1B, b'$']).collect();
            assert!(set.decode(&all).chars().count() > 200, "{number}");
        }
        for table in TABLES.iter().map(|(.., table)| table) {
            assert_eq!(table.0.chars().count(), 96);
        }
    }
}
