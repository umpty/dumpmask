//! Reads the definition of a table. Every text in it has to be accounted for.

use std::ops::Range;

use crate::collation::{self, Collation};
use crate::error::Result;
use crate::language::has_unknown;
use crate::lexer::{Kind, unquote};
use crate::name::TableName;
use crate::settings::{Content, Known, Setting, TABLE_SETTINGS, content, names, take_quoted};
use crate::shape::Shape;
use crate::statement::{Cursor, Statement};
use crate::value::Value;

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
    pub(crate) collation: Collation,
    /// The name of the collation, as far as the dump says it.
    pub(crate) compares_by: String,
    pub(crate) is_nullable: bool,
    pub(crate) is_counter: bool,
    /// Whether the server fills it in.
    pub(crate) is_computed: bool,
    expression: Option<Range<usize>>,
    pub(crate) default: Option<(Range<usize>, Value)>,
    /// Where the list of an `ENUM` or `SET` stands.
    pub(crate) members: Option<Range<usize>>,
}

#[derive(Debug)]
pub(crate) struct Key {
    /// The columns, with how many characters count when not all do. A part that
    /// is computed stands under the column that it is computed from.
    pub(crate) columns: Vec<(String, Option<u64>)>,
    pub(crate) is_unique: bool,
    title: String,
    range: Range<usize>,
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
    pub(crate) content: Content,
    pub(crate) kind: CodeKind,
    /// The columns whose values it is about.
    pub(crate) columns: Vec<String>,
    /// The parts with words that a server has to know.
    expressions: Vec<Range<usize>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CodeKind {
    /// Invented values may not pass it.
    Check,
    /// Invented values may have no place in it.
    Partitions,
    /// Every value has a place in it.
    Hash,
    /// Two rows with invented values may be the same to it.
    UniqueExpression,
    Other,
}

/// How a column says to compare, before the default of the table is known.
#[derive(Default)]
struct Pending {
    collation: Option<String>,
    charset: Option<String>,
    is_json: bool,
}

/// What a table says about its texts.
#[derive(Default)]
struct Charset {
    name: Option<String>,
    collation: Option<String>,
}

/// A unique key with a part that is computed.
struct Computed {
    title: String,
    range: Range<usize>,
    key: usize,
    /// The expressions in it, and the names of generated columns.
    parts: Vec<Range<usize>>,
    names: Vec<String>,
}

impl Table {
    /// Whether a foreign key of this table starts at the column.
    pub(crate) fn is_in_reference(&self, name: &str) -> bool {
        let is_it = |column: &String| column.eq_ignore_ascii_case(name);
        self.references
            .iter()
            .any(|reference| reference.columns.iter().any(is_it))
    }

    /// Whether it holds names and types of columns only, as the stand-in for a
    /// view does.
    pub(crate) fn is_bare(&self) -> bool {
        let is_bare = |column: &Column| {
            column.default.is_none() && column.members.is_none() && !column.is_computed
        };
        self.columns.iter().all(is_bare)
            && self.comments.is_empty()
            && self.code.is_empty()
            && self.keys.is_empty()
    }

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
        let mut computed = vec![];
        loop {
            // A part is taken out together with the comma before it.
            let start = cursor.end_before() - 1;
            table.item(&mut cursor, start, &mut pending, &mut computed)?;
            if cursor.take_symbol(b')') {
                break;
            }
            if !cursor.take_symbol(b',') {
                return Err(cursor.unexpected());
            }
        }
        let charset = table.options(&mut cursor)?;
        for (column, pending) in table.columns.iter_mut().zip(pending) {
            column.compares_by = pending.collation(&charset);
            column.collation = Collation::new(&column.compares_by);
        }
        table.trace(statement, computed);
        table.look_for_words(statement);
        Ok(table)
    }

