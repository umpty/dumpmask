//! Reads the definition of a table. Every text in it has to be accounted for.

use std::ops::Range;

use crate::error::Result;
use crate::lexer::{Kind, unquote};
use crate::mask::Comparison;
use crate::name::TableName;
use crate::shape::Shape;
use crate::statement::{Cursor, Statement};
use crate::value::Value;

const LONGEST_SETTING: usize = 16;
/// More digits than this can be a real number.
const LONGEST_HARMLESS_NUMBER: usize = 4;
const LONGEST_HARMLESS_TEXT: usize = 2;

#[derive(Debug)]
pub(crate) struct Table {
    pub(crate) name: TableName,
    pub(crate) columns: Vec<Column>,
    pub(crate) keys: Vec<Key>,
    pub(crate) references: Vec<Reference>,
    pub(crate) code: Vec<Code>,
    /// The comments of the table, its columns and its keys.
    pub(crate) comments: Vec<Range<usize>>,
    /// Whether a backslash escapes in its texts.
    pub(crate) backslash: bool,
}

#[derive(Debug)]
pub(crate) struct Column {
    pub(crate) name: String,
    /// The word for its type.
    pub(crate) kind: String,
    pub(crate) shape: Shape,
    pub(crate) comparison: Comparison,
    pub(crate) is_nullable: bool,
    pub(crate) is_counter: bool,
    /// Whether the server fills it in.
    pub(crate) is_computed: bool,
    pub(crate) default: Option<(Range<usize>, Value)>,
    /// Where the list of an `ENUM` or `SET` stands.
    pub(crate) members: Option<Range<usize>>,
}

#[derive(Debug)]
pub(crate) struct Key {
    /// The columns, with how many characters count when not all do.
    pub(crate) columns: Vec<(String, Option<u64>)>,
    pub(crate) is_unique: bool,
}

#[derive(Debug)]
pub(crate) struct Reference {
    pub(crate) columns: Vec<String>,
    pub(crate) table: TableName,
    pub(crate) targets: Vec<String>,
}

/// A part of a definition that was written by hand and can hold a real value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Code {
    /// The name that it has in a plan.
    pub(crate) title: String,
    pub(crate) range: Range<usize>,
    pub(crate) can_drop: bool,
    /// Whether it has no comment, no text and no long number.
    pub(crate) is_harmless: bool,
    pub(crate) is_check: bool,
}

/// How a column says to compare, before the default of the table is known.
struct Pending {
    collation: Option<String>,
    is_binary: bool,
    is_json: bool,
}

impl Table {
    pub(crate) fn column(&self, name: &str) -> Option<usize> {
        let folded = name.to_lowercase();
        self.columns
            .iter()
            .position(|column| column.name.to_lowercase() == folded)
    }

    /// Whether a column is part of a key in which no two rows are the same.
    pub(crate) fn has_unique(&self, name: &str) -> bool {
        self.keys.iter().any(|key| {
            let mut columns = key.columns.iter();
            key.is_unique && columns.any(|(column, _)| column.eq_ignore_ascii_case(name))
        })
    }

    /// Reads a statement that starts with `CREATE TABLE`.
    pub(crate) fn read(statement: &Statement, database: Option<&str>) -> Result<Self> {
        let mut cursor = statement.cursor();
        cursor.take("create");
        cursor.take("or replace");
        cursor.take("temporary");
        if !cursor.take("table") {
            return Err(cursor.unexpected());
        }
        cursor.take("if not exists");
        let mut table = Self {
            name: cursor.table_name(database)?,
            columns: vec![],
            keys: vec![],
            references: vec![],
            code: vec![],
            comments: vec![],
            backslash: statement.quoting.backslash,
        };
        if !cursor.take_symbol(b'(') {
            return Err(cursor.unexpected());
        }
        let mut pending = vec![];
        loop {
            // A part is taken out together with the comma before it.
            let start = cursor.end_before() - 1;
            table.item(&mut cursor, start, &mut pending)?;
            if cursor.take_symbol(b')') {
                break;
            }
            if !cursor.take_symbol(b',') {
                return Err(cursor.unexpected());
            }
        }
        let collation = table.options(&mut cursor)?;
        for (column, pending) in table.columns.iter_mut().zip(pending) {
            column.comparison = pending.comparison(collation.as_deref());
        }
        Ok(table)
    }

