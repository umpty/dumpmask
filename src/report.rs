//! What a run says about its result. What somebody has to look at stands
//! first.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display, Formatter};

use crate::apply::describe;
use crate::decision::Mask;
use crate::detect::Finding;
use crate::evidence::Evidence;
use crate::mask::{Masker, Spellings};
use crate::name::{TableName, plain};
use crate::script::Server;

/// Names of columns by table.
pub(crate) type ByTable = BTreeMap<TableName, Vec<String>>;

#[derive(Debug, Default)]
pub(crate) struct Report {
    pub(crate) rows: u64,
    pub(crate) tables: usize,
    pub(crate) comments: usize,
    pub(crate) definers: usize,
    pub(crate) server: BTreeMap<Server, usize>,
    /// Columns that somebody chose to copy.
    pub(crate) chosen: BTreeMap<TableName, Vec<(u8, String)>>,
    /// Counters of the server, and the columns that refer to them.
    pub(crate) counters: ByTable,
    /// What the plan does not say what it was made for.
    pub(crate) unseen: Vec<String>,
    /// Code with texts that was copied.
    pub(crate) code: Vec<String>,
    /// Views and parts of definitions without texts of more than two letters,
    /// and sequences.
    pub(crate) plain_code: Vec<String>,
    /// Columns with JSON whose keys stay.
    pub(crate) keys: ByTable,
    pub(crate) emptied: Vec<String>,
    pub(crate) dropped_tables: BTreeSet<TableName>,
    pub(crate) dropped_code: Vec<String>,
    /// What has a mark in the plan that nothing needs any more.
    pub(crate) stale: Vec<String>,
    /// Tables of the plan that the dump does not have.
    pub(crate) absent: Vec<String>,
    pub(crate) doubts: Vec<String>,
    /// Real data that may have come through.
    pub(crate) problems: Vec<String>,
}

impl Report {
    /// Whether nothing that was copied looks like data of a person.
    pub(crate) fn is_good(&self) -> bool {
        self.problems.is_empty()
    }

    pub(crate) fn problems(&self) -> &[String] {
        &self.problems
    }

    /// Says what a mask could not hide or keep together.
    pub(crate) fn doubt_masker(&mut self, name: &str, masker: &Masker) {
        let name = plain(name);
        match masker.spellings() {
            Spellings::Apart => self.doubts.push(format!(
                "{name}: some values differ only by an accent or a capital that the server ignores, and are no longer equal. A column that is joined with this one needs \"follow {name}\""
            )),
            Spellings::Unsure => self.doubts.push(format!(
                "{name}: some values may differ only by an accent, and are then no longer equal. There were too many to tell. A column that is joined with this one needs \"follow {name}\""
            )),
            Spellings::Same | Spellings::Counting(_) => {}
        }
        if masker.changes_all() && masker.few.is_few() {
            let word = masker.mask.word();
            let zero = if masker.mask == Mask::Number {
                ", and a zero stays zero"
            } else {
                ""
            };
            self.doubts.push(format!(
                "{name}: only a few different values, and none stays the same with {word}{zero}. Who knows them can tell which is which: write \"{word} or same\""
            ));
        }
    }

    pub(crate) fn look_at(&mut self, name: &str, evidence: &Evidence, accepted: &[Finding]) {
        for (finding, count) in evidence.found() {
            if accepted.contains(&finding) {
                continue;
            }
            let (name, what) = (plain(name), finding.description());
            if evidence.is_certain(finding) {
                self.problems.push(format!(
                    "{name} is kept and holds {what} ({count} times): mask it, or write \"keep {}\"",
                    finding.word()
                ));
            } else {
                self.doubts.push(format!(
                    "{name}: {count} of {} values can be {what}",
                    evidence.values
                ));
            }
        }
    }

    fn write_first(&self, out: &mut Formatter) -> fmt::Result {
        let is_quiet = self.chosen.is_empty() && self.code.is_empty() && self.keys.is_empty();
        if !is_quiet {
            writeln!(out, "LOOK AT THIS. The plan says to copy it as it is:")?;
            let mut chosen: ByTable = BTreeMap::new();
            for (table, columns) in &self.chosen {
                let mut columns = columns.clone();
                columns.sort_by_key(|(rank, _)| *rank);
                chosen.insert(
                    table.clone(),
                    columns.into_iter().map(|(_, name)| name).collect(),
                );
            }
            write_tables(out, &chosen)?;
            for title in &self.code {
                writeln!(out, "  {title}")?;
            }
            for (table, columns) in &self.keys {
                let table = plain(&table.to_string());
                writeln!(
                    out,
                    "  names of keys in JSON: {table}: {}",
                    columns.join(", ")
                )?;
            }
        }
        let is_sure = self.doubts.is_empty() && self.unseen.is_empty();
        if !is_sure {
            writeln!(out, "IN DOUBT:")?;
            for doubt in &self.doubts {
                writeln!(out, "  {doubt}")?;
            }
            if !self.unseen.is_empty() {
                let names = self.unseen.join(", ");
                writeln!(
                    out,
                    "  the plan does not say what these were, so a change goes unnoticed: {names}"
                )?;
            }
        }
        if !is_quiet || !is_sure {
            writeln!(out)?;
        }
        Ok(())
    }
}

fn write_tables(out: &mut Formatter, tables: &ByTable) -> fmt::Result {
    for (table, columns) in tables {
        writeln!(
            out,
            "  {}: {}",
            plain(&table.to_string()),
            columns.join(", ")
        )?;
    }
    Ok(())
}

fn counted(count: usize, one: &str, more: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { more })
}

impl Display for Report {
    fn fmt(&self, out: &mut Formatter) -> fmt::Result {
        self.write_first(out)?;
        writeln!(
            out,
            "Done: {} in {}",
            counted(
                usize::try_from(self.rows).unwrap_or(usize::MAX),
                "row",
                "rows"
            ),
            counted(self.tables, "table", "tables"),
        )?;
        if !self.counters.is_empty() {
            writeln!(out, "Counters and what refers to them, copied:")?;
            write_tables(out, &self.counters)?;
        }
        let mut left_out = vec![];
        if self.comments > 0 {
            left_out.push(counted(self.comments, "comment", "comments"));
        }
        if self.definers > 0 {
            left_out.push(counted(self.definers, "definer", "definers"));
        }
        for (server, count) in &self.server {
            left_out.push(format!(
                "{} about {}",
                counted(*count, "statement", "statements"),
                describe(*server)
            ));
        }
        left_out.extend(self.emptied.iter().map(|table| format!("rows of {table}")));
        left_out.extend(
            self.dropped_tables
                .iter()
                .map(|table| format!("table {}", plain(&table.to_string()))),
        );
        left_out.extend(self.dropped_code.iter().cloned());
        for (title, names) in [
            (
                "Copied, with no text of more than two letters",
                &self.plain_code,
            ),
            ("Left out", &left_out),
            ("In the plan and not in the dump", &self.absent),
            (
                "The plan has marks of what is not copied. They can confirm a guess, so remove their lines under [seen] before you share the plan",
                &self.stale,
            ),
        ] {
            if !names.is_empty() {
                writeln!(out, "{title}: {}", names.join(", "))?;
            }
        }
        Ok(())
    }
}
