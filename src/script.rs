//! Reads a dump statement by statement and knows what each of them is for.
//! What it does not know stops the run.

use std::collections::HashMap;
use std::io::Read;
use std::ops::Range;

use crate::collation;
use crate::error::{Error, Result};
use crate::language::has_unknown;
use crate::lexer::{Kind, Lexer, Quoting, Token, unquote};
use crate::name::TableName;
use crate::settings::{Content, content, names};
use crate::simple;
use crate::statement::{Cursor, Statement, introduced, number};
use crate::table::Table;
use crate::value::Value;

/// More than a definition or a routine ever needs.
const LARGEST_STATEMENT: usize = 64 << 20;
/// In these a byte of a letter can look like a backslash.
const AMBIGUOUS_CHARSETS: &[&str] = &["big5", "gbk", "sjis", "cp932", "gb18030"];
/// The variables of a server that dumps set.
const VARIABLES: &[&str] = &[
    "autocommit",
    "character_set_client",
    "character_set_results",
    "character_set_connection",
    "character_set_database",
    "collation_connection",
    "collation_database",
    "default_storage_engine",
    "foreign_key_checks",
    "gtid_executed",
    "gtid_purged",
    "gtid_slave_pos",
    "innodb_stats_auto_recalc",
    "note_verbosity",
    "sql_log_bin",
    "sql_mode",
    "sql_notes",
    "sql_quote_show_create",
    "system_versioning_insert_history",
    "time_zone",
    "unique_checks",
];
const SQL_MODES: &[&str] = &[
    "",
    "allow_invalid_dates",
    "ansi",
    "ansi_quotes",
    "db2",
    "empty_string_is_null",
    "error_for_division_by_zero",
    "high_not_precedence",
    "ignore_bad_table_options",
    "ignore_space",
    "maxdb",
    "mssql",
    "mysql323",
    "mysql40",
    "no_auto_create_user",
    "no_auto_value_on_zero",
    "no_backslash_escapes",
    "no_dir_in_create",
    "no_engine_substitution",
    "no_field_options",
    "no_key_options",
    "no_table_options",
    "no_unsigned_subtraction",
    "no_zero_date",
    "no_zero_in_date",
    "only_full_group_by",
    "oracle",
    "pad_char_to_full_length",
    "pipes_as_concat",
    "postgresql",
    "real_as_float",
    "simultaneous_assignment",
    "strict_all_tables",
    "strict_trans_tables",
    "time_round_fractional",
    "time_truncate_fractional",
    "traditional",
];
const HEADS: &[&[u8]] = &[b"-- MySQL dump ", b"-- MariaDB dump "];
const TAIL: &[u8] = b"-- Dump completed";

const CODE: &[&str] = &[
    "view",
    "trigger",
    "procedure",
    "function",
    "event",
    "package body",
    "package",
    "library",
];
/// What Percona Server writes around the data for one of its engines. These
/// are always the same, so they are known by every letter.
const PERCONA: &[&str] = &[
    "/*!50717 SELECT COUNT(*) INTO @rocksdb_has_p_s_session_variables FROM INFORMATION_SCHEMA.TABLES WHERE TABLE_SCHEMA = 'performance_schema' AND TABLE_NAME = 'session_variables' */;",
    "/*!50717 SET @rocksdb_get_is_supported = IF (@rocksdb_has_p_s_session_variables, 'SELECT COUNT(*) INTO @rocksdb_is_supported FROM performance_schema.session_variables WHERE VARIABLE_NAME=\\'rocksdb_bulk_load\\'', 'SELECT 0') */;",
    "/*!50717 PREPARE s FROM @rocksdb_get_is_supported */;",
    "/*!50717 EXECUTE s */;",
    "/*!50717 DEALLOCATE PREPARE s */;",
    "/*!50717 SET @rocksdb_enable_bulk_load = IF (@rocksdb_is_supported, 'SET SESSION rocksdb_bulk_load = 1', 'SET @rocksdb_dummy_bulk_load = 0') */;",
    "/*!50717 PREPARE s FROM @rocksdb_enable_bulk_load */;",
    "/*!50112 SET @disable_bulk_load = IF (@is_rocksdb_supported, 'SET SESSION rocksdb_bulk_load = @old_rocksdb_bulk_load', 'SET @dummy_rocksdb_bulk_load = 0') */;",
    "/*!50112 PREPARE s FROM @disable_bulk_load */;",
    "/*!50112 EXECUTE s */;",
    "/*!50112 DEALLOCATE PREPARE s */;",
];
/// Statements about the server.
const SERVER: &[(&str, Server)] = &[
    ("change master", Server::Replication),
    ("change replication", Server::Replication),
    ("start slave", Server::Replication),
    ("start replica", Server::Replication),
    ("stop slave", Server::Replication),
    ("stop replica", Server::Replication),
    ("stop all slaves", Server::Replication),
    ("start all slaves", Server::Replication),
    ("reset", Server::Replication),
    ("select coalesce", Server::Accounts),
    ("execute immediate", Server::Accounts),
    ("grant", Server::Accounts),
    ("revoke", Server::Accounts),
    ("alter user", Server::Accounts),
    ("drop user", Server::Accounts),
    ("drop role", Server::Accounts),
    ("install", Server::Accounts),
];

