//! Reads a dump and proposes a plan. It decides only where the decision is
//! safe: a mask, or a counter that the server made up.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::io::Read;

use crate::apply::{Nothing, describe};
use crate::decision::{Mask, fitting};
use crate::error::{Error, Result};
use crate::facts::{Facts, Kind};
use crate::mask::{MOST_SEEN, Masker, SHORTEST_TAG, Use};
use crate::name::{ColumnName, TableName, plain};
use crate::plan::{Compared, ROWS, SALT, VERSION, toml_key, toml_text};
use crate::prepare::check_mask;
use crate::references::{Names, is_quantity, words_of};
use crate::script::{Insert, Item, Meaning, Raw, Routine, Rows, Script, Server};
use crate::secret::Key;
use crate::seen::Salt;
use crate::settings::Content;
use crate::shape::Shape;
use crate::statement::Statement;
use crate::table::{Code, CodeKind, Column, Table};
use crate::words::TAG_LENGTH;

const DECIDE: &str = "DECIDE";
/// Databases with the accounts and settings of the server itself.
const SYSTEM_DATABASES: &[&str] = &["mysql", "sys"];

/// What to do where a person should decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Undecided {
    Ask,
    Mask,
}

#[derive(Debug)]
pub(crate) struct Survey {
    pub(crate) toml: String,
    pub(crate) columns: usize,
    pub(crate) undecided: usize,
    /// Columns that are named like a reference to a table nobody can tell.
    pub(crate) loose: Vec<String>,
    /// Whole numbers that are masked without a relation to any other column.
    pub(crate) alone: Vec<String>,
}

struct Seen {
    table: Table,
    facts: Vec<Facts>,
}

struct Line {
    kind: String,
    is_loose: bool,
    key: String,
    decision: String,
    reason: String,
    /// The decisions for the paths inside JSON, instead of one for the column.
    paths: Vec<(String, String, String)>,
}

/// Reads a dump and writes the plan for it.
pub(crate) fn survey(input: impl Read, undecided: Undecided) -> Result<Survey> {
    let mut script = Script::new(input);
    let (salt, salt_text) = Salt::random()
        .map_err(|error| Error::Refused(format!("the system gives no random salt: {error}")))?;
    let mut reader = Reader {
        salt,
        marks: vec![],
        lists: BTreeSet::new(),
        tables: vec![],
        places: HashMap::new(),
        code: vec![],
        uses: vec![],
        server: BTreeMap::new(),
        undefined: BTreeSet::new(),
    };
    while let Some(item) = script.next()? {
        match item {
            Item::Statement(statement, Meaning::Table(table)) => {
                reader.table(&statement, *table)?;
            }
            Item::Statement(statement, Meaning::Code(routine)) => {
                reader.routine(&statement, &routine);
            }
            Item::Statement(_, Meaning::Server(kind)) => {
                *reader.server.entry(kind).or_default() += 1;
            }
            Item::Statement(..) | Item::Plain(_) | Item::Comment(_) => {}
            Item::Insert(statement, insert) => reader.rows(&mut script, &statement, insert)?,
        }
    }
    if reader.tables.is_empty() {
        return Err(Error::Refused(
            "the dump defines no table: make it without --no-create-info".to_owned(),
        ));
    }
    reader.leave_out_users(undecided);
    let mut names = Names::default();
    for seen in &reader.tables {
        let columns = seen.table.columns.iter().map(|column| column.name.as_str());
        names.add(&seen.table.name, columns);
    }
    let proposal = Proposal {
        names,
        roots: roots(&reader.tables),
        tables: &reader.tables,
        undecided,
    };
    let lines = proposal.lines();
    let mut survey = proposal.write(&lines, &reader.code, &reader.server);
    let decisions = proposal.decisions(&lines);
    proposal.write_collations(&decisions, &mut survey.toml);
    reader.finish(&salt_text, &decisions, undecided, &mut survey.toml);
    Ok(survey)
}

/// Collects what a dump holds.
struct Reader {
    salt: Salt,
    /// What stands under `[seen]`.
    marks: Vec<(String, String)>,
    /// The columns with a list, which stays when the values are masked by chance.
    lists: BTreeSet<String>,
    tables: Vec<Seen>,
    places: HashMap<TableName, usize>,
    code: Vec<Part>,
    /// The code that needs something else to be there.
    uses: Vec<(String, Vec<TableName>)>,
    server: BTreeMap<Server, usize>,
    /// Tables with rows and without a definition.
    undefined: BTreeSet<TableName>,
}

