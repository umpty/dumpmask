//! What a column calls equal. Every rule here was asked of the servers, for
//! all of their collations, and `tests/real` asks them again.
//!
//! Two values that become the same invented value have to be equal for the
//! server, or a unique key breaks. So a rule may say too little: then two equal
//! values, spelled in different ways, get different invented ones.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Which letters of the alphabet are the same one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Letters {
    AllDiffer,
    /// `i` and `y` are one letter in Lithuanian, and `ch` can equal `c`: so
    /// `h` has no place.
    Lithuanian,
    /// These letters are equal to others in ways that a table cannot say: in
    /// MySQL and not in MariaDB, or a capital to the small letter of another.
    Without(&'static [u8]),
    /// `i` and `j` are one letter in Latin, and `u` and `v`.
    Latin,
    /// This letter and its capital are two letters: `i` in Turkish, `j` and `t`
    /// by faults in the tables of `cp866` and `latin7`.
    Apart(char),
    /// `m` and `n` are one letter by a fault in the table of `macce`.
    Macce,
}

/// Which capitals outside `A` to `Z` equal their small letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Capitals {
    None,
    /// Those that are equal in all one-byte character sets.
    Shared,
    All,
}

/// Which letters with an accent equal the ones without.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Accents {
    Count,
    /// Those on which `latin1` and the character sets of Unicode agree.
    Shared,
    /// Those of `latin1_swedish_ci`, where `ü` is a `y`.
    Swedish,
    Ignored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Collation {
    letters: Letters,
    capitals: Capitals,
    /// Whether a letter with an accent never equals the one without.
    counts_accents: bool,
    accents: Accents,
    /// The places in [`APART`] of small letters whose capital is another one.
    apart: [bool; APART.len()],
    /// Whether a capital never equals its small letter.
    counts_case: bool,
    /// Two letters that count as one, unless only the second is a capital.
    pairs: &'static [&'static str],
}

/// The pairs, by the words in the names of the collations.
const PAIRS: &[(&[&str], &[&str])] = &[
    (&["czech", "lithuanian", "slovak"], &["ch"]),
    (&["danish", "da", "nb", "nn"], &["aa"]),
    (&["spanish2", "trad"], &["ch", "ll"]),
    (&["croatian", "hr", "bs", "latn"], &["lj", "nj"]),
    (&["hu"], &["cs", "dz", "gy", "ly", "ny", "sz", "ty", "zs"]),
];

/// Character sets that tell capitals outside `A` to `Z` from small letters,
/// also in collations without case.
const COUNT_CAPITALS: &[&str] = &[
    "big5", "cp932", "eucjpms", "euckr", "gb2312", "gbk", "hp8", "sjis", "ujis",
];

/// Collations for no language in particular. The others tell some letters with
/// accents apart, each of them other ones.
const WITHOUT_ACCENTS: &[&str] = &[
    "general_ci",
    "general_nopad_ci",
    "unicode_ci",
    "unicode_nopad_ci",
    "unicode_520_ci",
    "unicode_520_nopad_ci",
    "0900_ai_ci",
    "uca1400_ai_ci",
    "uca1400_nopad_ai_ci",
];

/// All letters that are apart from their capital in some collation.
const APART: [char; 3] = ['i', 'j', 't'];
/// The letters that some language has in a pair or in another place.
const UNSURE_LETTERS: &[u8] = b"hijmntuvy";
const UNSURE_PAIRS: &[&str] = &[
    "aa", "ch", "cs", "dz", "gy", "lj", "ll", "ly", "nj", "ny", "sz", "ty", "zs",
];

const CHARSETS: &[&str] = &[
    "armscii8", "ascii", "big5", "binary", "cp1250", "cp1251", "cp1256", "cp1257", "cp850",
    "cp852", "cp866", "cp932", "dec8", "eucjpms", "euckr", "gb18030", "gb2312", "gbk", "geostd8",
    "greek", "hebrew", "hp8", "keybcs2", "koi8r", "koi8u", "latin1", "latin2", "latin5", "latin7",
    "macce", "macroman", "sjis", "swe7", "tis620", "ucs2", "ujis", "utf16", "utf16le", "utf32",
    "utf8", "utf8mb3", "utf8mb4", "uca1400",
];
const LONGEST_NAME: usize = 64;