pub(crate) enum Item {
    /// Space between statements, or a line for the client.
    Plain(Vec<u8>),
    Comment(Vec<u8>),
    Statement(Statement, Meaning),
    /// The start of an `INSERT`, up to its first row.
    Insert(Statement, Insert),
}

pub(crate) enum About {
    Table(TableName),
    Code(String),
    /// A counter with a real number in it.
    Sequence(String),
}

pub(crate) struct Insert {
    pub(crate) table: TableName,
    pub(crate) columns: Option<Vec<String>>,
}

pub(crate) enum Meaning {
    /// It holds names and settings only.
    Structure {
        comments: Vec<Range<usize>>,
        /// What it is about, as a plan calls it. After `DROP TABLE` that can
        /// also be a view.
        about: Vec<About>,
    },
    Table(Box<Table>),
    /// A stand-in for a view, which holds the names of its columns only.
    Placeholder(TableName),
    /// A view, trigger, routine, event or library.
    Code(Routine),
    /// Something about the server and not about its data.
    Server(Server),
}

pub(crate) struct Routine {
    pub(crate) title: String,
    pub(crate) database: Option<String>,
    pub(crate) definer: Option<Range<usize>>,
    pub(crate) content: Content,
    /// What has to be there when it is made: the tables, views and functions
    /// of a view, the table of a trigger, and the libraries of a routine.
    pub(crate) uses: Vec<TableName>,
    /// The whole statement after the account that defined it.
    pub(crate) range: Range<usize>,
    /// What stands behind the name.
    pub(crate) body: Range<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Server {
    Replication,
    Accounts,
    /// Statistics that hold real values.
    Histograms,
}

/// One value in the bytes of the dump.
pub(crate) struct Raw<'a> {
    pub(crate) bytes: &'a [u8],
    word: &'a [u8],
    token: &'a [u8],
    kind: Kind,
    backslash: bool,
}

/// Receives the rows of an `INSERT`.
pub(crate) trait Rows {
    /// Everything between the values.
    fn plain(&mut self, bytes: &[u8]) -> Result<()>;
    fn value(&mut self, place: usize, raw: &Raw, line: u64) -> Result<()>;
    fn end_of_row(&mut self, values: usize, line: u64) -> Result<()>;
}

impl Raw<'_> {
    pub(crate) fn value(&self) -> Option<Value> {
        match self.kind {
            Kind::Text if self.word.is_empty() => {
                Some(Value::Text(unquote(self.token, self.backslash)))
            }
            Kind::Text => introduced(self.word, unquote(self.token, self.backslash)),
            Kind::Number => match number(self.token)? {
                Value::Number(_) => Some(Value::Number(self.bytes.to_vec())),
                value if self.word.is_empty() => Some(value),
                _ => None,
            },
            _ if self.token.eq_ignore_ascii_case(b"null") => Some(Value::Null),
            _ if self.token.eq_ignore_ascii_case(b"default") => Some(Value::Default),
            _ => None,
        }
    }
}

pub(crate) struct Script<R> {
    lexer: Lexer<R>,
    pub(crate) database: Option<String>,
    modes: HashMap<Vec<u8>, Quoting>,
    has_head: bool,
    has_tail: bool,
    scratch: Vec<u8>,
}

impl<R: Read> Script<R> {
    pub(crate) fn new(input: R) -> Self {
        Self {
            lexer: Lexer::new(input),
            database: None,
            modes: HashMap::new(),
            has_head: false,
            has_tail: false,
            scratch: vec![],
        }
    }

