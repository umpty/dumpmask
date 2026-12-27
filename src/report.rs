//! What a run says about its result. It names all that was copied.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display, Formatter};

use crate::apply::describe;
use crate::detect::Finding;
use crate::evidence::Evidence;
use crate::name::{TableName, plain};
use crate::script::Server;

#[derive(Debug, Default)]
pub(crate) struct Report {
    pub(crate) rows: u64,
    pub(crate) tables: usize,
    pub(crate) comments: usize,
    pub(crate) definers: usize,
    pub(crate) server: BTreeMap<Server, usize>,
    pub(crate) keeps_server: bool,
    pub(crate) kept: Vec<String>,
    pub(crate) emptied: Vec<String>,
    pub(crate) dropped_tables: BTreeSet<TableName>,
    pub(crate) dropped_code: Vec<String>,
    /// Tables of the plan that the dump does not have.
    pub(crate) absent: Vec<String>,
    /// What the reader should know besides.
    pub(crate) notes: Vec<String>,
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

    pub(crate) fn look_at(&mut self, name: &str, evidence: &Evidence, accepted: &[Finding]) {
        for (finding, count) in evidence.conclusive() {
            if !accepted.contains(&finding) {
                self.problems.push(format!(
                    "{} is kept and holds {} ({count} times): mask it, or write \"keep {}\"",
                    plain(name),
                    finding.description(),
                    finding.word()
                ));
            }
        }
    }
}

fn counted(count: usize, one: &str, more: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { more })
}

impl Display for Report {
    fn fmt(&self, out: &mut Formatter) -> fmt::Result {
        writeln!(
            out,
            "{} in {}",
            counted(
                usize::try_from(self.rows).unwrap_or(usize::MAX),
                "row",
                "rows"
            ),
            counted(self.tables, "table", "tables"),
        )?;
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
        let mut kept = self.kept.clone();
        if self.keeps_server {
            kept.push("statements about the server".to_owned());
        }
        for (title, names) in [
            ("copied as it is", &kept),
            ("left out", &left_out),
            ("in the plan and not in the dump", &self.absent),
        ] {
            if !names.is_empty() {
                writeln!(out, "{title}: {}", names.join(", "))?;
            }
        }
        for note in &self.notes {
            writeln!(out, "{note}")?;
        }
        Ok(())
    }
}