/// Whether a word names a character set or a collation.
pub(crate) fn is_name(word: &str) -> bool {
    let (charset, rest) = word.split_once('_').unwrap_or((word, ""));
    let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    CHARSETS.contains(&charset.to_lowercase().as_str())
        && word.len() <= LONGEST_NAME
        && rest.bytes().all(is_word)
}

impl Collation {
    pub(crate) fn new(name: &str) -> Self {
        let name = name.to_lowercase();
        let (charset, rest) = name.split_once('_').unwrap_or((&name, ""));
        let is_unicode = charset.starts_with("utf") || charset == "ucs2";
        let has = |words: &[&str]| rest.split('_').any(|word| words.contains(&word));
        let counts_case = rest.ends_with("_cs");
        let counts_accents = has(&["bin", "as"]) || (counts_case && !has(&["ai"]));
        let letters = if has(&["turkish", "tr"]) && !counts_case && !has(&["bin"]) {
            Letters::Apart('i')
        } else if charset == "cp866" && rest.starts_with("general") {
            Letters::Apart('j')
        } else if charset == "latin7" && rest.starts_with("general") && !counts_case {
            Letters::Apart('t')
        } else if charset == "macce" && !has(&["bin"]) {
            Letters::Macce
        } else if !is_unicode || counts_accents {
            Letters::AllDiffer
        } else if has(&["lv"]) {
            Letters::Without(b"iy")
        } else if counts_case && has(&["lithuanian"]) {
            Letters::Without(b"hiy")
        } else if counts_case && has(&["roman"]) {
            Letters::Without(b"ijuv")
        } else if has(&["lithuanian", "lt"]) {
            Letters::Lithuanian
        } else if has(&["roman", "la"]) {
            Letters::Latin
        } else {
            Letters::AllDiffer
        };
        let pairs = PAIRS
            .iter()
            .find(|(words, _)| is_unicode && has(words))
            .map_or(&[][..], |(_, pairs)| *pairs);
        let capitals = if COUNT_CAPITALS.contains(&charset) || has(&["tr"]) {
            Capitals::None
        } else if is_unicode {
            Capitals::All
        } else {
            Capitals::Shared
        };
        let accents = if is_unicode && WITHOUT_ACCENTS.contains(&rest) {
            Accents::Ignored
        } else if charset == "latin1" && matches!(rest, "swedish_ci" | "swedish_nopad_ci") {
            Accents::Swedish
        } else {
            Accents::Count
        };
        Self {
            pairs,
            letters,
            capitals,
            counts_accents,
            accents,
            apart: APART.map(|letter| letters == Letters::Apart(letter)),
            counts_case: name.is_empty() || has(&["bin", "cs", "binary"]),
        }
    }

    /// One rule for columns that are joined, each with whether it has a unique
    /// key. It calls equal what the join does, as long as no key breaks.
    pub(crate) fn of_group(members: &[(Self, bool)]) -> Self {
        let Some((first, _)) = members.first() else {
            return Self::new("");
        };
        let all = || members.iter().map(|(collation, _)| *collation);
        let strict = || {
            let is_strict = |(collation, is_unique): &&(Self, bool)| {
                *is_unique || collation.counts_accents || collation.counts_case
            };
            members
                .iter()
                .filter(is_strict)
                .map(|(collation, _)| *collation)
        };
        if all().all(|collation| collation == *first) {
            return *first;
        }
        let has = |accents| all().any(|collation| collation.accents == accents);
        let accents = if strict().any(|collation| collation.accents == Accents::Count) {
            Accents::Count
        } else if has(Accents::Ignored)
            && strict().all(|collation| collation.accents == Accents::Ignored)
        {
            Accents::Ignored
        } else if has(Accents::Ignored) || has(Accents::Swedish) {
            Accents::Shared
        } else {
            Accents::Count
        };
        let capitals = strict().map(|collation| collation.capitals).min();
        let capitals = capitals.or_else(|| all().map(|collation| collation.capitals).max());
        let is_same = |other: Self| other.letters == first.letters && other.pairs == first.pairs;
        let (letters, pairs) = if all().all(is_same) {
            (first.letters, first.pairs)
        } else {
            (Letters::Without(UNSURE_LETTERS), UNSURE_PAIRS)
        };
        Self {
            letters,
            pairs,
            accents,
            capitals: capitals.unwrap_or(Capitals::None),
            apart: std::array::from_fn(|place| all().any(|collation| collation.apart[place])),
            counts_accents: all().any(|collation| collation.counts_accents),
            counts_case: all().any(|collation| collation.counts_case),
        }
    }