    /// Whether the dump says itself that it is complete.
    pub(crate) fn has_tail(&self) -> bool {
        self.has_tail
    }

    pub(crate) fn next(&mut self) -> Result<Option<Item>> {
        let Some(kind) = self.lexer.next()? else {
            if self.has_head && !self.has_tail {
                return Err(self
                    .lexer
                    .error("the dump ends early: its last line \"Dump completed\" is missing"));
            }
            return Ok(None);
        };
        let bytes = self.lexer.token();
        match kind {
            Kind::Space => Ok(Some(Item::Plain(bytes.to_vec()))),
            Kind::Sandbox if self.lexer.line() == 1 => Ok(Some(Item::Plain(bytes.to_vec()))),
            Kind::Comment => {
                self.has_head |= HEADS.iter().any(|head| bytes.starts_with(head));
                // A second dump in the same file ends with a line of its own.
                self.has_tail = bytes.starts_with(TAIL)
                    || (self.has_tail && !HEADS.iter().any(|head| bytes.starts_with(head)));
                Ok(Some(Item::Comment(bytes.to_vec())))
            }
            Kind::Word if bytes.eq_ignore_ascii_case(b"delimiter") => {
                self.lexer.delimiter_line()?;
                Ok(Some(Item::Plain(self.lexer.token().to_vec())))
            }
            Kind::Word | Kind::Open => self.statement(kind).map(Some),
            _ => Err(self.lexer.error("a statement should start here")),
        }
    }

    fn statement(&mut self, first: Kind) -> Result<Item> {
        let mut statement = Statement {
            raw: vec![],
            tokens: vec![],
            line: self.lexer.line(),
            quoting: self.lexer.quoting,
        };
        let word = self.lexer.token();
        let is_insert = first == Kind::Word
            && [&b"insert"[..], b"replace"]
                .iter()
                .any(|verb| word.eq_ignore_ascii_case(verb));
        let mut kind = first;
        let mut is_create = false;
        loop {
            let start = statement.raw.len();
            let bytes = self.lexer.token();
            statement.raw.extend_from_slice(bytes);
            if statement.raw.len() > LARGEST_STATEMENT {
                return Err(statement.error("this statement is too long"));
            }
            statement.tokens.push(Token {
                kind,
                range: start..statement.raw.len(),
            });
            let is_values = kind == Kind::Word
                && (bytes.eq_ignore_ascii_case(b"values") || bytes.eq_ignore_ascii_case(b"value"));
            if is_insert && is_values {
                let insert = self.insert(&statement)?;
                return Ok(Item::Insert(statement, insert));
            }
            if kind == Kind::End {
                break;
            }
            if kind == Kind::Word {
                is_create |= bytes.eq_ignore_ascii_case(b"create");
            }
            let is_between = matches!(kind, Kind::Space | Kind::Comment | Kind::Open | Kind::Close);
            if !is_between {
                self.lexer.takes_dollars =
                    is_create && kind == Kind::Word && bytes.eq_ignore_ascii_case(b"as");
            }
            let next = self.lexer.next()?;
            kind = next.ok_or_else(|| statement.error("the dump ends inside this statement"))?;
        }
        if is_insert {
            return Err(statement.error("this INSERT has no VALUES"));
        }
        let meaning = self.meaning(&statement)?;
        Ok(Item::Statement(statement, meaning))
    }

    fn insert(&self, statement: &Statement) -> Result<Insert> {
        let mut cursor = statement.cursor();
        cursor.at += 1;
        _ = cursor.take("delayed") || cursor.take("low_priority");
        cursor.take("ignore");
        if !cursor.take("into") {
            return Err(cursor.unexpected());
        }
        let table = cursor.table_name(self.database.as_deref())?;
        let mut columns = None;
        if cursor.take_symbol(b'(') {
            let mut names = vec![];
            while !cursor.take_symbol(b')') {
                names.push(cursor.name()?);
                cursor.take_symbol(b',');
            }
            columns = Some(names);
        }
        if cursor.take("values") || cursor.take("value") {
            return Ok(Insert { table, columns });
        }
        Err(cursor.unexpected())
    }