    fn item(
        &mut self,
        cursor: &mut Cursor,
        start: usize,
        pending: &mut Vec<Pending>,
    ) -> Result<()> {
        if cursor.kind() == Some(Kind::Name) {
            return self.read_column(cursor, start, pending);
        }
        let mut constraint = None;
        if cursor.take("constraint") && !cursor.is("check") {
            constraint = Some(cursor.name()?);
        }
        if cursor.take("primary key") {
            return self.key(cursor, start, true);
        }
        if cursor.take("foreign key") {
            return self.reference(cursor);
        }
        if cursor.is("check") {
            let name = constraint.unwrap_or_else(|| format!("check {}", self.code.len() + 1));
            return self.check(cursor, start, &name).map(drop);
        }
        if cursor.take("period for") {
            cursor.name()?;
            cursor.brackets()?;
            return Ok(());
        }
        let is_unique = cursor.take("unique");
        let is_special = cursor.take("fulltext") || cursor.take("spatial") || {
            // A column can be called vector when names are not quoted.
            let is_key = cursor.clone().take("vector key") || cursor.clone().take("vector index");
            is_key && cursor.take("vector")
        };
        if cursor.take("key") || cursor.take("index") || is_unique || is_special {
            return self.key(cursor, start, is_unique);
        }
        if constraint.is_some() {
            return Err(cursor.unexpected());
        }
        self.read_column(cursor, start, pending)
    }

    fn key(&mut self, cursor: &mut Cursor, start: usize, is_unique: bool) -> Result<()> {
        let mut name = "PRIMARY".to_owned();
        if cursor.kind() != Some(Kind::Symbol(b'(')) {
            name = cursor.name()?;
        }
        while cursor.take("using") {
            cursor.at += 1;
        }
        let list = cursor.range().start;
        if !cursor.take_symbol(b'(') {
            return Err(cursor.unexpected());
        }
        let mut key = Key {
            columns: vec![],
            is_unique,
        };
        let mut has_expression = false;
        loop {
            if cursor.kind() == Some(Kind::Symbol(b'(')) {
                cursor.brackets()?;
                has_expression = true;
            } else {
                let column = cursor.name()?;
                let mut length = None;
                if cursor.take_symbol(b'(') {
                    length = Some(whole_number(cursor)?);
                    if !cursor.take_symbol(b')') {
                        return Err(cursor.unexpected());
                    }
                }
                key.columns.push((column, length));
            }
            _ = cursor.take("asc") || cursor.take("desc");
            if cursor.take_symbol(b')') {
                break;
            }
            // In a primary key without overlaps the period follows its name.
            if !cursor.take_symbol(b',') && !cursor.take("without overlaps") {
                return Err(cursor.unexpected());
            }
        }
        let list = list..cursor.end_before();
        self.key_options(cursor)?;
        if has_expression {
            self.code.push(Code {
                title: format!("key {}", self.part(&name)),
                range: start..cursor.end_before(),
                can_drop: true,
                is_harmless: is_harmless(cursor.statement, &list),
                is_check: false,
            });
        }
        self.keys.push(key);
        Ok(())
    }

    fn key_options(&mut self, cursor: &mut Cursor) -> Result<()> {
        loop {
            match cursor.kind() {
                None | Some(Kind::Symbol(b',' | b')')) => return Ok(()),
                Some(Kind::Text) => return Err(cursor.unexpected()),
                _ if cursor.is("comment") => self.comment(cursor)?,
                _ => cursor.at += 1,
            }
        }
    }

    fn part(&self, name: &str) -> String {
        self.name.column(name).to_string()
    }

    /// Takes in `COMMENT 'text'`.
    fn comment(&mut self, cursor: &mut Cursor) -> Result<()> {
        let start = cursor.range().start;
        cursor.at += 1;
        cursor.take_symbol(b'=');
        if cursor.kind() != Some(Kind::Text) {
            return Err(cursor.unexpected());
        }
        cursor.at += 1;
        let range = cursor.statement.with_space(start..cursor.end_before());
        self.comments.push(range);
        Ok(())
    }