    /// Whether two values can differ in their capitals only.
    pub(crate) fn counts_case(self) -> bool {
        self.counts_case
    }

    /// Whether it ignores more than what all collations ignore.
    pub(crate) fn ignores_spelling(self) -> bool {
        self.accents != Accents::Count || (!self.counts_case && self.capitals == Capitals::All)
    }

    /// How many letters of the alphabet there are.
    pub(crate) fn letters(self) -> u32 {
        match self.letters {
            Letters::AllDiffer => 26,
            Letters::Macce => 25,
            Letters::Latin | Letters::Lithuanian => 24,
            Letters::Without(letters) => 26 - u32::try_from(letters.len()).unwrap_or(0),
            Letters::Apart(_) => 27,
        }
    }

    fn absent(self) -> &'static [u8] {
        match self.letters {
            Letters::AllDiffer | Letters::Apart(_) => b"",
            Letters::Lithuanian => b"hy",
            Letters::Latin => b"jv",
            Letters::Without(letters) => letters,
            Letters::Macce => b"n",
        }
    }

    /// Whether some plain letters have no place in the alphabet.
    pub(crate) fn has_gaps(self) -> bool {
        matches!(self.letters, Letters::Without(_) | Letters::Lithuanian)
    }

    /// Whether this is a capital that is not equal to its small letter.
    fn is_apart(self, character: char) -> bool {
        matches!(self.letters, Letters::Apart(letter) if letter.to_ascii_uppercase() == character)
    }

    /// The place of a letter in the alphabet, or `None` for a character that
    /// is no plain letter to this collation.
    pub(crate) fn place(self, character: char) -> Option<u32> {
        let character = self.plain(character);
        if !character.is_ascii_alphabetic() {
            return None;
        }
        if self.is_apart(character) {
            return Some(26);
        }
        let letter = match (self.letters, character.to_ascii_lowercase() as u8) {
            (Letters::Without(letters), letter) if letters.contains(&letter) => return None,
            (Letters::Lithuanian, b'h') => return None,
            (Letters::Lithuanian, b'y') | (Letters::Latin, b'j') => b'i',
            (Letters::Latin, b'v') => b'u',
            (Letters::Macce, b'n') => b'm',
            (_, letter) => letter,
        };
        let absent = self.absent().iter().filter(|absent| **absent < letter);
        Some(u32::from(letter - b'a') - u32::try_from(absent.count()).unwrap_or(0))
    }

    /// The letter at a place, as a capital when asked and possible.
    pub(crate) fn letter(self, place: u32, is_capital: bool) -> char {
        if let (Letters::Apart(letter), 26) = (self.letters, place) {
            return letter.to_ascii_uppercase();
        }
        let absent = self.absent();
        let letter = (b'a'..=b'z')
            .filter(|letter| !absent.contains(letter))
            .nth(place as usize)
            .map_or('a', char::from);
        if is_capital && self.letters != Letters::Apart(letter) {
            letter.to_ascii_uppercase()
        } else {
            letter
        }
    }

    /// Whether two letters are one of the pairs, written so that they are not.
    pub(crate) fn splits_pair(self, first: char, second: char) -> bool {
        let is_split = first.is_ascii_lowercase() && second.is_ascii_uppercase();
        let is_pair = |pair: &&str| pair.chars().eq([first, second.to_ascii_lowercase()]);
        is_split && self.pairs.iter().any(is_pair)
    }

    /// A character as it is compared, without its case. Asked for what other
    /// collations agree on, it is the same in nearly all of them.
    pub(crate) fn lower(self, character: char, is_agreed: bool) -> char {
        let is_letter = |letter: &char| letter.to_ascii_uppercase() == character;
        let apart = APART.iter().position(is_letter);
        match (character, apart.filter(|place| self.apart[*place])) {
            ('I', Some(_)) => '\u{131}',
            // Characters that no text has.
            (_, Some(1)) => '\u{e000}',
            (_, Some(_)) => '\u{e002}',
            ('\u{130}', _) if self.apart[0] && !self.counts_accents => 'i',
            _ => {
                let has_small = match self.capitals {
                    _ if character.is_ascii() => true,
                    Capitals::None => false,
                    Capitals::All if !is_agreed => is_capital_in_unicode(character),
                    Capitals::Shared | Capitals::All => is_capital_everywhere(character),
                };
                if has_small {
                    small_letter(character)
                } else {
                    character
                }
            }
        }
    }

    /// The same without accents, where the collation ignores them.
    pub(crate) fn plain(self, character: char) -> char {
        let is_shared = matches!(character,
            '\u{c0}'..='\u{c3}' | '\u{c7}'..='\u{cf}' | '\u{d1}'..='\u{d5}'
            | '\u{d9}'..='\u{db}' | '\u{e0}'..='\u{e3}' | '\u{e7}'..='\u{ef}'
            | '\u{f1}'..='\u{f5}' | '\u{f9}'..='\u{fb}');
        match (self.accents, character) {
            (Accents::Count, _) => character,
            (Accents::Swedish, '\u{fc}' | '\u{fd}') => 'y',
            (Accents::Swedish, '\u{dc}' | '\u{dd}') => 'Y',
            (Accents::Swedish, '\u{f0}') => 'd',
            (Accents::Swedish, '\u{d0}') => 'D',
            (Accents::Shared | Accents::Swedish, _) if !is_shared => character,
            _ => without_accent(character),
        }
    }
}