    /// Reads the rows after an [`Item::Insert`], up to the end of the statement.
    pub(crate) fn rows(&mut self, rows: &mut impl Rows) -> Result<()> {
        let mut wants_row = true;
        loop {
            let kind = self.token()?;
            match kind {
                Kind::Space => {}
                Kind::Symbol(b'(') if wants_row => {
                    rows.plain(b"(")?;
                    self.row(rows)?;
                    wants_row = false;
                    continue;
                }
                Kind::Symbol(b',') if !wants_row => wants_row = true,
                Kind::End if !wants_row => return rows.plain(self.lexer.token()),
                _ => return Err(self.lexer.error("this INSERT holds more than rows")),
            }
            rows.plain(self.lexer.token())?;
        }
    }

    fn token(&mut self) -> Result<Kind> {
        let line = self.lexer.line();
        self.lexer
            .next()?
            .ok_or_else(|| Error::dump(line, "the dump ends inside this INSERT"))
    }

    fn row(&mut self, rows: &mut impl Rows) -> Result<()> {
        let mut place = 0;
        let mut kind = self.token()?;
        loop {
            if kind == Kind::Space {
                rows.plain(self.lexer.token())?;
                kind = self.token()?;
                continue;
            }
            if kind == Kind::Symbol(b')') && place == 0 {
                rows.plain(b")")?;
                return rows.end_of_row(0, self.lexer.line());
            }
            kind = self.value(kind, place, rows)?;
            place += 1;
            while kind == Kind::Space {
                rows.plain(self.lexer.token())?;
                kind = self.token()?;
            }
            match kind {
                Kind::Symbol(b',') => rows.plain(b",")?,
                Kind::Symbol(b')') => {
                    rows.plain(b")")?;
                    return rows.end_of_row(place, self.lexer.line());
                }
                _ => return Err(self.lexer.error("a row holds something that is no value")),
            }
            kind = self.token()?;
        }
    }

    /// Reads one value and returns the token after it.
    fn value(&mut self, first: Kind, place: usize, rows: &mut impl Rows) -> Result<Kind> {
        let backslash = self.lexer.quoting.backslash;
        let line = self.lexer.line();
        if matches!(first, Kind::Text | Kind::Number) {
            let token = self.lexer.token();
            let raw = Raw {
                bytes: token,
                word: b"",
                token,
                kind: first,
                backslash,
            };
            rows.value(place, &raw, line)?;
            return self.token();
        }
        if !matches!(first, Kind::Word | Kind::Symbol(b'-')) {
            return Err(self.lexer.error("a row holds something that is no value"));
        }
        let mut scratch = std::mem::take(&mut self.scratch);
        scratch.clear();
        scratch.extend_from_slice(self.lexer.token());
        let word = scratch.len();
        let mut kind = self.token()?;
        while kind == Kind::Space && first == Kind::Word {
            scratch.extend_from_slice(self.lexer.token());
            kind = self.token()?;
        }
        let is_joined = match first {
            Kind::Word => kind == Kind::Text,
            _ => kind == Kind::Number,
        };
        let start = scratch.len();
        if is_joined {
            scratch.extend_from_slice(self.lexer.token());
        }
        let raw = if is_joined {
            Raw {
                bytes: &scratch,
                word: &scratch[..word],
                token: &scratch[start..],
                kind,
                backslash,
            }
        } else {
            Raw {
                bytes: &scratch,
                word: b"",
                token: &scratch[..word],
                kind: first,
                backslash,
            }
        };
        rows.value(place, &raw, line)?;
        self.scratch = scratch;
        if is_joined { self.token() } else { Ok(kind) }
    }

    fn meaning(&mut self, statement: &Statement) -> Result<Meaning> {
        if PERCONA
            .iter()
            .any(|known| known.as_bytes() == statement.raw)
        {
            return Ok(Meaning::Structure {
                comments: vec![],
                about: vec![],
            });
        }
        let mut cursor = statement.cursor();
        if cursor.is("set") {
            return self.set(statement);
        }
        if cursor.take("use") {
            self.database = Some(cursor.name()?);
            return simple::end(&cursor, vec![]);
        }
        if cursor.is("create") {
            return self.create(statement);
        }
        for (words, server) in SERVER {
            if cursor.take(words) {
                return Ok(Meaning::Server(*server));
            }
        }
        if cursor.clone().take("analyze table") && has_text(statement) {
            return Ok(Meaning::Server(Server::Histograms));
        }
        for start in ["drop table", "lock tables", "alter table"] {
            if cursor.take(start) {
                return about_table(cursor, self.database.as_deref());
            }
        }
        if cursor.clone().take("drop") {
            let mut cursor = cursor.clone();
            cursor.at += 1;
            for kind in CODE {
                if cursor.take(kind) {
                    cursor.take("if exists");
                    let name = cursor.table_name(self.database.as_deref())?;
                    if !cursor.is_done() {
                        return Err(cursor.unexpected());
                    }
                    return Ok(Meaning::Structure {
                        comments: vec![],
                        about: vec![About::Code(format!("{kind} {name}"))],
                    });
                }
            }
        }
        simple::read(cursor)
    }