    fn reference(&mut self, cursor: &mut Cursor) -> Result<()> {
        if cursor.kind() != Some(Kind::Symbol(b'(')) {
            cursor.name()?;
        }
        let columns = names(cursor)?;
        if !cursor.take("references") {
            return Err(cursor.unexpected());
        }
        let table = cursor.table_name(self.name.database.as_deref())?;
        let targets = names(cursor)?;
        while !matches!(cursor.kind(), None | Some(Kind::Symbol(b',' | b')'))) {
            if cursor.kind() != Some(Kind::Word) {
                return Err(cursor.unexpected());
            }
            cursor.at += 1;
        }
        if columns.len() != targets.len() {
            return Err(cursor.unexpected());
        }
        self.references.push(Reference {
            columns,
            table,
            targets,
        });
        Ok(())
    }

    /// Reads a check. Returns whether it only says that a column holds JSON.
    fn check(&mut self, cursor: &mut Cursor, start: usize, name: &str) -> Result<bool> {
        cursor.take("check");
        let expression = cursor.brackets()?;
        if cursor.take("not enforced") || cursor.take("enforced") {
            // The words stand in a comment that ends after them.
        }
        let mut end = cursor.end_before();
        if let Some(close) = cursor
            .statement
            .tokens
            .iter()
            .find(|token| token.range.start >= end && token.kind != Kind::Space)
            && close.kind == Kind::Close
        {
            end = close.range.end;
        }
        if is_json_check(cursor.statement, &expression) {
            return Ok(true);
        }
        self.code.push(Code {
            title: format!("check {}", self.part(name)),
            range: start..end,
            can_drop: true,
            is_harmless: is_harmless(cursor.statement, &expression),
            is_check: true,
        });
        Ok(false)
    }

    fn read_column(
        &mut self,
        cursor: &mut Cursor,
        start: usize,
        pending: &mut Vec<Pending>,
    ) -> Result<()> {
        let name = cursor.name()?;
        if self.column(&name).is_some() {
            return Err(cursor
                .statement
                .error("this definition has two columns with the same name"));
        }
        let kind = String::from_utf8_lossy(cursor.bytes()).to_lowercase();
        if cursor.kind() != Some(Kind::Word) {
            return Err(cursor.unexpected());
        }
        cursor.at += 1;
        let mut arguments = vec![];
        let mut members = None;
        if cursor.kind() == Some(Kind::Symbol(b'(')) {
            let range = cursor.clone().brackets()?;
            cursor.at += 1;
            let first = cursor.range().start;
            loop {
                arguments.push(match cursor.kind() {
                    Some(Kind::Text) => {
                        members = Some(first..range.end - 1);
                        unquote(cursor.bytes(), cursor.statement.quoting.backslash)
                    }
                    Some(Kind::Number) => cursor.bytes().to_vec(),
                    _ => return Err(cursor.unexpected()),
                });
                cursor.at += 1;
                if cursor.take_symbol(b')') {
                    break;
                }
                if !cursor.take_symbol(b',') {
                    return Err(cursor.unexpected());
                }
            }
        }
        let mut column = Column {
            name,
            kind: kind.clone(),
            shape: Shape::Unknown,
            comparison: Comparison::Folded,
            is_nullable: true,
            is_counter: false,
            is_computed: false,
            default: None,
            members,
        };
        let mut how = Pending {
            collation: None,
            is_binary: false,
            is_json: false,
        };
        let is_unsigned = self.attributes(cursor, &mut column, &mut how, start)?;
        column.shape = Shape::new(&kind, &arguments, is_unsigned);
        if how.is_json {
            column.shape = Shape::Json;
        }
        how.is_binary |= matches!(column.shape, Shape::Binary(_));
        let is_list = matches!(column.shape, Shape::Enum(_) | Shape::Set(_));
        if column.members.is_some() != is_list {
            return Err(cursor.unexpected());
        }
        pending.push(how);
        self.columns.push(column);
        Ok(())
    }

