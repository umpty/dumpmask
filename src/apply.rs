//! Writes a dump again with the decisions of a plan.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{Read, Write};

use crate::decision::{Decision, Mask};
use crate::detect::Finding;
use crate::error::{Error, Result};
use crate::evidence::Evidence;
use crate::json::{self, Leaf};
use crate::lexer::{Kind, unquote};
use crate::mask::Masker;
use crate::name::{ColumnName, TableName, plain};
use crate::plan::{Choice, ColumnPlan, Extent, Plan, Rule};
use crate::references::Names;
use crate::report::Report;
use crate::script::{About, Insert, Item, Meaning, Raw, Routine, Rows, Script, Server};
use crate::secret::Key;
use crate::settings::Content;
use crate::shape::Shape;
use crate::statement::{Edits, Statement};
use crate::value::Value;

pub(crate) struct Ready {
    pub(crate) name: TableName,
    pub(crate) columns: Vec<ReadyColumn>,
    pub(crate) has_rows: bool,
}

pub(crate) struct ReadyColumn {
    pub(crate) name: String,
    pub(crate) shape: Shape,
    pub(crate) is_counter: bool,
    pub(crate) action: Action,
    pub(crate) evidence: Evidence,
    pub(crate) inside: BTreeSet<Finding>,
}

pub(crate) enum Action {
    Keep,
    Computed,
    Mask(Box<Masker>),
    Paths(BTreeMap<String, Leaf>),
}

pub(crate) struct Applier<'a, W> {
    pub(crate) plan: &'a Plan,
    pub(crate) key: &'a Key,
    out: W,
    pub(crate) tables: HashMap<TableName, Ready>,
    pub(crate) report: Report,
    /// How many line ends the result has at its end.
    line_ends: usize,
    /// For each column that is followed: the types of the numbers in it and
    /// the longest number.
    numbers: HashMap<ColumnName, Vec<(String, u64, usize)>>,
    /// For each column that is followed, how the first of its group compares.
    pub(crate) first_rules: HashMap<ColumnName, Rule>,
}

/// Reads a dump and writes the masked one.
pub(crate) fn apply(input: impl Read, plan: &Plan, key: &Key, out: impl Write) -> Result<Report> {
    let mut script = Script::new(input);
    let mut applier = Applier {
        plan,
        key,
        out,
        tables: HashMap::new(),
        report: Report::default(),
        line_ends: 2,
        numbers: HashMap::new(),
        first_rules: HashMap::new(),
    };
    while let Some(item) = script.next()? {
        match item {
            Item::Plain(bytes) => applier.plain(&bytes)?,
            Item::Comment(_) if !plan.keeps_comments => applier.report.comments += 1,
            Item::Comment(bytes) => applier.write(&bytes)?,
            Item::Statement(statement, meaning) => applier.statement(&statement, meaning)?,
            Item::Insert(statement, insert) => applier.insert(&mut script, &statement, &insert)?,
        }
    }
    let has_tail = script.has_tail();
    if !has_tail {
        applier
            .report
            .doubts
            .push("the dump does not say whether it is complete, as one with comments does".into());
    }
    applier.finish(has_tail)
}

