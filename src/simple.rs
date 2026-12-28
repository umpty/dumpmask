//! Statements that hold names and settings only. Every word in them has to be
//! one that a dump has there.

use std::ops::Range;

use crate::collation;
use crate::error::Result;
use crate::lexer::Kind;
use crate::script::{About, Meaning};
use crate::settings::Known;
use crate::statement::Cursor;

/// Whole statements.
const ALONE: &[&str] = &[
    "unlock tables",
    "commit",
    "begin",
    "start transaction",
    "start transaction with consistent snapshot",
    "flush tables",
    "flush local tables",
    "flush privileges",
    "flush logs",
    "flush binary logs",
];

/// Reads one of them after its first words.
pub(crate) fn read(mut cursor: Cursor) -> Result<Meaning> {
    let place = cursor.at;
    for words in ALONE {
        if cursor.take(words) && cursor.is_done() {
            return end(&cursor, vec![]);
        }
        cursor.at = place;
    }
    for words in ["drop database", "drop schema", "drop sequence"] {
        if cursor.take(words) {
            cursor.take("if exists");
            cursor.table_name(None)?;
            return end(&cursor, vec![]);
        }
    }
    if cursor.take("alter database") || cursor.take("alter schema") {
        cursor.name()?;
        return database(cursor);
    }
    if cursor.take("analyze table") {
        return analyze(cursor);
    }
    if cursor.take("do setval") || cursor.take("select setval") {
        return setval(cursor);
    }
    Err(cursor.unexpected())
}

/// The end of a statement, behind which nothing can stand.
pub(crate) fn end(cursor: &Cursor, comments: Vec<Range<usize>>) -> Result<Meaning> {
    if !cursor.is_done() {
        return Err(cursor.unexpected());
    }
    Ok(Meaning::Structure {
        comments,
        about: vec![],
    })
}

/// Reads the settings behind the name of a database.
pub(crate) fn database(mut cursor: Cursor) -> Result<Meaning> {
    let mut comments = vec![];
    while !cursor.is_done() {
        if let Some(comment) = comment(&mut cursor)? {
            comments.push(comment);
            continue;
        }
        cursor.take("default");
        let is_known =
            if cursor.take("character set") || cursor.take("charset") || cursor.take("collate") {
                cursor.take_symbol(b'=');
                collation::is_name(&cursor.name()?)
            } else if cursor.take("encryption") {
                Known::Words(&["y", "n"]).take(&mut cursor)
            } else {
                cursor.take("read only") && Known::Words(&["0", "1", "default"]).take(&mut cursor)
            };
        if !is_known {
            return Err(cursor.unexpected());
        }
    }
    end(&cursor, comments)
}

/// Reads what stands behind the name of a sequence.
pub(crate) fn sequence(mut cursor: Cursor, title: String) -> Result<Meaning> {
    const TYPES: &[&str] = &[
        "tinyint",
        "smallint",
        "mediumint",
        "int",
        "integer",
        "bigint",
    ];
    const ALONE: &[&str] = &[
        "no minvalue",
        "nominvalue",
        "no maxvalue",
        "nomaxvalue",
        "nocache",
        "cycle",
        "nocycle",
        "no cycle",
    ];
    let mut comments = vec![];
    if cursor.take("as") {
        if !TYPES.iter().any(|word| cursor.take(word)) {
            return Err(cursor.unexpected());
        }
        _ = cursor.take("unsigned") || cursor.take("signed");
    }
    while !cursor.is_done() {
        if let Some(comment) = comment(&mut cursor)? {
            comments.push(comment);
        } else if cursor.take("start") {
            cursor.take("with");
            whole(&mut cursor)?;
        } else if cursor.take("increment") {
            cursor.take("by");
            whole(&mut cursor)?;
        } else if cursor.take("minvalue") || cursor.take("maxvalue") || cursor.take("cache") {
            whole(&mut cursor)?;
        } else if cursor.take("engine") {
            if !Known::Words(&["innodb", "myisam", "aria"]).take(&mut cursor) {
                return Err(cursor.unexpected());
            }
        } else if !ALONE.iter().any(|words| cursor.take(words)) {
            return Err(cursor.unexpected());
        }
    }
    Ok(Meaning::Structure {
        comments,
        about: vec![About::Sequence(title)],
    })
}

/// Reads `SETVAL(name, number, number)` behind its first word.
fn setval(mut cursor: Cursor) -> Result<Meaning> {
    if !cursor.take_symbol(b'(') {
        return Err(cursor.unexpected());
    }
    cursor.table_name(None)?;
    while cursor.take_symbol(b',') {
        whole(&mut cursor)?;
    }
    if !cursor.take_symbol(b')') {
        return Err(cursor.unexpected());
    }
    end(&cursor, vec![])
}

fn analyze(mut cursor: Cursor) -> Result<Meaning> {
    cursor.table_name(None)?;
    if cursor.take("update histogram on") {
        cursor.name()?;
        while cursor.take_symbol(b',') {
            cursor.name()?;
        }
        if cursor.take("with") {
            whole(&mut cursor)?;
            if !cursor.take("buckets") {
                return Err(cursor.unexpected());
            }
        }
        _ = cursor.take("auto update") || cursor.take("manual update");
    }
    end(&cursor, vec![])
}

fn whole(cursor: &mut Cursor) -> Result<()> {
    cursor.take_symbol(b'=');
    cursor.take_symbol(b'-');
    let is_number =
        cursor.kind() == Some(Kind::Number) && cursor.bytes().iter().all(u8::is_ascii_digit);
    if !is_number {
        return Err(cursor.unexpected());
    }
    cursor.at += 1;
    Ok(())
}

/// Reads `COMMENT 'text'`, with the space before it.
fn comment(cursor: &mut Cursor) -> Result<Option<Range<usize>>> {
    let start = cursor.range().start;
    if !cursor.take("comment") {
        return Ok(None);
    }
    cursor.take_symbol(b'=');
    if cursor.kind() != Some(Kind::Text) {
        return Err(cursor.unexpected());
    }
    cursor.at += 1;
    let range = start..cursor.end_before();
    Ok(Some(cursor.statement.with_space(range)))
}