impl Reader {
    fn table(&mut self, statement: &Statement, table: Table) -> Result<()> {
        if self
            .places
            .insert(table.name.clone(), self.tables.len())
            .is_some()
        {
            return Err(statement.error("a table is defined a second time"));
        }
        let facts = table.columns.iter().map(|_| Facts::default()).collect();
        if !is_system(table.name.database.as_deref()) {
            for part in &table.code {
                if let Some((decision, reason)) = proposed_code(part) {
                    let mark = self.salt.mark(&part.title, statement.bytes(&part.range));
                    self.marks.push((part.title.clone(), mark));
                    add_code(
                        &mut self.code,
                        (part.title.clone(), decision, reason.to_owned()),
                    );
                }
            }
            for column in &table.columns {
                let title = table.name.column(&column.name).folded().to_string();
                let kind = self.salt.column(&title, column);
                if column.members.is_some() {
                    self.lists.insert(title.clone());
                }
                self.marks.push((title, kind));
            }
        }
        self.tables.push(Seen { table, facts });
        Ok(())
    }

    fn routine(&mut self, statement: &Statement, routine: &Routine) {
        let (decision, reason) = if is_system(routine.database.as_deref()) {
            ("drop", "the server itself")
        } else {
            let mark = self
                .salt
                .mark(&routine.title, statement.bytes(&routine.range));
            self.marks.push((routine.title.clone(), mark));
            match routine.content {
                Content::Nothing => ("keep", "holds no text"),
                Content::Short => ("keep", "holds short texts only"),
                Content::Text if routine.title.starts_with("view ") => (
                    DECIDE,
                    "holds text or words that no server knows: keep or drop",
                ),
                Content::Text => (DECIDE, "can hold anything: read it, then keep or drop"),
            }
        };
        self.uses
            .push((routine.title.clone(), routine.uses.clone()));
        add_code(
            &mut self.code,
            (routine.title.clone(), decision, reason.to_owned()),
        );
    }

    /// Leaves out what needs something that is left out.
    fn leave_out_users(&mut self, undecided: Undecided) {
        loop {
            let is_out = |used: &TableName| {
                let titles = [
                    format!("view {used}"),
                    format!("function {used}"),
                    format!("library {used}"),
                ];
                self.code.iter().any(|(title, decision, _)| {
                    titles.contains(title) && left_out(title, decision, undecided)
                })
            };
            let found = self.uses.iter().find_map(|(title, uses)| {
                let used = uses.iter().find(|used| is_out(used))?;
                let place = self
                    .code
                    .iter()
                    .position(|(known, decision, _)| known == title && *decision != "drop")?;
                Some((place, used.to_string()))
            });
            let Some((place, used)) = found else {
                return;
            };
            self.code[place].1 = "drop";
            self.code[place].2 = format!("needs {}, which is left out", plain(&used));
        }
    }

    fn rows<R: Read>(
        &mut self,
        script: &mut Script<R>,
        statement: &Statement,
        insert: Insert,
    ) -> Result<()> {
        let place = self.places.get(&insert.table);
        let Some(seen) = place.and_then(|place| self.tables.get_mut(*place)) else {
            self.undefined.insert(insert.table);
            return script.rows(&mut Nothing);
        };
        let places = match &insert.columns {
            None => (0..seen.table.columns.len()).collect(),
            Some(names) => names
                .iter()
                .map(|name| seen.table.column(name))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| {
                    statement.error("these rows name a column that the table does not have")
                })?,
        };
        script.rows(&mut Counter { seen, places })
    }

    /// Writes what has no table, and the marks of what is copied or still has
    /// to be decided on. A mark of anything else would only confirm a guess.
    fn finish(
        mut self,
        salt: &str,
        decisions: &HashMap<String, String>,
        undecided: Undecided,
        out: &mut String,
    ) {
        let is_out = |title: &str| {
            self.code
                .iter()
                .any(|(known, decision, _)| known == title && left_out(title, decision, undecided))
        };
        self.marks
            .retain(|(title, mark)| match decisions.get(title) {
                // Without a hash it only names a type.
                Some(_) if !mark.contains(' ') => true,
                Some(decision) => {
                    decision == DECIDE
                        || decision.starts_with("keep")
                        || (decision == Mask::Random.word() && self.lists.contains(title))
                }
                None => !is_out(title),
            });
        for name in self.undefined {
            _ = writeln!(
                out,
                "\n[tables.{}]\n{} = \"drop\" # the dump has rows and no definition",
                toml_key(&name.to_string()),
                toml_text(ROWS)
            );
        }
        _ = writeln!(
            out,
            "\n# Written by dumpmask, to notice when something that is kept becomes something else.\n[seen]\n{SALT} = \"{salt}\""
        );
        self.marks.sort();
        self.marks.dedup_by(|next, first| {
            // Two pieces of code can have the same name, and each has its mark.
            let is_same = next.0 == first.0;
            if is_same && next.1 != first.1 {
                first.1 = format!("{}, {}", first.1, next.1);
            }
            is_same
        });
        for (title, mark) in self.marks {
            _ = writeln!(out, "{} = \"{mark}\"", toml_text(&title));
        }
    }
}