    /// Reads what follows the type. Returns whether numbers have no sign.
    fn attributes(
        &mut self,
        cursor: &mut Cursor,
        column: &mut Column,
        how: &mut Pending,
        start: usize,
    ) -> Result<bool> {
        const PLAIN: &[&str] = &[
            "null",
            "signed",
            "zerofill",
            "virtual",
            "stored",
            "persistent",
            "invisible",
            "visible",
            "compressed",
            "without system versioning",
            "with system versioning",
        ];
        const WITH_VALUE: &[&str] = &["srid", "column_format", "storage", "ref_system_id"];
        let mut is_unsigned = false;
        loop {
            if matches!(cursor.kind(), None | Some(Kind::Symbol(b',' | b')'))) {
                return Ok(is_unsigned);
            }
            if cursor.take("unsigned") {
                is_unsigned = true;
            } else if cursor.take("not null") {
                column.is_nullable = false;
            } else if cursor.take("primary key") {
                column.is_nullable = false;
                self.keys.push(single(&column.name));
            } else if cursor.take("unique") {
                cursor.take("key");
                self.keys.push(single(&column.name));
            } else if cursor.take("auto_increment") {
                column.is_counter = true;
            } else if cursor.is("comment") {
                self.comment(cursor)?;
            } else if cursor.take("default") {
                self.default(cursor, column)?;
            } else if cursor.take("on update") {
                cursor.name()?;
                if cursor.kind() == Some(Kind::Symbol(b'(')) {
                    cursor.brackets()?;
                }
            } else if cursor.take("character set") || cursor.take("charset") {
                how.is_binary |= cursor.name()?.eq_ignore_ascii_case("binary");
            } else if cursor.take("collate") {
                how.collation = Some(cursor.name()?);
            } else if cursor.is("generated") || cursor.is("as") {
                self.computed(cursor, column)?;
            } else if cursor.is("check") {
                let name = column.name.clone();
                let before = cursor.end_before();
                how.is_json |= self.check(cursor, before.max(start), &name)?;
            } else if WITH_VALUE.iter().any(|word| cursor.take(word)) {
                cursor.take_symbol(b'=');
                cursor.name()?;
            } else if !PLAIN.iter().any(|words| cursor.take(words)) {
                return Err(cursor.unexpected());
            }
        }
    }

    fn computed(&mut self, cursor: &mut Cursor, column: &mut Column) -> Result<()> {
        cursor.take("generated always");
        if !cursor.take("as") {
            return Err(cursor.unexpected());
        }
        column.is_computed = true;
        if cursor.take("row start") || cursor.take("row end") {
            return Ok(());
        }
        let range = cursor.brackets()?;
        self.code.push(Code {
            title: format!("computed {}", self.part(&column.name)),
            can_drop: false,
            is_harmless: is_harmless(cursor.statement, &range),
            is_check: false,
            range,
        });
        Ok(())
    }

    fn default(&mut self, cursor: &mut Cursor, column: &mut Column) -> Result<()> {
        let start = cursor.range().start;
        if let Some(value) = cursor.literal() {
            column.default = Some((start..cursor.end_before(), value));
            return Ok(());
        }
        let word = cursor.end_before();
        if cursor.kind() == Some(Kind::Word) {
            cursor.at += 1;
        }
        if cursor.kind() == Some(Kind::Symbol(b'(')) {
            cursor.brackets()?;
        } else if cursor.end_before() == word {
            return Err(cursor.unexpected());
        }
        let range = start..cursor.end_before();
        let clause = cursor
            .statement
            .with_space(word - "default".len()..range.end);
        if !is_harmless(cursor.statement, &range) {
            self.code.push(Code {
                title: format!("default {}", self.part(&column.name)),
                range: clause,
                can_drop: true,
                is_harmless: false,
                is_check: false,
            });
        }
        Ok(())
    }