impl<W: Write> Applier<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        if !bytes.is_empty() {
            let ends = bytes
                .iter()
                .rev()
                .take_while(|byte| **byte == b'\n')
                .count();
            self.line_ends = if ends == bytes.len() {
                self.line_ends + ends
            } else {
                ends
            };
        }
        self.out.write_all(bytes).map_err(Error::Write)
    }

    /// Writes space, without the empty lines that comments leave behind.
    fn plain(&mut self, bytes: &[u8]) -> Result<()> {
        if self.plan.keeps_comments {
            return self.write(bytes);
        }
        let surplus = bytes
            .iter()
            .take_while(|byte| **byte == b'\n')
            .count()
            .saturating_sub(2_usize.saturating_sub(self.line_ends));
        self.write(&bytes[surplus..])
    }

    fn drops(&self, about: &About) -> bool {
        match about {
            About::Table(table) => self.plan.extent(table) == Extent::Nothing,
            About::Sequence(_) => false,
            About::Code(title) => self.plan.code.get(title) == Some(&Choice::Drop),
        }
    }

    fn statement(&mut self, statement: &Statement, meaning: Meaning) -> Result<()> {
        let mut edits = Edits::new();
        match meaning {
            Meaning::Structure { about, .. } if about.iter().any(|about| self.drops(about)) => {
                return Ok(());
            }
            Meaning::Table(table) if self.plan.extent(&table.name) == Extent::Nothing => {
                self.report.dropped_tables.insert(table.name);
                return Ok(());
            }
            Meaning::Structure { comments, about } => {
                for about in &about {
                    if let About::Sequence(title) = about {
                        self.report.plain_code.push(plain(title));
                    }
                }
                if !self.plan.keeps_comments {
                    self.report.comments += comments.len();
                    edits.extend(comments.into_iter().map(|range| (range, vec![])));
                    self.inner_comments(statement, &mut edits);
                }
            }
            Meaning::Table(table) => edits = self.define(statement, &table)?,
            Meaning::Placeholder(name) => {
                if self.plan.code.get(&format!("view {name}")) == Some(&Choice::Drop) {
                    return Ok(());
                }
                if !self.plan.keeps_comments {
                    self.inner_comments(statement, &mut edits);
                }
            }
            Meaning::Code(routine) => match self.routine(statement, &routine)? {
                Some(changes) => edits = changes,
                None => return Ok(()),
            },
            Meaning::Server(server) => {
                if !self.plan.keeps_server {
                    *self.report.server.entry(server).or_default() += 1;
                    return Ok(());
                }
            }
        }
        let mut out = Vec::with_capacity(statement.raw.len());
        statement.write(edits, &mut out);
        self.write(&out)
    }

    /// Takes out the comments between the words of a statement.
    pub(crate) fn inner_comments(&mut self, statement: &Statement, edits: &mut Edits) {
        let is_comment = |token: &&crate::lexer::Token| token.kind == Kind::Comment;
        for token in statement.tokens.iter().filter(is_comment) {
            self.report.comments += 1;
            edits.push((token.range.clone(), b" ".to_vec()));
        }
    }

    fn routine(&mut self, statement: &Statement, routine: &Routine) -> Result<Option<Edits>> {
        let accepted = match self.plan.code.get(&routine.title) {
            Some(Choice::Drop) => {
                self.report.dropped_code.push(plain(&routine.title));
                if self.plan.seen.contains_key(&routine.title) {
                    self.report.stale.push(plain(&routine.title));
                }
                return Ok(None);
            }
            Some(Choice::Keep(accepted)) => accepted.as_slice(),
            _ if routine.content < Content::Text => &[],
            _ => {
                return Err(statement.error(format!(
                    "the plan has no decision for {}",
                    plain(&routine.title)
                )));
            }
        };
        for used in &routine.uses {
            let about = [
                About::Table(used.clone()),
                About::Code(format!("view {used}")),
                About::Code(format!("function {used}")),
                About::Code(format!("library {used}")),
            ];
            if about.iter().any(|about| self.drops(about)) {
                return Err(statement.error(format!(
                    "{} needs {}, which is left out: drop it as well",
                    plain(&routine.title),
                    plain(&used.to_string())
                )));
            }
        }
        let mut edits = Edits::new();
        if let Some(definer) = &routine.definer
            && !self.plan.keeps_definers
        {
            self.report.definers += 1;
            edits.push((definer.clone(), vec![]));
        }
        self.keep_code(
            statement,
            &routine.title,
            &routine.range,
            routine.content,
            accepted,
        )
        .map_err(|problem| statement.error(problem))?;
        self.look_at_hidden(statement, routine, accepted);
        Ok(Some(edits))
    }

    /// Looks for people in the parts of code that only some servers read.
    fn look_at_hidden(&mut self, statement: &Statement, routine: &Routine, accepted: &[Finding]) {
        let mut evidence = Evidence::default();
        let mut start = None;
        for token in statement.within(&routine.body) {
            match (token.kind, start) {
                (Kind::Open, None) => start = Some(token.range.start),
                (Kind::Close, Some(open)) => {
                    evidence.add_text(statement.bytes(&(open..token.range.end)));
                    start = None;
                }
                _ => {}
            }
        }
        self.report.look_at(&routine.title, &evidence, accepted);
    }

    /// Notes that code is copied, and looks at the texts in it.
    pub(crate) fn keep_code(
        &mut self,
        statement: &Statement,
        title: &str,
        range: &std::ops::Range<usize>,
        content: Content,
        accepted: &[Finding],
    ) -> std::result::Result<(), String> {
        let mark = self.plan.salt.mark(title, statement.bytes(range));
        self.check_seen(title, &mark)?;
        let mut evidence = Evidence::default();
        for token in statement.within(range) {
            let bytes = statement.bytes(&token.range);
            match token.kind {
                Kind::Text => {
                    evidence.add_text(&unquote(bytes, statement.quoting.backslash));
                }
                Kind::Comment => evidence.add_text(bytes),
                _ => {}
            }
        }
        if content < Content::Text {
            self.report.plain_code.push(plain(title));
        } else {
            self.report.code.push(plain(title));
        }
        self.report.look_at(title, &evidence, accepted);
        Ok(())
    }

    fn insert<R: Read>(
        &mut self,
        script: &mut Script<R>,
        statement: &Statement,
        insert: &Insert,
    ) -> Result<()> {
        if !self.tables.contains_key(&insert.table)
            && self.plan.extent(&insert.table) != Extent::Everything
        {
            self.report.dropped_tables.insert(insert.table.clone());
            return script.rows(&mut Nothing);
        }
        let mut ready = self.tables.remove(&insert.table).ok_or_else(|| {
            statement.error("these rows belong to a table that the dump does not define before")
        })?;
        if !ready.has_rows {
            script.rows(&mut Nothing)?;
            self.tables.insert(insert.table.clone(), ready);
            return Ok(());
        }
        let places = match &insert.columns {
            None => (0..ready.columns.len()).collect(),
            Some(names) => names
                .iter()
                .map(|name| {
                    let name = name.to_lowercase();
                    ready
                        .columns
                        .iter()
                        .position(|column| column.name.to_lowercase() == name)
                })
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| {
                    statement.error("these rows name a column that the table does not have")
                })?,
        };
        let mut edits = Edits::new();
        if !self.plan.keeps_comments {
            self.inner_comments(statement, &mut edits);
        }
        let mut head = vec![];
        statement.write(edits, &mut head);
        self.write(&head)?;
        self.line_ends = 0;
        let mut writer = RowWriter {
            table: &mut ready,
            places,
            backslash: statement.quoting.backslash,
            out: &mut self.out,
            buffer: vec![],
            rows: 0,
        };
        script.rows(&mut writer)?;
        self.report.rows += writer.rows;
        self.tables.insert(insert.table.clone(), ready);
        Ok(())
    }

    fn finish(mut self, has_tail: bool) -> Result<Report> {
        self.out.flush().map_err(Error::Write)?;
        for (is_kept, what) in [
            (self.plan.keeps_comments, "comments"),
            (self.plan.keeps_definers, "definers"),
            (self.plan.keeps_server, "statements about the server"),
        ] {
            if is_kept {
                self.report.code.push(what.to_owned());
            }
        }
        let mut tables: Vec<Ready> = std::mem::take(&mut self.tables).into_values().collect();
        tables.sort_by(|one, other| one.name.cmp(&other.name));
        let counters: HashSet<ColumnName> = tables
            .iter()
            .flat_map(|table| {
                let counters = table.columns.iter().filter(|column| column.is_counter);
                counters.map(|column| table.name.column(&column.name).folded())
            })
            .collect();
        let mut names = Names::default();
        for table in &tables {
            let columns = table.columns.iter().map(|column| column.name.as_str());
            names.add(&table.name, columns);
        }
        let followed: HashSet<ColumnName> = tables
            .iter()
            .filter(|table| table.has_rows)
            .flat_map(|table| {
                table
                    .columns
                    .iter()
                    .map(|column| table.name.column(&column.name).folded())
            })
            .filter_map(|name| match self.plan.root(&name) {
                Ok((root, _)) if root != name => Some(root),
                _ => None,
            })
            .collect();
        for table in &tables {
            self.report.tables += 1;
            if !table.has_rows {
                continue;
            }
            for column in &table.columns {
                let name = table.name.column(&column.name).folded();
                self.finish_column(&name, column, &counters, (&followed, &names))?;
            }
        }
        let dropped = &self.report.dropped_tables;
        let defined = |name: &&TableName| {
            !dropped.contains(name) && !tables.iter().any(|table| table.name == **name)
        };
        let absent = self.plan.tables.keys().filter(defined);
        self.report.absent = absent.map(|name| plain(&name.to_string())).collect();
        if tables.is_empty() && self.report.dropped_tables.is_empty() {
            return Err(Error::Refused("the dump defines no table".to_owned()));
        }
        // Alone each of these can be right. Together they mean a cut off dump.
        if !has_tail && !self.report.absent.is_empty() {
            return Err(Error::Refused(format!(
                "the dump does not say whether it is complete, and lacks tables of the plan: {}",
                self.report.absent.join(", ")
            )));
        }
        for (root, numbers) in &self.numbers {
            check_numbers(root, numbers)?;
        }
        Ok(self.report)
    }

    fn finish_column(
        &mut self,
        name: &ColumnName,
        column: &ReadyColumn,
        counters: &HashSet<ColumnName>,
        (followed, names): (&HashSet<ColumnName>, &Names),
    ) -> Result<()> {
        match &column.action {
            Action::Keep => {
                let Ok((root, ColumnPlan::Whole(decision))) = self.plan.root(name) else {
                    return Ok(());
                };
                // A generated column that is made of copied ones is copied too.
                let accepted = match decision {
                    Decision::Keep(accepted) => accepted.as_slice(),
                    _ => &[],
                };
                if counters.contains(&root) {
                    self.report
                        .counters
                        .entry(name.table.clone())
                        .or_default()
                        .push(plain(&name.column));
                } else {
                    self.report
                        .chosen
                        .entry(name.table.clone())
                        .or_default()
                        .push((column.shape.rank(), plain(&name.column)));
                }
                self.report
                    .look_at(&name.to_string(), &column.evidence, accepted);
            }
            Action::Paths(_) => {
                for finding in &column.inside {
                    self.report.problems.push(format!(
                        "a kept path of {} holds {}: mask it, or add {} behind keep",
                        plain(&name.to_string()),
                        finding.description(),
                        finding.word()
                    ));
                }
            }
            Action::Mask(masker) => {
                self.report.doubt_masker(&name.to_string(), masker);
                if masker.mask != Mask::Number {
                    return Ok(());
                }
                let Shape::Integer { most, .. } = column.shape else {
                    return Ok(());
                };
                let (root, _) = self.plan.root(name).map_err(Error::Refused)?;
                if root == *name
                    && !followed.contains(name)
                    && names.is_reference(&name.table, &column.name, &column.shape)
                {
                    self.report.doubts.push(format!(
                        "{}: named like a reference, but masked on its own. A join through it finds fewer rows unless it follows the column that it refers to",
                        plain(&name.to_string())
                    ));
                }
                self.numbers.entry(root).or_default().push((
                    plain(&name.to_string()),
                    most,
                    masker.most_digits,
                ));
            }
            Action::Computed => {}
        }
        Ok(())
    }
}