/// What to do with a part of a definition, and why. `None` when there is
/// nothing to decide.
fn proposed_code(part: &Code) -> Option<(&'static str, &'static str)> {
    Some(match (part.kind, part.content) {
        (CodeKind::Check, _) => ("drop", "invented values may not pass it"),
        (CodeKind::Partitions, _) => ("drop", "invented values may have no place in it"),
        (CodeKind::UniqueExpression, _) => ("drop", "invented values may not be unique in it"),
        (CodeKind::Hash, Content::Nothing | Content::Short) => {
            ("keep", "every value has a place in it")
        }
        (CodeKind::Other, Content::Nothing) => return None,
        (CodeKind::Other, Content::Short) => ("keep", "holds short texts only"),
        _ if part.can_drop => (DECIDE, "holds text: keep or drop"),
        _ => (DECIDE, "holds text: keep is the only choice"),
    })
}

/// Whether the plan leaves a piece of code out.
fn left_out(title: &str, decision: &str, undecided: Undecided) -> bool {
    let is_open = decision == DECIDE && undecided == Undecided::Mask;
    decision == "drop" || (is_open && !title.starts_with("computed "))
}

/// The title, the decision and the reason for a piece of code.
type Part = (String, &'static str, String);

/// Adds code to the list. Where two pieces have the same title, the one that
/// needs a decision is the one that counts.
fn add_code(code: &mut Vec<Part>, part: Part) {
    match code.iter_mut().find(|(title, _, _)| *title == part.0) {
        Some(known) if part.1 == DECIDE => *known = part,
        Some(_) => {}
        None => code.push(part),
    }
}

fn is_system(database: Option<&str>) -> bool {
    database.is_some_and(|database| SYSTEM_DATABASES.contains(&database))
}

struct Counter<'a> {
    seen: &'a mut Seen,
    places: Vec<usize>,
}

impl Rows for Counter<'_> {
    fn plain(&mut self, _: &[u8]) -> Result<()> {
        Ok(())
    }

    fn value(&mut self, place: usize, raw: &Raw, line: u64) -> Result<()> {
        let Some(place) = self.places.get(place) else {
            return Err(Error::dump(line, "a row has more values than columns"));
        };
        let column = &self.seen.table.columns[*place];
        let value = raw.value().ok_or_else(|| {
            let name = self.seen.table.name.column(&column.name).to_string();
            Error::dump(line, format!("a value of {} is not known", plain(&name)))
        })?;
        self.seen.facts[*place].add(&value, &column.shape);
        Ok(())
    }

    fn end_of_row(&mut self, values: usize, line: u64) -> Result<()> {
        if values == self.places.len() {
            Ok(())
        } else {
            Err(Error::dump(line, "a row has fewer values than columns"))
        }
    }
}

/// For every column in a reference: the one column that its group follows.
fn roots(tables: &[Seen]) -> HashMap<ColumnName, ColumnName> {
    let mut parents: HashMap<ColumnName, ColumnName> = HashMap::new();
    let find = |parents: &HashMap<ColumnName, ColumnName>, name: &ColumnName| {
        let mut at = name.clone();
        while let Some(next) = parents.get(&at) {
            at = next.clone();
        }
        at
    };
    for seen in tables {
        for reference in &seen.table.references {
            let known = |exact: bool| {
                tables.iter().map(|other| &other.table.name).find(|name| {
                    **name == reference.table || (!exact && name.is_like(&reference.table))
                })
            };
            let Some(target_table) = known(true).or_else(|| known(false)) else {
                continue;
            };
            let has = |target: &String| {
                let mut tables = tables.iter().map(|other| &other.table);
                tables.any(|table| table.name == *target_table && table.column(target).is_some())
            };
            let pairs = reference.columns.iter().zip(&reference.targets);
            for (column, target) in pairs.filter(|(_, target)| has(target)) {
                let child = find(&parents, &seen.table.name.column(column).folded());
                let parent = find(&parents, &target_table.column(target).folded());
                if child != parent {
                    parents.insert(child, parent);
                }
            }
        }
    }
    parents
        .keys()
        .map(|name| (name.clone(), find(&parents, name)))
        .collect()
}