    fn create(&mut self, statement: &Statement) -> Result<Meaning> {
        let database = self.database.clone();
        let database = database.as_deref();
        let mut cursor = statement.cursor();
        cursor.at += 1;
        if cursor.take("database") || cursor.take("schema") {
            cursor.take("if not exists");
            cursor.name()?;
            return simple::database(cursor);
        }
        if cursor.is("table") || cursor.is("temporary") || cursor.clone().take("or replace table") {
            let is_stand_in =
                statement.tokens[0].kind == Kind::Open && statement.raw.starts_with(b"/*!50001");
            let table = Table::read(statement, database)?;
            if is_stand_in && table.is_bare() {
                return Ok(Meaning::Placeholder(table.name));
            }
            return Ok(Meaning::Table(Box::new(table)));
        }
        let definer = read_start(&mut cursor)?;
        for words in ["user", "role", "server"] {
            if cursor.take(words) {
                return Ok(Meaning::Server(Server::Accounts));
            }
        }
        if cursor.take("sequence") {
            cursor.take("if not exists");
            let name = cursor.table_name(database)?;
            return simple::sequence(cursor, format!("sequence {name}"));
        }
        let Some(kind) = CODE.iter().find(|kind| cursor.take(kind)) else {
            return Err(cursor.unexpected());
        };
        cursor.take("if not exists");
        let name = cursor.table_name(database)?;
        if *kind == "view" && is_placeholder(cursor.clone()) {
            return Ok(Meaning::Placeholder(name));
        }
        let own = name.database.as_deref();
        let start = definer
            .as_ref()
            .map_or(0, |definer: &Range<usize>| definer.end);
        let body = cursor.range().start..statement.raw.len();
        let (content, uses) = match *kind {
            "view" => (view_content(&cursor)?, used_by_view(&cursor, own)),
            "trigger" => (Content::Text, table_of_trigger(cursor, own)?),
            "function" | "procedure" => (Content::Text, libraries(cursor, own)?),
            _ => (Content::Text, vec![]),
        };
        Ok(Meaning::Code(Routine {
            title: format!("{kind} {name}"),
            database: name.database.clone(),
            definer,
            content,
            uses,
            range: start..statement.raw.len(),
            body,
        }))
    }

    /// Reads settings. Each has to be one that a dump makes, with a value that
    /// is known for it.
    fn set(&mut self, statement: &Statement) -> Result<Meaning> {
        const REPLICATION: &[&str] = &["gtid_purged", "gtid_slave_pos", "gtid_executed"];
        let mut cursor = statement.cursor();
        cursor.at += 1;
        let start = cursor.clone();
        if start.is("password") || start.is("role") || start.clone().take("default role") {
            return Ok(Meaning::Server(Server::Accounts));
        }
        if cursor.take("names") || cursor.take("character set") {
            set_names(&mut cursor)?;
        } else {
            loop {
                _ = cursor.take("session") || cursor.take("global");
                let (name, is_own) = variable(&mut cursor)?;
                if REPLICATION.contains(&name.as_str()) {
                    return Ok(Meaning::Server(Server::Replication));
                }
                if !cursor.take_symbol(b'=') {
                    return Err(cursor.unexpected());
                }
                set_value(&mut cursor, &name, is_own)?;
                if !cursor.take_symbol(b',') {
                    break;
                }
            }
        }
        if !cursor.is_done() {
            return Err(cursor.unexpected());
        }
        self.follow_mode(statement);
        Ok(Meaning::Structure {
            comments: vec![],
            about: vec![],
        })
    }