/// Two integer types of different size agree on all numbers but the longest.
fn check_numbers(root: &ColumnName, numbers: &[(String, u64, usize)]) -> Result<()> {
    let Some(least) = numbers.iter().map(|(_, most, _)| *most).min() else {
        return Ok(());
    };
    let is_same = numbers.iter().all(|(_, most, _)| *most == least);
    let longest = numbers.iter().map(|(_, _, digits)| *digits).max();
    if is_same || longest < Some(least.to_string().len()) {
        return Ok(());
    }
    let names: Vec<&str> = numbers.iter().map(|(name, _, _)| name.as_str()).collect();
    Err(Error::Refused(format!(
        "{} have integer types of different sizes with numbers too long to keep them equal: keep {} instead",
        names.join(", "),
        plain(&root.to_string())
    )))
}

/// Reads rows that are left out.
pub(crate) struct Nothing;

impl Rows for Nothing {
    fn plain(&mut self, _: &[u8]) -> Result<()> {
        Ok(())
    }

    fn value(&mut self, _: usize, _: &Raw, _: u64) -> Result<()> {
        Ok(())
    }

    fn end_of_row(&mut self, _: usize, _: u64) -> Result<()> {
        Ok(())
    }
}

struct RowWriter<'a, W> {
    table: &'a mut Ready,
    places: Vec<usize>,
    backslash: bool,
    out: &'a mut W,
    buffer: Vec<u8>,
    rows: u64,
}