struct Proposal<'a> {
    tables: &'a [Seen],
    names: Names,
    roots: HashMap<ColumnName, ColumnName>,
    undecided: Undecided,
}

impl Proposal<'_> {
    /// What to do with each column of each table.
    fn lines(&self) -> Vec<Vec<Line>> {
        let mut lines: Vec<Vec<Line>> = self
            .tables
            .iter()
            .map(|seen| {
                let columns = 0..seen.table.columns.len();
                columns.map(|place| self.column(seen, place)).collect()
            })
            .collect();
        self.join_texts(&mut lines);
        lines
    }

    /// Lets columns with the same name and kind of text follow the first of
    /// them, or one with a unique key. A join on them then finds what it found
    /// before, also where the server ignores an accent.
    fn join_texts(&self, lines: &mut [Vec<Line>]) {
        let words = [Mask::Text, Mask::Name, Mask::FirstName, Mask::LastName].map(Mask::word);
        let mut groups: BTreeMap<_, Vec<(usize, usize)>> = BTreeMap::new();
        for (table, seen) in self.tables.iter().enumerate() {
            let database = seen.table.name.database.as_deref();
            for (place, column) in seen.table.columns.iter().enumerate() {
                let line = &lines[table][place];
                let is_free =
                    seen.facts[place].kind().map(|(kind, _)| kind) == Some(Kind::Sentence);
                let is_word = matches!(column.kind.as_str(), "varchar" | "char");
                if is_word && !is_free && words.contains(&line.decision.as_str()) {
                    let name = column.name.to_lowercase();
                    let group = (database, name, line.decision.clone());
                    groups.entry(group).or_default().push((table, place));
                }
            }
        }
        for places in groups.into_values().filter(|places| places.len() > 1) {
            let name_of = |(table, place): (usize, usize)| {
                let seen = &self.tables[table].table;
                seen.name.column(&seen.columns[place].name).folded()
            };
            let is_unique = |(table, place): (usize, usize)| {
                let seen = &self.tables[table].table;
                seen.has_unique(&seen.columns[place].name)
            };
            let unique = places.iter().copied().find(|place| is_unique(*place));
            let first = unique.unwrap_or(places[0]);
            let root = name_of(first);
            for (table, place) in places.into_iter().filter(|place| *place != first) {
                let line = &mut lines[table][place];
                line.decision = format!("follow {root}");
                _ = write!(line.reason, ", named like {}", plain(&root.to_string()));
            }
        }
    }

    /// The decision on each column, at the end of a chain of followers.
    fn decisions(&self, lines: &[Vec<Line>]) -> HashMap<String, String> {
        let mut decisions = HashMap::new();
        for (seen, lines) in self.tables.iter().zip(lines) {
            for (column, line) in seen.table.columns.iter().zip(lines) {
                let name = seen.table.name.column(&column.name).folded().to_string();
                let decision = if line.paths.is_empty() {
                    line.decision.clone()
                } else {
                    String::new()
                };
                decisions.insert(name, decision);
            }
        }
        let end = |decision: &String| {
            let mut at = decision;
            for _ in 0..decisions.len() {
                let next = at.strip_prefix("follow ");
                match next.and_then(|next| decisions.get(next)) {
                    Some(next) => at = next,
                    None => break,
                }
            }
            at.clone()
        };
        decisions
            .iter()
            .map(|(name, decision)| (name.clone(), end(decision)))
            .collect()
    }

    /// Writes how the server compares the texts that are masked.
    fn write_collations(&self, decisions: &HashMap<String, String>, out: &mut String) {
        let mut texts = BTreeMap::new();
        for seen in self.tables {
            if is_system(seen.table.name.database.as_deref()) {
                continue;
            }
            for column in &seen.table.columns {
                let name = seen.table.name.column(&column.name).folded().to_string();
                let is_kept = decisions
                    .get(&name)
                    .is_some_and(|one| one.starts_with("keep"));
                if matches!(column.shape, Shape::Text(_)) && !column.is_computed && !is_kept {
                    let compared = Compared {
                        by: column.compares_by.clone(),
                        is_unique: seen.table.has_unique(&column.name),
                    };
                    texts.insert(name, compared);
                }
            }
        }
        if texts.is_empty() {
            return;
        }
        _ = writeln!(
            out,
            "\n# How the server compares each text. Columns that follow each other share one rule.\n[collations]"
        );
        for (name, compared) in texts {
            let compared = toml_text(&compared.to_string());
            _ = writeln!(out, "{} = {compared}", toml_text(&name));
        }
    }

    fn write(
        &self,
        lines: &[Vec<Line>],
        code: &[Part],
        server: &BTreeMap<Server, usize>,
    ) -> Survey {
        let mut survey = Survey {
            toml: String::new(),
            columns: 0,
            undecided: 0,
            loose: vec![],
            alone: vec![],
        };
        let out = &mut survey.toml;
        _ = writeln!(
            out,
            "version = {VERSION}\n\n[settings]\ncomments = \"drop\"\ndefiners = \"drop\""
        );
        let about: Vec<&str> = server.keys().map(|kind| describe(*kind)).collect();
        let about = if about.is_empty() {
            String::new()
        } else {
            format!(" # {}", about.join(", "))
        };
        _ = writeln!(out, "server = \"drop\"{about}");
        if !code.is_empty() {
            _ = writeln!(out, "\n[code]");
        }
        for (title, decision, reason) in code {
            let decision = if left_out(title, decision, self.undecided) {
                "drop"
            } else {
                survey.undecided += usize::from(*decision == DECIDE);
                decision
            };
            _ = writeln!(out, "{} = \"{decision}\" # {reason}", toml_text(title));
        }
        for (seen, lines) in self.tables.iter().zip(lines) {
            let name = &seen.table.name;
            let key = toml_key(&name.to_string());
            _ = writeln!(out, "\n[tables.{key}]");
            if is_system(name.database.as_deref()) {
                _ = writeln!(out, "{} = \"drop\" # the server itself", toml_text(ROWS));
                continue;
            }
            survey.columns += lines.len();
            for (line, column) in lines.iter().zip(&seen.table.columns) {
                if line.is_loose {
                    let name = name.column(&column.name).to_string();
                    survey.loose.push(plain(&name));
                }
            }
            let mut plain_lines: Vec<(&Line, &Column)> = lines
                .iter()
                .zip(&seen.table.columns)
                .filter(|(line, _)| line.paths.is_empty())
                .collect();
            plain_lines.sort_by_key(|(line, column)| {
                if line.decision == DECIDE {
                    (0, column.shape.rank())
                } else {
                    (1, 0)
                }
            });
            for (line, column) in plain_lines {
                let is_number = matches!(line.decision.as_str(), "number" | "number or same");
                if is_number && matches!(column.shape, Shape::Integer { .. }) {
                    survey
                        .alone
                        .push(plain(&name.column(&column.name).to_string()));
                }
                survey.undecided += usize::from(line.decision == DECIDE);
                _ = writeln!(
                    out,
                    "{} = {} # {}, {}",
                    line.key,
                    toml_text(&line.decision),
                    line.kind,
                    line.reason
                );
            }
            for line in lines.iter().filter(|line| !line.paths.is_empty()) {
                _ = writeln!(
                    out,
                    "\n[tables.{key}.{}] # {}, {}",
                    line.key, line.kind, line.reason
                );
                for (path, decision, reason) in &line.paths {
                    survey.undecided += usize::from(decision == DECIDE);
                    _ = writeln!(out, "{} = \"{decision}\" # {reason}", toml_text(path));
                }
            }
        }
        survey
    }

    fn column(&self, seen: &Seen, place: usize) -> Line {
        let column = &seen.table.columns[place];
        let facts = &seen.facts[place];
        let mut line = Line {
            kind: plain(&column.kind),
            is_loose: false,
            key: toml_key(&column.name),
            decision: DECIDE.to_owned(),
            reason: String::new(),
            paths: vec![],
        };
        let name = seen.table.name.column(&column.name).folded();
        if column.is_computed {
            "computed".clone_into(&mut line.decision);
            "filled in by the server".clone_into(&mut line.reason);
            return line;
        }
        if let Some(root) = self.roots.get(&name) {
            line.decision = format!("follow {root}");
            "foreign key".clone_into(&mut line.reason);
            return line;
        }
        if column.is_counter {
            "keep".clone_into(&mut line.decision);
            "a counter of the server".clone_into(&mut line.reason);
            return line;
        }
        let found = facts.kind();
        line.reason = match found {
            _ if facts.filled == 0 => "no values".to_owned(),
            Some((kind, count)) => {
                format!(
                    "looks like {} ({count} of {})",
                    kind.description(),
                    facts.filled
                )
            }
            None => format!("{} values", facts.filled),
        };
        if facts.is_all_json() && !facts.has_wild_paths && !facts.paths.is_empty() {
            line.paths = self.paths(facts);
            return line;
        }
        if facts.has_wild_paths {
            line.reason += ", with keys that are no names";
        }
        let is_followed = self.roots.values().any(|root| *root == name);
        let is_unique = is_followed || seen.table.has_unique(&column.name);
        let is_cramped = is_unique
            && (facts.foreign > 0 || column.collation.has_gaps())
            && matches!(column.shape, Shape::Text(room) if room < SHORTEST_TAG as u64);
        let fits = |mask: Mask| {
            !(mask == Mask::Code && is_cramped) && fits(mask, &seen.table, column, is_followed)
        };
        let safe = [
            fitting(&column.shape, is_followed),
            fitting(&column.shape, true),
            Mask::Text,
            Mask::Null,
        ]
        .into_iter()
        .find(|mask| fits(*mask));
        let proposal = proposed(&column.name, &column.shape, found.map(|(kind, _)| kind));
        if let Some(mask) = proposal
            && let Some(mask) = Some(mask).filter(|mask| fits(*mask)).or(safe)
        {
            line.decide(few_values(mask, facts, &fits));
            line.warn_of_limit(column, facts, is_unique);
            return line;
        }
        let hint = self.relation(seen, column, facts);
        if let Some(target) = &hint {
            _ = write!(
                line.reason,
                ", perhaps follow {}",
                plain(&target.to_string())
            );
        } else if facts.filled > 0 && self.is_reference(seen, place) {
            line.reason += ", if it refers to a row then follow table.column";
            line.is_loose = true;
        }
        if facts.filled == 0 || self.undecided == Undecided::Mask {
            if let Some(target) = hint {
                line.decision = format!("follow {target}");
            } else if let Some(mask) = safe {
                line.decide(few_values(mask, facts, &fits));
            }
        } else if hint.is_none()
            && !line.is_loose
            && !seen.table.is_in_reference(&column.name)
            && self.is_clear(seen, place)
            && let Some(mask) = safe
        {
            line.decide(few_values(mask, facts, &fits));
        } else if facts.is_flag() {
            line.reason += ", only 0 and 1";
        } else if facts.is_few() {
            line.reason += ", only a few different ones";
        }
        line.warn_of_limit(column, facts, is_unique);
        line
    }

    /// Whether a whole number can refer to a row: by its name, or because
    /// all its values are in a key of another column.
    fn is_reference(&self, seen: &Seen, place: usize) -> bool {
        let column = &seen.table.columns[place];
        if self
            .names
            .is_reference(&seen.table.name, &column.name, &column.shape)
        {
            return true;
        }
        if !matches!(column.shape, Shape::Integer { is_flag: false, .. }) {
            return false;
        }
        let numbers = &seen.facts[place].numbers_seen;
        self.tables.iter().any(|other| {
            other.table.columns.iter().enumerate().any(|(at, key)| {
                let is_itself = other.table.name == seen.table.name && at == place;
                let is_key = key.is_counter || other.table.has_unique(&key.name);
                !is_itself && is_key && numbers.is_within(&other.facts[at].numbers_seen)
            })
        })
    }

    /// Whether a column is clearly a price, a quantity, a flag or a date, and
    /// can be masked without asking.
    fn is_clear(&self, seen: &Seen, place: usize) -> bool {
        let column = &seen.table.columns[place];
        match column.shape {
            Shape::Integer { is_flag: false, .. } => {
                is_quantity(&column.name) && !self.is_reference(seen, place)
            }
            _ => column.shape.rank() > 0,
        }
    }

    fn paths(&self, facts: &Facts) -> Vec<(String, String, String)> {
        let propose = |(path, facts): (&String, &Facts)| {
            let key = path.rsplit('.').next().unwrap_or(path);
            let key = key.trim_end_matches("[*]");
            let found = facts.kind();
            let mask = proposed(key, &Shape::Text(u64::MAX), found.map(|(kind, _)| kind));
            let decision = match mask {
                Some(mask) => mask.word(),
                None if self.undecided == Undecided::Mask || facts.filled == 0 => {
                    if facts.is_all_numbers() && facts.is_few() {
                        Mask::NumberOrSame.word()
                    } else if facts.is_all_numbers() && facts.filled > 0 {
                        "number"
                    } else {
                        "text"
                    }
                }
                None => DECIDE,
            };
            let reason = found.map_or(format!("{} values", facts.filled), |(kind, count)| {
                format!(
                    "looks like {} ({count} of {})",
                    kind.description(),
                    facts.filled
                )
            });
            (path.clone(), decision.to_owned(), reason)
        };
        facts.paths.iter().map(propose).collect()
    }

    /// A column that this one seems to refer to: by its name, and because all
    /// numbers in it can be found there.
    fn relation(&self, seen: &Seen, column: &Column, facts: &Facts) -> Option<ColumnName> {
        let Shape::Integer { .. } = column.shape else {
            return None;
        };
        let name = column.name.to_lowercase();
        let stem = name
            .strip_suffix("_id")
            .or_else(|| name.strip_suffix("id"))
            .or_else(|| name.strip_prefix("id_"))
            .filter(|stem| !stem.is_empty())?;
        // A column without values can only be told by its name.
        let (least, most) = match facts.span {
            Some(span) => span,
            None if facts.filled == 0 => (0, i64::MIN),
            None => return None,
        };
        self.tables
            .iter()
            .filter_map(|other| {
                let table = other.table.name.table.to_lowercase();
                let is_exact = [
                    stem.to_owned(),
                    format!("{stem}s"),
                    format!("{stem}es"),
                    format!("{}ies", stem.trim_end_matches('y')),
                ]
                .contains(&table);
                let is_named = [
                    stem.to_owned(),
                    format!("{stem}s"),
                    format!("{stem}es"),
                    format!("{}ies", stem.trim_end_matches('y')),
                ]
                .iter()
                .any(|plural| {
                    table
                        .strip_suffix(plural.as_str())
                        .is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('_'))
                });
                let place = other
                    .table
                    .columns
                    .iter()
                    .position(|column| column.is_counter)?;
                let target = other.table.name.column(&other.table.columns[place].name);
                let is_within = other.facts[place]
                    .span
                    .map_or(facts.filled == 0, |(_, highest)| {
                        least >= 0 && most <= highest
                    });
                let is_itself = other.table.name == seen.table.name
                    && other.table.columns[place].name == column.name;
                let is_same_database = other.table.name.database == seen.table.name.database;
                (is_named && is_within && is_same_database && !is_itself)
                    .then_some((!is_exact, target))
            })
            .min_by_key(|(is_suffix, _)| *is_suffix)
            .map(|(_, target)| target)
    }
}