fn is_capital_in_unicode(character: char) -> bool {
    matches!(character,
        '\u{c0}'..='\u{12f}' | '\u{132}'..='\u{17f}'
        | '\u{391}'..='\u{3a9}' | '\u{400}'..='\u{42f}')
}

/// Without the letters that at least one table forgot, such as `Š` in `latin1`.
fn is_capital_everywhere(character: char) -> bool {
    matches!(character,
        '\u{c0}'..='\u{de}' | '\u{391}'..='\u{3a9}' | '\u{410}'..='\u{42f}')
        && !matches!(character, '\u{cb}' | '\u{ce}' | '\u{d8}' | '\u{3a3}')
}

fn small_letter(character: char) -> char {
    let mut small = character.to_lowercase();
    match (small.next(), small.next()) {
        (Some(small), None) => small,
        _ => character,
    }
}

/// The plain letter below an accent. Characters that some server tells apart
/// from it, or that stand for two letters, stay.
fn without_accent(character: char) -> char {
    let is_agreed = matches!(character, '\u{c0}'..='\u{17f}' | '\u{1e00}'..='\u{1e99}' | '\u{1ea0}'..='\u{1ef9}');
    if !is_agreed {
        return character;
    }
    let mut letters = std::iter::once(character)
        .nfd()
        .filter(|part| !is_combining_mark(*part));
    match (letters.next(), letters.next()) {
        (Some(letter), None) if letter.is_ascii_alphabetic() => letter,
        _ => character,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: &[&str] = &[
        "utf8mb4_0900_ai_ci",
        "utf8mb4_bin",
        "utf8mb4_lt_0900_ai_ci",
        "utf8mb3_lithuanian_ci",
        "utf8mb3_roman_ci",
        "utf8mb4_tr_0900_ai_ci",
        "macce_general_ci",
        "cp866_general_ci",
        "latin7_general_ci",
        "",
    ];

    #[test]
    fn every_place_has_one_letter() {
        for name in NAMES {
            let collation = Collation::new(name);
            for place in 0..collation.letters() {
                let letter = collation.letter(place, false);
                assert_eq!(collation.place(letter), Some(place), "{name} {letter}");
                let capital = collation.letter(place, true);
                assert_eq!(collation.place(capital), Some(place), "{name} {capital}");
            }
            for letter in ('a'..='z').chain('A'..='Z') {
                let place = collation.place(letter).unwrap_or(0);
                assert!(place < collation.letters());
            }
        }
    }

    #[test]
    fn one_rule_for_a_group_breaks_no_key() {
        let group = |members: &[(&str, bool)]| {
            let members: Vec<_> = members
                .iter()
                .map(|(name, is_unique)| (Collation::new(name), *is_unique))
                .collect();
            Collation::of_group(&members)
        };
        let plain = |collation: Collation| {
            let letters = "\u{e9}\u{fc}\u{17e}".chars();
            letters
                .map(|letter| collation.plain(letter))
                .collect::<String>()
        };
        let unicode = "utf8mb4_0900_ai_ci";
        let swedish = "latin1_swedish_ci";
        assert_eq!(plain(group(&[(unicode, true), (swedish, false)])), "euz");
        assert_eq!(
            plain(group(&[(swedish, true), (unicode, true)])),
            "e\u{fc}\u{17e}"
        );
        assert_eq!(
            plain(group(&[(swedish, true), (swedish, false)])),
            "ey\u{17e}"
        );
        assert_eq!(
            plain(group(&[(unicode, false), ("utf8mb4_bin", false)])),
            "\u{e9}\u{fc}\u{17e}"
        );
        let mixed = group(&[(unicode, true), ("utf8mb4_lt_0900_ai_ci", true)]);
        assert_eq!(mixed.place('y'), None);
        assert!(mixed.has_gaps());
        let apart = group(&[(unicode, false), (swedish, true)]);
        assert_eq!(apart.lower('\u{160}', false), '\u{160}');
        let cyrillic = group(&[(unicode, false), ("cp866_general_ci", true)]);
        assert_ne!(cyrillic.lower('J', false), 'j');
        assert_eq!(cyrillic.lower('T', false), 't');
        assert_eq!(group(&[]), Collation::new(""));
    }

    #[test]
    fn folds_what_the_collation_ignores() {
        let place = |name, character| Collation::new(name).place(character);
        assert_eq!(place("utf8mb4_0900_ai_ci", '\u{e9}'), Some(4));
        assert_eq!(place("utf8mb4_uca1400_ai_ci", '\u{1ebf}'), Some(4));
        for name in [
            "utf8mb4_0900_as_ci",
            "utf8mb4_bin",
            "utf8mb4_sv_0900_ai_ci",
            "latin1_general_ci",
        ] {
            assert_eq!(place(name, '\u{e9}'), None, "{name}");
        }
        assert_eq!(place("utf8mb4_0900_ai_ci", '\u{140}'), None);
        assert_eq!(place("utf8mb4_lv_0900_ai_ci", 'y'), None);
        let turkish = Collation::new("utf8mb4_turkish_ci");
        assert_ne!(turkish.place('I'), turkish.place('i'));
        assert_eq!(turkish.lower('I', false), '\u{131}');
        assert!(Collation::new("utf8mb4_hr_0900_ai_ci").splits_pair('n', 'J'));
        assert!(!Collation::new("utf8mb4_hr_0900_ai_ci").splits_pair('N', 'j'));
        assert!(!Collation::new("utf8mb4_0900_ai_ci").splits_pair('n', 'J'));
        let lower = |name, character| Collation::new(name).lower(character, false);
        assert_eq!(lower("", '\u{416}'), '\u{436}');
        assert_eq!(lower("", '\u{1e9e}'), '\u{1e9e}');
        assert_eq!(lower("latin1_swedish_ci", '\u{160}'), '\u{160}');
        assert_eq!(lower("latin1_swedish_ci", '\u{c9}'), '\u{e9}');
        assert_eq!(lower("utf8mb4_general_ci", '\u{160}'), '\u{161}');
        assert_eq!(lower("ujis_japanese_ci", '\u{c9}'), '\u{c9}');
    }
}