    /// Finds the columns behind the parts of unique keys that are computed.
    /// Where such a part only changes the case of one column, that column has
    /// to stay distinct. Any other is a piece of code to decide on.
    fn trace(&mut self, statement: &Statement, mut computed: Vec<Computed>) {
        for (place, key) in self
            .keys
            .iter()
            .enumerate()
            .filter(|(_, key)| key.is_unique)
        {
            let names: Vec<String> = key
                .columns
                .iter()
                .filter(|(name, _)| self.find(name).is_some_and(|column| column.is_computed))
                .map(|(name, _)| name.clone())
                .collect();
            match computed.iter_mut().find(|other| other.key == place) {
                Some(known) => known.names = names,
                None if names.is_empty() => {}
                None => computed.push(Computed {
                    title: key.title.clone(),
                    range: key.range.clone(),
                    key: place,
                    parts: vec![],
                    names,
                }),
            }
        }
        for unique in computed {
            let mut parts = unique.parts;
            let mut is_simple = true;
            for name in &unique.names {
                let expression = self.find(name).and_then(|column| column.expression.clone());
                is_simple &= self.has_room_for_source(statement, name, expression.as_ref());
                parts.extend(expression);
            }
            let mut sources = vec![];
            for part in &parts {
                let mentioned = self.mentioned(statement, part);
                is_simple &= mentioned.len() == 1 && only_changes_case(statement, part);
                sources.extend(mentioned);
            }
            let key = &mut self.keys[unique.key];
            key.columns.retain(|(name, _)| !unique.names.contains(name));
            if is_simple {
                key.columns
                    .extend(sources.into_iter().map(|name| (name, None)));
                continue;
            }
            let content = parts.iter().map(|part| content(statement, part)).max();
            self.code.push(Code {
                title: unique.title,
                range: unique.range,
                can_drop: true,
                content: content.unwrap_or(Content::Text),
                kind: CodeKind::UniqueExpression,
                columns: sources,
                expressions: parts,
            });
        }
    }

    /// Code with a word that is neither of a server nor the name of a column
    /// can hold anything.
    fn look_for_words(&mut self, statement: &Statement) {
        let is_column =
            |word: &[u8]| std::str::from_utf8(word).is_ok_and(|word| self.column(word).is_some());
        let is_strange: Vec<bool> = self
            .code
            .iter()
            .map(|code| {
                let mut parts = code.expressions.iter();
                parts.any(|part| has_unknown(statement, part, is_column))
            })
            .collect();
        for (code, is_strange) in self.code.iter_mut().zip(is_strange) {
            if is_strange {
                code.content = Content::Text;
            }
        }
    }

    /// Whether a computed column does not cut the values of its source.
    fn has_room_for_source(
        &self,
        statement: &Statement,
        name: &str,
        expression: Option<&Range<usize>>,
    ) -> bool {
        let room = |column: Option<&Column>| match column.map(|column| &column.shape) {
            Some(Shape::Text(room) | Shape::Binary(room)) => Some(*room),
            _ => None,
        };
        let source = expression
            .map(|expression| self.mentioned(statement, expression))
            .and_then(|names| names.first().and_then(|name| room(self.find(name))));
        source.is_some_and(|source| room(self.find(name)).is_some_and(|own| own >= source))
    }

    fn find(&self, name: &str) -> Option<&Column> {
        self.column(name).map(|place| &self.columns[place])
    }