impl Line {
    /// Says that `apply` will stop at this column, because it cannot compare
    /// so many values.
    fn warn_of_limit(&mut self, column: &Column, facts: &Facts, is_unique: bool) {
        let room = match column.shape {
            Shape::Text(room) => room,
            _ => u64::MAX,
        };
        let is_short = room < TAG_LENGTH as u64;
        let many = match self.decision.as_str() {
            "email" => column.collation.counts_case() && facts.far_capitals > MOST_SEEN as u64,
            "code" => is_short && facts.foreign > MOST_SEEN as u64,
            _ => false,
        };
        if is_unique && many {
            let advice = if !is_short {
                "use text"
            } else if column.is_nullable {
                "use null"
            } else {
                "keep it, if it holds nothing about people"
            };
            _ = write!(
                self.reason,
                ", apply stops here: more than {MOST_SEEN} values could clash and cannot all be compared, {advice}"
            );
        }
    }

    fn decide(&mut self, mask: Mask) {
        mask.word().clone_into(&mut self.decision);
        self.reason += match mask {
            Mask::NumberOrSame | Mask::CodeOrSame => {
                ", only a few different ones, so one can stay the same by chance"
            }
            Mask::Random => ", by chance for each row",
            _ => "",
        };
    }
}

/// Another mask for a column with a few different values: who knows them all
/// could tell what a value was from the fact that it is another one now.
fn few_values(mask: Mask, facts: &Facts, fits: &impl Fn(Mask) -> bool) -> Mask {
    let other = match mask {
        Mask::Number if facts.is_flag() && fits(Mask::Random) => Mask::Random,
        Mask::Number if facts.is_few() => Mask::NumberOrSame,
        Mask::Code if facts.is_few() => Mask::CodeOrSame,
        _ => return mask,
    };
    if fits(other) { other } else { mask }
}