    fn follow_mode(&mut self, statement: &Statement) {
        let mut cursor = statement.cursor();
        while !cursor.is_done() {
            let name = cursor.bytes().to_ascii_lowercase();
            cursor.at += 1;
            if !name.ends_with(b"sql_mode") || !cursor.take_symbol(b'=') {
                continue;
            }
            if name != b"sql_mode" {
                self.modes.insert(name, self.lexer.quoting);
            } else if cursor.kind() == Some(Kind::Text) {
                let mode = unquote(cursor.bytes(), false).to_ascii_uppercase();
                let has = |words: &[&str]| {
                    mode.split(|byte| *byte == b',')
                        .any(|part| words.iter().any(|word| part == word.as_bytes()))
                };
                self.lexer.quoting = Quoting {
                    backslash: !has(&["NO_BACKSLASH_ESCAPES"]),
                    ansi: has(&[
                        "ANSI_QUOTES",
                        "ANSI",
                        "ORACLE",
                        "MSSQL",
                        "DB2",
                        "MAXDB",
                        "POSTGRESQL",
                    ]),
                };
            } else {
                while cursor.take_symbol(b'@') {}
                let saved = self.modes.get(&cursor.bytes().to_ascii_lowercase());
                self.lexer.quoting = saved.copied().unwrap_or_default();
            }
        }
    }
}

/// The name of a variable, and whether the dump made it up.
fn variable(cursor: &mut Cursor) -> Result<(String, bool)> {
    let is_own = cursor.take_symbol(b'@') && !cursor.take_symbol(b'@');
    if !is_own {
        let place = cursor.at;
        let is_scope = cursor.take("session") || cursor.take("global");
        if is_scope && !cursor.take_symbol(b'.') {
            cursor.at = place;
        }
    }
    let name = cursor.name()?.to_lowercase();
    let is_known = if is_own {
        ["old_", "saved_", "save_"]
            .iter()
            .any(|start| name.starts_with(start))
            || name == "mysqldump_temp_log_bin"
    } else {
        VARIABLES.contains(&name.as_str())
    };
    if is_known {
        Ok((name, is_own))
    } else {
        Err(cursor.unexpected())
    }
}

/// Reads what stands behind `SET NAMES`.
fn set_names(cursor: &mut Cursor) -> Result<()> {
    read_charset(cursor)?;
    if cursor.take("collate") {
        read_charset(cursor)?;
    }
    Ok(())
}

fn read_charset(cursor: &mut Cursor) -> Result<()> {
    let name = cursor.clone().name()?.to_lowercase();
    if AMBIGUOUS_CHARSETS.contains(&name.as_str()) {
        return Err(cursor.statement.error(format!(
            "the character set {name} is not supported, make the dump with utf8mb4"
        )));
    }
    if !collation::is_name(&name) {
        return Err(cursor.unexpected());
    }
    cursor.at += 1;
    Ok(())
}

/// Reads the value of a variable: another variable, or one that it can have.
fn set_value(cursor: &mut Cursor, name: &str, is_own: bool) -> Result<()> {
    if cursor.kind() == Some(Kind::Symbol(b'@')) {
        variable(cursor)?;
        return Ok(());
    }
    if is_own {
        return Err(cursor.unexpected());
    }
    if name.starts_with("character_set") || name.starts_with("collation") {
        if cursor.take("null") {
            return Ok(());
        }
        return read_charset(cursor);
    }
    let is_known = match cursor.kind() {
        Some(Kind::Text) => {
            let text = unquote(cursor.bytes(), cursor.statement.quoting.backslash);
            match name {
                "sql_mode" => is_sql_mode(&text),
                "time_zone" => is_time_zone(&text),
                _ => false,
            }
        }
        Some(Kind::Number) => cursor.bytes() == b"0" || cursor.bytes() == b"1",
        _ => ["on", "off", "default", "innodb"]
            .iter()
            .any(|word| cursor.is(word)),
    };
    if !is_known {
        return Err(cursor.unexpected());
    }
    cursor.at += 1;
    Ok(())
}

fn is_sql_mode(text: &[u8]) -> bool {
    let is_mode = |mode: &[u8]| {
        SQL_MODES
            .iter()
            .any(|known| mode.eq_ignore_ascii_case(known.as_bytes()))
    };
    text.split(|byte| *byte == b',').all(is_mode)
}

