//! Names of tables and columns as a plan writes them.

use std::fmt::{self, Display, Formatter};

/// A table, with its database when the dump names one.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct TableName {
    pub(crate) database: Option<String>,
    pub(crate) table: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ColumnName {
    pub(crate) table: TableName,
    pub(crate) column: String,
}

impl TableName {
    pub(crate) fn column(&self, column: &str) -> ColumnName {
        ColumnName {
            table: self.clone(),
            column: column.to_owned(),
        }
    }

    /// Whether two names differ in case only.
    pub(crate) fn is_like(&self, other: &Self) -> bool {
        self.to_string().to_lowercase() == other.to_string().to_lowercase()
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        let mut parts = split(text)?;
        let table = parts.pop()?;
        let database = parts.pop();
        parts.is_empty().then_some(Self { database, table })
    }
}

impl ColumnName {
    /// The server compares names of columns without case.
    pub(crate) fn folded(&self) -> Self {
        self.table.column(&self.column.to_lowercase())
    }
}

pub(crate) fn parse_column(text: &str) -> Option<ColumnName> {
    let mut parts = split(text)?;
    let column = parts.pop()?;
    let table = parts.pop()?;
    let database = parts.pop();
    parts.is_empty().then_some(ColumnName {
        table: TableName { database, table },
        column,
    })
}

/// Cuts at points outside backticks.
fn split(text: &str) -> Option<Vec<String>> {
    let mut parts = vec![];
    let mut rest = text;
    loop {
        let (part, after) = if let Some(quoted) = rest.strip_prefix('`') {
            let mut part = String::new();
            let mut characters = quoted.char_indices().peekable();
            loop {
                match characters.next()? {
                    (_, '`') if characters.peek().is_some_and(|(_, next)| *next == '`') => {
                        characters.next();
                        part.push('`');
                    }
                    (end, '`') => break (part, &quoted[end + 1..]),
                    (_, character) => part.push(character),
                }
            }
        } else {
            let end = rest.find('.').unwrap_or(rest.len());
            (rest[..end].to_owned(), &rest[end..])
        };
        if part.is_empty() {
            return None;
        }
        parts.push(part);
        match after.strip_prefix('.') {
            Some(next) => rest = next,
            None if after.is_empty() => return Some(parts),
            None => return None,
        }
    }
}

/// Writes a name so that it is read back as the same one, on one line.
fn write_part(part: &str, out: &mut Formatter) -> fmt::Result {
    let is_plain = |character: char| character.is_alphanumeric() || matches!(character, '_' | '$');
    if part.chars().all(is_plain) && !part.is_empty() {
        out.write_str(part)
    } else {
        write!(out, "`{}`", part.replace('`', "``"))
    }
}

impl Display for TableName {
    fn fmt(&self, out: &mut Formatter) -> fmt::Result {
        if let Some(database) = &self.database {
            write_part(database, out)?;
            out.write_str(".")?;
        }
        write_part(&self.table, out)
    }
}

impl Display for ColumnName {
    fn fmt(&self, out: &mut Formatter) -> fmt::Result {
        write!(out, "{}.", self.table)?;
        write_part(&self.column, out)
    }
}

/// Text from a dump, fit for a terminal and for one line.
pub(crate) fn plain(text: &str) -> String {
    let is_deceiving = |character: char| {
        character.is_control()
            || matches!(character, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{61c}' | '\u{ad}')
    };
    let mut plain = String::with_capacity(text.len());
    for character in text.chars() {
        if is_deceiving(character) {
            plain.extend(character.escape_unicode());
        } else {
            plain.push(character);
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_what_it_writes() {
        for (database, table, column) in [
            (None, "users", "id"),
            (Some("my shop"), "a.b", "c`d"),
            (Some("x"), "\u{e9}t\u{e9}", "a b"),
        ] {
            let name = TableName {
                database: database.map(str::to_owned),
                table: table.to_owned(),
            }
            .column(column);
            assert_eq!(parse_column(&name.to_string()), Some(name.clone()));
            assert_eq!(TableName::parse(&name.table.to_string()), Some(name.table));
        }
        for wrong in ["", "id", "a.b.c.d", "a..b", "`a", "`a`b.c", ".a"] {
            assert_eq!(parse_column(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn shows_what_could_deceive() {
        assert_eq!(
            plain("a\x1b[31m\nb\u{202e}c"),
            "a\\u{1b}[31m\\u{a}b\\u{202e}c"
        );
    }
}