fn fits(mask: Mask, table: &Table, column: &Column, is_followed: bool) -> bool {
    let is_unique = table.has_unique(&column.name);
    let masker = Masker::new(
        mask,
        column.shape.clone(),
        Key::derived_from(b"only the length counts").scope(""),
        column.collation,
        Use {
            is_distinct: is_unique || is_followed,
            is_linked: is_followed,
        },
    );
    check_mask(mask, table, column, is_unique, is_followed).is_ok() && masker.too_short().is_none()
}

/// The mask that the values or the name of a column ask for.
fn proposed(name: &str, shape: &Shape, kind: Option<Kind>) -> Option<Mask> {
    let is_text = matches!(shape, Shape::Text(_) | Shape::Binary(_));
    match kind {
        Some(Kind::Email) if is_text => return Some(Mask::Email),
        Some(Kind::Account) if is_text => return Some(Mask::Iban),
        Some(Kind::Address) if is_text => return Some(Mask::Ip),
        Some(Kind::NationalNumber | Kind::Card) if is_text => return Some(Mask::Code),
        Some(Kind::NationalNumber | Kind::Card) if matches!(shape, Shape::Integer { .. }) => {
            return Some(Mask::Number);
        }
        Some(Kind::Json | Kind::Php) => return None,
        _ => {}
    }
    let words = words_of(name);
    let has = |wanted: &[&str]| words.iter().any(|word| wanted.contains(&word.as_str()));
    if matches!(shape, Shape::Date | Shape::DateTime) && has(&["birth", "born", "dob", "geboren"]) {
        return Some(Mask::Date);
    }
    if !is_text {
        return None;
    }
    if has(&[
        "password",
        "passwd",
        "pass",
        "wachtwoord",
        "secret",
        "token",
        "hash",
        "salt",
        "apikey",
    ]) {
        return Some(Mask::Code);
    }
    if has(&["postal", "postcode", "zip", "zipcode"]) {
        return Some(Mask::Code);
    }
    if has(&["username", "login", "nickname"]) {
        return Some(Mask::Text);
    }
    if has(&["email", "mail"]) {
        return Some(Mask::Email);
    }
    if has(&[
        "phone",
        "mobile",
        "telephone",
        "fax",
        "telefoon",
        "mobiel",
        "tel",
    ]) {
        return Some(Mask::Phone);
    }
    if has(&["firstname", "forename", "voornaam"]) || (has(&["first", "given"]) && has(&["name"])) {
        return Some(Mask::FirstName);
    }
    if has(&["lastname", "surname", "achternaam"]) || (has(&["last", "family"]) && has(&["name"])) {
        return Some(Mask::LastName);
    }
    if has(&["fullname", "naam", "klantnaam"])
        || (has(&["full", "contact", "customer", "client", "klant"]) && has(&["name"]))
        || is_name_of_person(&words)
    {
        return Some(Mask::Name);
    }
    if kind == Some(Kind::Phone) {
        return Some(Mask::Phone);
    }
    if kind == Some(Kind::Sentence) {
        return Some(Mask::Text);
    }
    let is_address = has(&[
        "street", "address", "city", "town", "straat", "adres", "plaats", "company",
    ]);
    is_address.then_some(Mask::Text)
}

/// A column named for the person it holds, in plural too: `customers_name`,
/// `billing_name`, `cc_owner`.
fn is_name_of_person(words: &[String]) -> bool {
    const WHO: &[&str] = &[
        "customer", "client", "contact", "billing", "delivery", "shipping", "buyer", "klant",
        "factuur", "bezorg", "verzend",
    ];
    const ALONE: &[&str] = &["owner", "recipient", "eigenaar", "ontvanger", "besteller"];
    const NAME: &[&str] = &["name", "naam", "namen"];
    let single = |word: &String| word.strip_suffix('s').unwrap_or(word).to_owned();
    let words: Vec<String> = words.iter().map(single).collect();
    let in_list = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
    let has_name = in_list(NAME);
    in_list(ALONE) || (in_list(WHO) && has_name)
}
