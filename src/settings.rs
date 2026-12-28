//! The words and values in a definition that are known, and a look at all the
//! others. `docs/definitions.md` says it in words.

use std::ops::Range;

use crate::error::Result;
use crate::lexer::{Kind, unquote};
use crate::statement::{Cursor, Statement};

/// More digits than this can be a real number.
const LONGEST_HARMLESS_NUMBER: usize = 4;
const LONGEST_HARMLESS_TEXT: usize = 2;

/// What code holds besides names and words of the language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Content {
    Nothing,
    /// Texts and numbers that are too short to be a value of a person. They
    /// are copied, and the report names them.
    Short,
    /// Texts, long numbers or comments that can be a real value.
    Text,
}

/// Words with the values that are known for them.
pub(crate) type Setting = (&'static str, Known);

#[derive(Clone, Copy)]
pub(crate) enum Known {
    /// It has no value.
    Alone,
    Number,
    Words(&'static [&'static str]),
    /// A name of something in the database.
    Name,
    /// Names of tables, in brackets.
    Names,
}

const ON: Known = Known::Words(&["on", "off", "yes", "no", "0", "1", "default"]);
/// All settings of a table that say nothing about its rows.
pub(crate) const TABLE_SETTINGS: &[Setting] = &[
    (
        "engine",
        Known::Words(&[
            "innodb",
            "myisam",
            "aria",
            "memory",
            "heap",
            "csv",
            "archive",
            "blackhole",
            "merge",
            "mrg_myisam",
            "mrg_aria",
            "federated",
            "ndb",
            "ndbcluster",
            "rocksdb",
            "tokudb",
            "spider",
            "connect",
            "columnstore",
            "s3",
            "mroonga",
            "sequence",
            "xtradb",
            "duckdb",
        ]),
    ),
    ("auto_increment", Known::Number),
    ("autoextend_size", Known::Number),
    ("avg_row_length", Known::Number),
    ("checksum", ON),
    ("table_checksum", ON),
    ("compression", Known::Words(&["zlib", "lz4", "none", ""])),
    ("delay_key_write", ON),
    ("encryption", Known::Words(&["y", "n"])),
    ("encrypted", ON),
    ("encryption_key_id", Known::Number),
    ("insert_method", Known::Words(&["no", "first", "last"])),
    ("key_block_size", Known::Number),
    ("max_rows", Known::Number),
    ("min_rows", Known::Number),
    ("pack_keys", ON),
    ("page_checksum", ON),
    ("page_compressed", ON),
    ("page_compression_level", Known::Number),
    (
        "row_format",
        Known::Words(&[
            "default",
            "dynamic",
            "fixed",
            "compressed",
            "redundant",
            "compact",
            "page",
            "tokudb_default",
        ]),
    ),
    ("sequence", ON),
    ("stats_auto_recalc", ON),
    ("stats_persistent", ON),
    ("stats_sample_pages", Known::Number),
    ("stats_sample_pages", ON),
    ("storage", Known::Words(&["disk", "memory", "default"])),
    ("tablespace", Known::Name),
    ("transactional", ON),
    ("union", Known::Names),
    ("with system versioning", Known::Alone),
];

impl Known {
    /// Steps over a value when it is one of the known ones.
    pub(crate) fn take(self, cursor: &mut Cursor) -> bool {
        if matches!(self, Self::Alone) {
            return true;
        }
        cursor.take_symbol(b'=');
        match self {
            Self::Names => cursor.kind() == Some(Kind::Symbol(b'(')) && names(cursor).is_ok(),
            Self::Name => cursor.name().is_ok(),
            _ => {
                let value = match cursor.kind() {
                    Some(Kind::Word | Kind::Number) => cursor.bytes().to_vec(),
                    Some(Kind::Text | Kind::Name) => {
                        unquote(cursor.bytes(), cursor.statement.quoting.backslash)
                    }
                    _ => return false,
                };
                let is_known = match self {
                    Self::Words(words) => words
                        .iter()
                        .any(|word| value.eq_ignore_ascii_case(word.as_bytes())),
                    _ => !value.is_empty() && value.iter().all(u8::is_ascii_digit),
                };
                cursor.at += usize::from(is_known);
                is_known
            }
        }
    }
}

/// Steps over the words of a setting. MariaDB writes some of them as names.
pub(crate) fn take_quoted(cursor: &mut Cursor, words: &str) -> bool {
    if cursor.kind() == Some(Kind::Name) {
        let name = unquote(cursor.bytes(), false);
        let is_here = name.eq_ignore_ascii_case(words.as_bytes());
        cursor.at += usize::from(is_here);
        return is_here;
    }
    cursor.take(words)
}

/// Reads names in brackets.
pub(crate) fn names(cursor: &mut Cursor) -> Result<Vec<String>> {
    let mut names = vec![];
    if !cursor.take_symbol(b'(') {
        return Err(cursor.unexpected());
    }
    loop {
        names.push(cursor.name()?);
        if cursor.take_symbol(b')') {
            return Ok(names);
        }
        if !cursor.take_symbol(b',') {
            return Err(cursor.unexpected());
        }
    }
}

/// Looks at what a piece of code holds besides names.
pub(crate) fn content(statement: &Statement, range: &Range<usize>) -> Content {
    let tokens = statement.within(range).map(|token| {
        let bytes = statement.bytes(&token.range);
        match token.kind {
            Kind::Number if bytes.len() <= LONGEST_HARMLESS_NUMBER => Content::Short,
            Kind::Comment | Kind::Sandbox | Kind::Number => Content::Text,
            Kind::Text => {
                let text = unquote(bytes, statement.quoting.backslash);
                let letters = text
                    .iter()
                    .filter(|byte| byte.is_ascii_alphanumeric() || **byte >= 0x80)
                    .count();
                let is_path = text.first() == Some(&b'$')
                    && text[1..].iter().all(|byte| {
                        byte.is_ascii_alphabetic()
                            || matches!(byte, b'.' | b'_' | b'[' | b']' | b'*')
                    });
                if text.is_empty() {
                    Content::Nothing
                } else if letters <= LONGEST_HARMLESS_TEXT || is_path {
                    Content::Short
                } else {
                    Content::Text
                }
            }
            _ => Content::Nothing,
        }
    });
    tokens.max().unwrap_or(Content::Nothing)
}