impl<W: Write> Rows for RowWriter<'_, W> {
    fn plain(&mut self, bytes: &[u8]) -> Result<()> {
        self.out.write_all(bytes).map_err(Error::Write)
    }

    fn value(&mut self, place: usize, raw: &Raw, line: u64) -> Result<()> {
        let Some(place) = self.places.get(place) else {
            return Err(Error::dump(line, "a row has more values than columns"));
        };
        let column = &mut self.table.columns[*place];
        let name = || plain(&self.table.name.column(&column.name).to_string());
        let value = raw
            .value()
            .ok_or_else(|| Error::dump(line, format!("a value of {} is not known", name())))?;
        let masked = match &mut column.action {
            Action::Keep => {
                column.evidence.add(&value, &column.shape);
                return self.out.write_all(raw.bytes).map_err(Error::Write);
            }
            Action::Computed => Value::Default,
            Action::Mask(masker) => masker
                .apply(&value)
                .map_err(|problem| Error::dump(line, format!("a value of {} {problem}", name())))?,
            Action::Paths(_) if value.bytes().is_empty() => value,
            Action::Paths(leaves) => json::mask_paths(value.bytes(), leaves, &mut column.inside)
                .map(Value::Text)
                .map_err(|problem| {
                    Error::dump(line, format!("a value of {} {}", name(), plain(&problem)))
                })?,
        };
        self.buffer.clear();
        masked.write(self.backslash, &mut self.buffer);
        self.out.write_all(&self.buffer).map_err(Error::Write)
    }

    fn end_of_row(&mut self, values: usize, line: u64) -> Result<()> {
        if values != self.places.len() {
            return Err(Error::dump(line, "a row has fewer values than columns"));
        }
        self.rows += 1;
        Ok(())
    }
}