fn is_time_zone(text: &[u8]) -> bool {
    const LONGEST: usize = 40;
    const ZONES: &[&str] = &[
        "SYSTEM", "UTC", "GMT", "CET", "MET", "EET", "WET", "EST", "MST", "HST",
    ];
    const REGIONS: &[&str] = &[
        "Africa",
        "America",
        "Antarctica",
        "Arctic",
        "Asia",
        "Atlantic",
        "Australia",
        "Brazil",
        "Canada",
        "Chile",
        "Etc",
        "Europe",
        "Indian",
        "Mexico",
        "Pacific",
        "US",
    ];
    let Ok(text) = std::str::from_utf8(text) else {
        return false;
    };
    let is_offset = text.starts_with(['+', '-'])
        && text[1..]
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b':');
    let is_place = text.split_once('/').is_some_and(|(region, place)| {
        let is_word = |byte: u8| byte.is_ascii_alphanumeric() || b"/_-+".contains(&byte);
        REGIONS.contains(&region) && place.bytes().all(is_word)
    });
    text.len() <= LONGEST && (ZONES.contains(&text) || is_offset || is_place)
}

fn has_text(statement: &Statement) -> bool {
    statement
        .tokens
        .iter()
        .any(|token| token.kind == Kind::Text)
}

/// Reads `DROP TABLE`, `LOCK TABLES` or `ALTER TABLE` after these words.
fn about_table(mut cursor: Cursor, database: Option<&str>) -> Result<Meaning> {
    cursor.take("if exists");
    let table = cursor.table_name(database)?;
    let is_known = cursor.is_done()
        || cursor.take("write")
        || cursor.take("read local")
        || cursor.take("read")
        || cursor.take("disable keys")
        || cursor.take("enable keys");
    if !is_known || !cursor.is_done() {
        return Err(cursor.unexpected());
    }
    Ok(Meaning::Structure {
        comments: vec![],
        about: vec![About::Code(format!("view {table}")), About::Table(table)],
    })
}

/// Reads `DEFINER=user@host` with the space after it.
fn read_definer(cursor: &mut Cursor) -> Result<Range<usize>> {
    let start = cursor.range().start;
    cursor.at += 1;
    if !cursor.take_symbol(b'=') {
        return Err(cursor.unexpected());
    }
    loop {
        if !matches!(cursor.kind(), Some(Kind::Name | Kind::Word | Kind::Text)) {
            return Err(cursor.unexpected());
        }
        cursor.at += 1;
        if !cursor.take_symbol(b'@') {
            break;
        }
    }
    let end = cursor.end_before();
    let after = cursor
        .statement
        .tokens
        .iter()
        .find(|token| token.range.start == end && token.kind == Kind::Space);
    Ok(start..after.map_or(end, |token| token.range.end))
}

/// Reads what can stand between `CREATE` and the kind of object. Returns the
/// place of the account that defined it.
fn read_start(cursor: &mut Cursor) -> Result<Option<Range<usize>>> {
    const KNOWN: &[&str] = &[
        "or replace",
        "aggregate",
        "sql security definer",
        "sql security invoker",
    ];
    let mut definer = None;
    loop {
        if cursor.is("definer") {
            definer = Some(read_definer(cursor)?);
        } else if cursor.take("algorithm") {
            cursor.take_symbol(b'=');
            if !["undefined", "merge", "temptable"]
                .iter()
                .any(|word| cursor.take(word))
            {
                return Err(cursor.unexpected());
            }
        } else if !KNOWN.iter().any(|words| cursor.take(words)) {
            return Ok(definer);
        }
    }
}

/// What a view holds. The cursor stands behind its name.
fn view_content(cursor: &Cursor) -> Result<Content> {
    let mut cursor = cursor.clone();
    if cursor.kind() == Some(Kind::Symbol(b'(')) {
        names(&mut cursor)?;
    }
    if !cursor.take("as") {
        return Err(cursor.unexpected());
    }
    let statement = cursor.statement;
    let start = cursor.range().start;
    // The server writes this part in a comment of its own.
    let mut last = cursor.clone();
    let mut end = statement.raw.len();
    while !last.is_done() {
        let place = last.range().start;
        if ["with cascaded check option", "with local check option"]
            .iter()
            .any(|words| last.take(words))
            && last.is_done()
        {
            end = place;
        } else if !last.is_done() {
            last.at += 1;
        }
    }
    let before = |token: &&Token| token.range.end <= end && token.kind != Kind::Space;
    if end < statement.raw.len()
        && let Some(open) = statement.tokens.iter().rfind(before)
        && open.kind == Kind::Open
    {
        end = open.range.start;
    }
    let body = start..end;
    let whole = 0..statement.raw.len();
    let mut tokens = statement.within(&whole);
    let holds_text = tokens.any(|token| match token.kind {
        Kind::Comment => true,
        Kind::Name => is_written_by_server(statement.bytes(&token.range)),
        _ => false,
    });
    if holds_text || has_unknown(statement, &body, |_| false) {
        return Ok(Content::Text);
    }
    Ok(content(statement, &body))
}