    /// Reads what follows the columns. Returns the collation of the table.
    fn options(&mut self, cursor: &mut Cursor) -> Result<Option<String>> {
        let mut collation = None;
        let mut start = cursor.range().start;
        while !cursor.is_done() {
            if cursor.is("comment") {
                self.comment(cursor)?;
            } else if cursor.is("partition") {
                self.partitions(cursor);
            } else if cursor.take("collate") {
                cursor.take_symbol(b'=');
                collation = Some(cursor.name()?);
            } else if cursor.kind() == Some(Kind::Text) {
                let text = unquote(cursor.bytes(), cursor.statement.quoting.backslash);
                cursor.at += 1;
                if !is_setting(&text) {
                    let range = cursor.statement.with_space(start..cursor.end_before());
                    self.code.push(Code {
                        title: format!("options {}", self.name),
                        range,
                        can_drop: true,
                        is_harmless: false,
                        is_check: false,
                    });
                }
            } else if cursor.is("select") {
                return Err(cursor.unexpected());
            } else {
                cursor.at += 1;
                // The value belongs to the word or words before it.
                if !matches!(cursor.kind(), Some(Kind::Text | Kind::Symbol(b'=')))
                    && !cursor.is("directory")
                {
                    start = cursor.range().start;
                }
                continue;
            }
            start = cursor.range().start;
        }
        Ok(collation)
    }

    /// Everything from here on says which rows go where.
    fn partitions(&mut self, cursor: &mut Cursor) {
        let statement = cursor.statement;
        let mut start = cursor.range().start;
        let mut end = start;
        while !cursor.is_done() {
            cursor.at += 1;
            end = cursor.end_before();
        }
        let before = statement
            .tokens
            .iter()
            .rfind(|token| token.range.end <= start && token.kind != Kind::Space);
        if let Some(open) = before.filter(|token| token.kind == Kind::Open) {
            start = open.range.start;
            end = statement
                .tokens
                .iter()
                .find(|token| token.range.start >= end && token.kind == Kind::Close)
                .map_or(end, |token| token.range.end);
        }
        let range = statement.with_space(start..end);
        self.code.push(Code {
            title: format!("partitions {}", self.name),
            can_drop: true,
            is_harmless: is_harmless(statement, &range),
            is_check: false,
            range,
        });
    }
}

impl Pending {
    fn comparison(&self, table: Option<&str>) -> Comparison {
        let collation = self.collation.as_deref().or(table).unwrap_or_default();
        let is_exact = self.is_binary
            || collation == "binary"
            || collation.ends_with("_bin")
            || collation.contains("_cs");
        if is_exact {
            Comparison::Exact
        } else {
            Comparison::Folded
        }
    }
}

fn single(column: &str) -> Key {
    Key {
        columns: vec![(column.to_owned(), None)],
        is_unique: true,
    }
}

fn whole_number(cursor: &mut Cursor) -> Result<u64> {
    let number = std::str::from_utf8(cursor.bytes())
        .ok()
        .and_then(|text| text.parse().ok())
        .ok_or_else(|| cursor.unexpected())?;
    cursor.at += 1;
    Ok(number)
}

fn names(cursor: &mut Cursor) -> Result<Vec<String>> {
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

/// Whether an expression is `(json_valid(name))`, with which MariaDB marks JSON.
fn is_json_check(statement: &Statement, expression: &Range<usize>) -> bool {
    let words: Vec<&[u8]> = statement
        .within(expression)
        .filter(|token| token.kind != Kind::Space && token.kind != Kind::Symbol(b'('))
        .take_while(|token| token.kind != Kind::Symbol(b')'))
        .map(|token| statement.bytes(&token.range))
        .collect();
    let closes = statement
        .within(expression)
        .filter(|token| token.kind == Kind::Symbol(b')'))
        .count();
    words.len() == 2 && words[0].eq_ignore_ascii_case(b"json_valid") && closes == 2
}

/// Whether a text can only be a word of a setting, such as `zlib` or `Y`.
fn is_setting(text: &[u8]) -> bool {
    text.len() <= LONGEST_SETTING
        && text
            .iter()
            .all(|byte| byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'-'))
}

/// Whether code holds nothing that can be a value from a row.
pub(crate) fn is_harmless(statement: &Statement, range: &Range<usize>) -> bool {
    statement.within(range).all(|token| {
        let bytes = statement.bytes(&token.range);
        match token.kind {
            Kind::Comment | Kind::Sandbox => false,
            Kind::Number => bytes.len() <= LONGEST_HARMLESS_NUMBER,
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
                letters <= LONGEST_HARMLESS_TEXT || is_path
            }
            _ => true,
        }
    })
}