/// What the report calls a kind of statement about the server.
pub(crate) fn describe(server: Server) -> &'static str {
    match server {
        Server::Replication => "replication",
        Server::Accounts => "accounts and plugins",
        Server::Histograms => "statistics with real values",
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const DUMPS: [&[u8]; 2] = [
        include_bytes!("../tests/cli/mysql.sql"),
        include_bytes!("../tests/cli/mariadb.sql"),
    ];
    /// Pieces that change how the rest is read.
    const PIECES: &[&[u8]] = &[
        b"'",
        b"\"",
        b"`",
        b"\\",
        b"/*",
        b"/*!",
        b"/*M!",
        b"*/",
        b"--",
        b"-- ",
        b"#",
        b";",
        b";;",
        b"(",
        b")",
        b",",
        b"\n",
        b"\0",
        b"\xff",
        b"0x",
        b"_binary ",
        b"DELIMITER ;;\n",
        b"DEFAULT",
        b"COMMENT 'x'",
        b"NULL",
        b"CHECK (1)",
        b"SET sql_mode='NO_BACKSLASH_ESCAPES';",
        b" VALUES ",
    ];

    /// A plan that copies all that it is asked about.
    fn copying(dump: &[u8]) -> Plan {
        let keep = "keep email phone iban card json php binary";
        let mut text = String::from("version = 1\n[settings]\n");
        for setting in ["comments", "definers", "server"] {
            text.extend([setting, " = \"keep\"\n"]);
        }
        let mut plan = Plan::parse(&text).unwrap();
        let Decision::Keep(accepted) = Decision::parse(keep).unwrap() else {
            panic!("{keep} is a decision to keep");
        };
        let mut script = Script::new(dump);
        while let Ok(Some(item)) = script.next() {
            match item {
                Item::Statement(_, Meaning::Table(table)) => {
                    let columns = table.columns.iter().map(|column| {
                        let decision = if column.is_computed {
                            Decision::Computed
                        } else {
                            Decision::Keep(accepted.clone())
                        };
                        (column.name.to_lowercase(), ColumnPlan::Whole(decision))
                    });
                    let table_plan = crate::plan::TablePlan {
                        extent: Extent::Everything,
                        columns: columns.collect(),
                    };
                    for code in &table.code {
                        let choice = Choice::Keep(accepted.clone());
                        plan.code.insert(code.title.clone(), choice);
                    }
                    plan.tables.insert(table.name.clone(), table_plan);
                }
                Item::Statement(_, Meaning::Code(routine)) => {
                    plan.code
                        .insert(routine.title, Choice::Keep(accepted.clone()));
                }
                Item::Insert(..) if script.rows(&mut Nothing).is_err() => break,
                _ => {}
            }
        }
        plan
    }

    /// Every value that is masked, under many keys. The dates are the ones
    /// with so few choices that chance would keep one now and then.
    #[test]
    fn no_real_date_is_left_under_any_key() {
        for dump in DUMPS {
            let undecided = crate::survey::Undecided::Mask;
            let survey = crate::survey::survey(dump, undecided).unwrap();
            let plan = Plan::parse(&survey.toml).unwrap();
            for number in 0..500_u32 {
                let mut out = vec![];
                apply(
                    dump,
                    &plan,
                    &Key::derived_from(&number.to_le_bytes()),
                    &mut out,
                )
                .unwrap();
                for real in [&b"'1977-07-07"[..], b"'1980-12-31"] {
                    let found = memchr::memmem::find(&out, real);
                    let line = found.map(|at| {
                        String::from_utf8_lossy(&out[at.saturating_sub(150)..at + 60]).into_owned()
                    });
                    assert_eq!(line, None, "{number}");
                }
            }
        }
    }

    proptest! {
        /// Whatever happens to a dump, it is copied exactly or refused.
        #[test]
        fn a_changed_dump_is_copied_or_refused(
            which in 0_usize..2,
            changes in prop::collection::vec((any::<prop::sample::Index>(), 0..PIECES.len(), 0_usize..12), 0..4),
        ) {
            let mut dump = DUMPS[which].to_vec();
            for (place, piece, length) in changes {
                let start = place.index(dump.len());
                let end = (start + length).min(dump.len());
                dump.splice(start..end, PIECES[piece].iter().copied());
            }
            let key = Key::derived_from(b"a secret of a test");
            let mut out = vec![];
            if apply(&dump[..], &copying(&dump), &key, &mut out).is_ok() {
                prop_assert!(out == dump);
            }
        }

        #[test]
        fn a_changed_dump_never_breaks_the_program(
            which in 0_usize..2,
            changes in prop::collection::vec((any::<prop::sample::Index>(), 0..PIECES.len(), 0_usize..12), 0..4),
        ) {
            let mut dump = DUMPS[which].to_vec();
            for (place, piece, length) in changes {
                let start = place.index(dump.len());
                let end = (start + length).min(dump.len());
                dump.splice(start..end, PIECES[piece].iter().copied());
            }
            let undecided = crate::survey::Undecided::Mask;
            if let Ok(survey) = crate::survey::survey(&dump[..], undecided) {
                let plan = Plan::parse(&survey.toml).unwrap();
                if plan.undecided().is_empty() {
                    let key = Key::derived_from(b"a secret of a test");
                    let _ = apply(&dump[..], &plan, &key, &mut vec![]);
                }
            }
        }
    }
}