    /// The columns that a piece of code names.
    fn mentioned(&self, statement: &Statement, range: &Range<usize>) -> Vec<String> {
        let mut names = vec![];
        for token in statement.within(range) {
            let bytes = statement.bytes(&token.range);
            let name = match token.kind {
                Kind::Name => unquote(bytes, false),
                Kind::Word => bytes.to_vec(),
                _ => continue,
            };
            let name = String::from_utf8_lossy(&name).into_owned();
            if self.column(&name).is_some() && !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    fn item(
        &mut self,
        cursor: &mut Cursor,
        start: usize,
        pending: &mut Vec<Pending>,
        computed: &mut Vec<Computed>,
    ) -> Result<()> {
        if cursor.kind() == Some(Kind::Name) {
            return self.read_column(cursor, start, pending);
        }
        let mut constraint = None;
        if cursor.take("constraint") && !cursor.is("check") {
            constraint = Some(cursor.name()?);
        }
        if cursor.take("primary key") {
            return self.key(cursor, start, true, computed);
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
            return self.key(cursor, start, is_unique, computed);
        }
        if constraint.is_some() {
            return Err(cursor.unexpected());
        }
        self.read_column(cursor, start, pending)
    }

    fn key(
        &mut self,
        cursor: &mut Cursor,
        start: usize,
        is_unique: bool,
        computed: &mut Vec<Computed>,
    ) -> Result<()> {
        let mut name = "PRIMARY".to_owned();
        if cursor.kind() != Some(Kind::Symbol(b'(')) {
            name = cursor.name()?;
        }
        self.key_options(cursor, &name)?;
        if !cursor.take_symbol(b'(') {
            return Err(cursor.unexpected());
        }
        let mut key = Key {
            columns: vec![],
            is_unique,
            title: format!("key {}", self.part(&name)),
            range: start..start,
        };
        let mut parts = vec![];
        loop {
            if cursor.kind() == Some(Kind::Symbol(b'(')) {
                parts.push(cursor.brackets()?);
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
        self.key_options(cursor, &name)?;
        key.range = start..cursor.end_before();
        if !parts.is_empty() && is_unique {
            computed.push(Computed {
                title: key.title.clone(),
                range: key.range.clone(),
                key: self.keys.len(),
                parts,
                names: vec![],
            });
        } else if let Some(content) = parts
            .iter()
            .map(|part| content(cursor.statement, part))
            .max()
        {
            self.code.push(Code {
                title: key.title.clone(),
                range: key.range.clone(),
                can_drop: true,
                content,
                kind: CodeKind::Other,
                columns: vec![],
                expressions: parts,
            });
        }
        self.keys.push(key);
        Ok(())
    }

    fn key_options(&mut self, cursor: &mut Cursor, name: &str) -> Result<()> {
        const KNOWN: &[Setting] = &[
            ("using", Known::Words(&["btree", "hash", "rtree"])),
            ("key_block_size", Known::Number),
            ("with parser", Known::Words(&["ngram", "mecab"])),
            ("visible", Known::Alone),
            ("invisible", Known::Alone),
            ("not ignored", Known::Alone),
            ("ignored", Known::Alone),
            ("clustering", Known::Words(&["yes", "no"])),
            ("m", Known::Number),
            ("distance", Known::Words(&["euclidean", "cosine"])),
        ];
        while !matches!(cursor.kind(), None | Some(Kind::Symbol(b',' | b')' | b'('))) {
            if cursor.is("comment") {
                self.comment(cursor)?;
            } else {
                let title = format!("options {}", self.part(name));
                self.setting(cursor, KNOWN, title)?;
            }
        }
        Ok(())
    }

    /// Reads one setting. One that is not known, or has another value than is
    /// known for it, becomes a piece of code to decide on.
    fn setting(&mut self, cursor: &mut Cursor, known: &[Setting], title: String) -> Result<()> {
        let start = cursor.range().start;
        let is_known = known.iter().any(|(words, value)| {
            let place = cursor.at;
            if take_quoted(cursor, words) && value.take(cursor) {
                return true;
            }
            cursor.at = place;
            false
        });
        if is_known {
            return Ok(());
        }
        // NAME = value, NAME value or NAME alone.
        while matches!(cursor.kind(), Some(Kind::Word | Kind::Name)) {
            cursor.at += 1;
            if cursor.kind() == Some(Kind::Symbol(b'=')) {
                break;
            }
        }
        cursor.take_symbol(b'=');
        if cursor.kind() == Some(Kind::Symbol(b'(')) {
            cursor.brackets()?;
        } else if !matches!(cursor.kind(), None | Some(Kind::Symbol(_))) {
            cursor.at += 1;
        }
        let range = cursor.statement.with_space(start..cursor.end_before());
        if range.is_empty() {
            return Err(cursor.unexpected());
        }
        self.code.push(Code {
            title,
            range,
            can_drop: true,
            content: Content::Text,
            kind: CodeKind::Other,
            columns: vec![],
            expressions: vec![],
        });
        Ok(())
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
            if !RULES.iter().any(|words| cursor.take(words)) {
                return Err(cursor.unexpected());
            }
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
            content: content(cursor.statement, &expression),
            kind: CodeKind::Check,
            columns: self.mentioned(cursor.statement, &expression),
            expressions: vec![expression],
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
            collation: Collation::new(""),
            compares_by: String::new(),
            is_nullable: true,
            is_counter: false,
            is_computed: false,
            expression: None,
            default: None,
            members,
        };
        let mut how = Pending::default();
        let is_unsigned = self.attributes(cursor, &mut column, &mut how, start)?;
        column.shape = Shape::new(&kind, &arguments, is_unsigned);
        if column.shape == Shape::Unknown && !RARE_TYPES.contains(&kind.as_str()) {
            return Err(cursor.unexpected());
        }
        if how.is_json {
            column.shape = Shape::Json;
        }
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
        const SETTINGS: &[Setting] = &[
            ("srid", Known::Number),
            ("ref_system_id", Known::Number),
            (
                "column_format",
                Known::Words(&["fixed", "dynamic", "default"]),
            ),
            ("storage", Known::Words(&["disk", "memory", "default"])),
            ("compressed", Known::Words(&["zlib"])),
        ];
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
                const NOW: &[&str] = &["current_timestamp", "now", "localtimestamp"];
                let is_now = NOW.iter().any(|word| cursor.take(word));
                if cursor.take_symbol(b'(') {
                    if cursor.kind() == Some(Kind::Number) {
                        whole_number(cursor)?;
                    }
                    if !cursor.take_symbol(b')') {
                        return Err(cursor.unexpected());
                    }
                }
                if !is_now {
                    return Err(cursor.unexpected());
                }
            } else if cursor.take("character set") || cursor.take("charset") {
                how.charset = Some(charset(cursor)?);
            } else if cursor.take("collate") {
                how.collation = Some(charset(cursor)?);
            } else if cursor.is("generated") || cursor.is("as") {
                self.computed(cursor, column)?;
            } else if cursor.is("check") {
                let name = column.name.clone();
                let before = cursor.end_before();
                how.is_json |= self.check(cursor, before.max(start), &name)?;
            } else if !PLAIN.iter().any(|words| cursor.take(words)) {
                let title = format!("options {}", self.part(&column.name));
                self.setting(cursor, SETTINGS, title)?;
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
        column.expression = Some(range.clone());
        self.code.push(Code {
            title: format!("computed {}", self.part(&column.name)),
            can_drop: false,
            content: content(cursor.statement, &range),
            kind: CodeKind::Other,
            columns: vec![],
            expressions: vec![range.clone()],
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
        self.code.push(Code {
            title: format!("default {}", self.part(&column.name)),
            range: clause,
            can_drop: true,
            content: content(cursor.statement, &range),
            kind: CodeKind::Other,
            columns: vec![],
            expressions: vec![range],
        });
        Ok(())
    }

    /// Reads what follows the columns.
    fn options(&mut self, cursor: &mut Cursor) -> Result<Charset> {
        let mut charset = Charset::default();
        while !cursor.is_done() {
            cursor.take_symbol(b',');
            let place = cursor.at;
            cursor.take("default");
            if cursor.is("comment") {
                self.comment(cursor)?;
            } else if cursor.is("partition") {
                self.partitions(cursor);
            } else if cursor.take("collate") {
                cursor.take_symbol(b'=');
                charset.collation = Some(cursor.name()?);
            } else if cursor.take("charset") || cursor.take("character set") {
                cursor.take_symbol(b'=');
                charset.name = Some(cursor.name()?);
            } else if cursor.is("select") || cursor.is("as") {
                return Err(cursor.unexpected());
            } else {
                cursor.at = place;
                self.setting(cursor, TABLE_SETTINGS, format!("options {}", self.name))?;
            }
        }
        for name in charset.name.iter().chain(&charset.collation) {
            if !collation::is_name(name) {
                return Err(cursor.unexpected());
            }
        }
        Ok(charset)
    }

    /// Everything from here on says which rows go where.
    fn partitions(&mut self, cursor: &mut Cursor) {
        let statement = cursor.statement;
        let mut start = cursor.range().start;
        let mut end = start;
        let mut ahead = cursor.clone();
        ahead.take("partition by");
        ahead.take("linear");
        let is_hash = ahead.take("hash") || ahead.take("key");
        while !cursor.is_done() {
            cursor.at += 1;
            end = cursor.end_before();
        }
        let inner = start..end;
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
            content: content(statement, &range),
            kind: if is_hash {
                CodeKind::Hash
            } else {
                CodeKind::Partitions
            },
            columns: self.mentioned(statement, &range),
            expressions: vec![inner],
            range,
        });
    }
}

impl Pending {
    fn collation(&self, table: &Charset) -> String {
        let (charset, collation) = if self.charset.is_some() || self.collation.is_some() {
            (&self.charset, &self.collation)
        } else {
            (&table.name, &table.collation)
        };
        // Servers leave out the collation that a character set has by itself.
        match (collation, charset.as_deref()) {
            (Some(collation), _) => collation.clone(),
            (None, Some("latin1")) => "latin1_swedish_ci".to_owned(),
            (None, Some("latin5")) => "latin5_turkish_ci".to_owned(),
            (None, Some(charset)) => format!("{charset}_general_ci"),
            (None, None) => String::new(),
        }
    }
}

/// Types of a server for which nothing can be invented.
const RARE_TYPES: &[&str] = &["xmltype", "mysql_json"];

/// What a foreign key can say about its rows.
const RULES: &[&str] = &[
    "on delete",
    "on update",
    "cascade",
    "restrict",
    "set null",
    "set default",
    "no action",
    "match full",
    "match partial",
    "match simple",
];

/// Reads the name of a character set or a collation.
fn charset(cursor: &mut Cursor) -> Result<String> {
    let name = cursor.clone().name()?.to_lowercase();
    if !collation::is_name(&name) {
        return Err(cursor.unexpected());
    }
    cursor.name()
}

/// Whether an expression is one column, or its text in small or in capital
/// letters.
fn only_changes_case(statement: &Statement, range: &Range<usize>) -> bool {
    const FUNCTIONS: &[&[u8]] = &[b"lower", b"upper", b"lcase", b"ucase"];
    statement.within(range).all(|token| match token.kind {
        Kind::Space | Kind::Name | Kind::Symbol(b'(' | b')') => true,
        Kind::Word => {
            let word = statement.bytes(&token.range).to_ascii_lowercase();
            FUNCTIONS.contains(&word.as_slice())
        }
        _ => false,
    })
}

fn single(column: &str) -> Key {
    Key {
        columns: vec![(column.to_owned(), None)],
        is_unique: true,
        title: String::new(),
        range: 0..0,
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