/// Whether a name was made of a piece of the query with a text or a comment in
/// it, as the server does for a column that has none.
fn is_written_by_server(name: &[u8]) -> bool {
    let inner = &name[1..name.len() - 1];
    [&b"'"[..], b"\"", b"/*", b"*/", b"--", b"#", b"$$"]
        .iter()
        .any(|mark| memchr::memmem::find(inner, mark).is_some())
}

/// The libraries behind `USING` in a routine of another language.
fn libraries(mut cursor: Cursor, database: Option<&str>) -> Result<Vec<TableName>> {
    let mut used = vec![];
    if cursor.kind() == Some(Kind::Symbol(b'(')) {
        cursor.brackets()?;
    }
    while !cursor.is_done() && !cursor.is("as") && !cursor.is("begin") && !cursor.is("return") {
        if cursor.take("using") && cursor.take_symbol(b'(') {
            while !cursor.take_symbol(b')') {
                used.push(cursor.table_name(database)?);
                if cursor.take("as") {
                    cursor.name()?;
                }
                cursor.take_symbol(b',');
            }
            break;
        }
        cursor.at += 1;
    }
    if database.is_none() {
        // The server writes the name of the database, which such a dump has not.
        for library in &mut used {
            library.database = None;
        }
    }
    Ok(used)
}

/// The tables, views and functions in a view. The server writes each column
/// with its table in front.
fn used_by_view(cursor: &Cursor, database: Option<&str>) -> Vec<TableName> {
    let tokens = &cursor.tokens;
    let bytes = |place: usize| cursor.statement.bytes(&tokens[place].range);
    let mut uses = vec![];
    for place in cursor.at..tokens.len() {
        if tokens[place].kind != Kind::Name || bytes(place - 1).eq_ignore_ascii_case(b"as") {
            continue;
        }
        let name = |place: usize| {
            let name = match tokens[place].kind {
                Kind::Name => unquote(bytes(place), false),
                Kind::Word => bytes(place).to_vec(),
                _ => return None,
            };
            Some(String::from_utf8_lossy(&name).into_owned())
        };
        let is_call = tokens
            .get(place + 1)
            .is_some_and(|token| token.kind == Kind::Symbol(b'('));
        let has_owner = tokens[place - 1].kind == Kind::Symbol(b'.');
        let owner = has_owner.then(|| name(place - 2)).flatten();
        let is_whole = match (&owner, database) {
            (None, _) => true,
            (Some(owner), Some(database)) => owner == database,
            (Some(_), None) => is_call,
        };
        if is_whole {
            let needed = name(place).map(|table| TableName {
                database: database.map(str::to_owned),
                table,
            });
            uses.extend(needed.filter(|needed| !uses.contains(needed)));
        }
    }
    uses
}

/// The table in `CREATE TRIGGER name BEFORE INSERT ON table`.
fn table_of_trigger(mut cursor: Cursor, database: Option<&str>) -> Result<Vec<TableName>> {
    while !cursor.take("on") {
        if cursor.is_done() {
            return Err(cursor.unexpected());
        }
        cursor.at += 1;
    }
    Ok(vec![cursor.table_name(database)?])
}

/// Whether a view selects nothing but `1` or `NULL` under other names.
fn is_placeholder(mut cursor: Cursor) -> bool {
    if !cursor.take("as select") {
        return false;
    }
    loop {
        let is_blank = cursor.take("null")
            || cursor.bytes() == b"1" && {
                cursor.at += 1;
                true
            };
        if !(is_blank && cursor.take("as") && cursor.name().is_ok()) {
            return false;
        }
        if cursor.is_done() {
            return true;
        }
        if !cursor.take_symbol(b',') {
            return false;
        }
    }
}
