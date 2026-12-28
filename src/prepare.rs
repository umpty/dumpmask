//! Turns the definition of a table and the plan for it into what happens to
//! each value.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

use crate::apply::{Action, Applier, Ready, ReadyColumn};
use crate::decision::{Decision, Mask, fitting};
use crate::detect::Finding;
use crate::error::Result;
use crate::evidence::Evidence;
use crate::json::{self, Leaf};
use crate::mask::{Masker, Use, renamed_member};
use crate::name::{ColumnName, TableName, plain};
use crate::plan::{Choice, ColumnPlan, Compared, Extent, Rule, toml_text};
use crate::settings::Content;
use crate::shape::Shape;
use crate::statement::{Edits, Statement};
use crate::table::{Code, CodeKind, Column, Table};
use crate::value::Value;
use crate::words;

/// What was asked, or why it cannot be.
type Outcome<T> = std::result::Result<T, String>;

impl<W: Write> Applier<'_, W> {
    /// Reads the definition of a table and prepares its columns.
    pub(crate) fn define(&mut self, statement: &Statement, table: &Table) -> Result<Edits> {
        let mut edits = Edits::new();
        let mut problems = vec![];
        if !self.plan.keeps_comments {
            self.report.comments += table.comments.len();
            edits.extend(table.comments.iter().map(|range| (range.clone(), vec![])));
            self.inner_comments(statement, &mut edits);
        }
        for code in &table.code {
            match self.table_code(statement, table, code) {
                Ok(true) => {}
                Ok(false) => edits.push((code.range.clone(), vec![])),
                Err(problem) => problems.push(problem),
            }
        }
        let has_rows = self.plan.extent(&table.name) == Extent::Everything;
        if !has_rows {
            self.report.emptied.push(plain(&table.name.to_string()));
        }
        let mut columns = Vec::with_capacity(table.columns.len());
        for column in &table.columns {
            match self.prepare(table, column, has_rows, &mut edits) {
                Ok(action) => columns.push(ReadyColumn {
                    name: column.name.clone(),
                    shape: column.shape.clone(),
                    action,
                    is_counter: column.is_counter,
                    evidence: Evidence::default(),
                    inside: BTreeSet::new(),
                }),
                Err(problem) => {
                    let name = table.name.column(&column.name).to_string();
                    problems.push(format!("{} {problem}", plain(&name)));
                }
            }
        }
        if has_rows {
            self.check_references(table, &mut problems);
        }
        if !problems.is_empty() {
            return Err(statement.error(problems.join("\n")));
        }
        for column in &mut columns {
            if let Action::Computed = column.action {
                let is_copied = table.columns.iter().all(|other| {
                    other.is_computed
                        || matches!(
                            self.whole(&table.name, &other.name),
                            Some(Decision::Keep(_))
                        )
                });
                if is_copied {
                    column.action = Action::Keep;
                }
            }
        }
        let ready = Ready {
            name: table.name.clone(),
            columns,
            has_rows,
        };
        if self.tables.insert(table.name.clone(), ready).is_some() {
            return Err(statement.error(format!(
                "{} is defined a second time",
                plain(&table.name.to_string())
            )));
        }
        Ok(edits)
    }

    /// Decides on a part of a definition. Returns whether it stays.
    fn table_code(&mut self, statement: &Statement, table: &Table, code: &Code) -> Outcome<bool> {
        let accepted = match self.plan.code.get(&code.title) {
            Some(Choice::Drop) if code.can_drop => {
                self.report.dropped_code.push(plain(&code.title));
                self.note_mark(&code.title, |_| true);
                return Ok(false);
            }
            Some(Choice::Drop) => {
                return Err(format!("{} cannot be left out", plain(&code.title)));
            }
            Some(Choice::Keep(accepted)) => accepted.as_slice(),
            _ if code.content == Content::Nothing && code.kind == CodeKind::Other => {
                return Ok(true);
            }
            _ => {
                return Err(format!(
                    "the plan has no decision for {}",
                    plain(&code.title)
                ));
            }
        };
        let needs_real_values = matches!(
            code.kind,
            CodeKind::Check | CodeKind::Partitions | CodeKind::UniqueExpression
        );
        if needs_real_values && self.plan.extent(&table.name) == Extent::Everything {
            let is_masked =
                |name: &&String| !matches!(self.whole(&table.name, name), Some(Decision::Keep(_)));
            let masked: Vec<&str> = code
                .columns
                .iter()
                .filter(is_masked)
                .map(String::as_str)
                .collect();
            if !masked.is_empty() {
                return Err(format!(
                    "{} fits the real values only, so drop it, or also keep {}",
                    plain(&code.title),
                    plain(&masked.join(", "))
                ));
            }
        }
        self.keep_code(statement, &code.title, &code.range, code.content, accepted)?;
        Ok(true)
    }

    fn whole(&self, table: &TableName, column: &str) -> Option<&Decision> {
        match self.plan.root(&table.column(column)).ok()?.1 {
            ColumnPlan::Whole(decision) => Some(decision),
            ColumnPlan::Paths(_) => None,
        }
    }

    /// Remembers a mark in the plan for something that is not copied.
    fn note_mark(&mut self, title: &str, is_hash: impl Fn(&str) -> bool) {
        if self.plan.seen.get(title).is_some_and(|seen| is_hash(seen)) {
            self.report.stale.push(plain(title));
        }
    }

    /// Prepares one column and changes its definition. The error goes behind
    /// the name of the column.
    fn prepare(
        &mut self,
        table: &Table,
        column: &Column,
        has_rows: bool,
        edits: &mut Edits,
    ) -> Outcome<Action> {
        let name = table.name.column(&column.name).folded();
        let (root, decision) = self.decide(&name, column, has_rows)?;
        let decision = match decision {
            ColumnPlan::Paths(paths) => return self.by_path(&name, table, column, paths, edits),
            ColumnPlan::Whole(decision) => decision,
        };
        if column.is_computed != (decision == Decision::Computed) {
            return Err(if column.is_computed {
                "is filled in by the server: write \"computed\"".to_owned()
            } else {
                "is not filled in by the server, so \"computed\" does not fit".to_owned()
            });
        }
        match decision {
            Decision::Computed => Ok(Action::Computed),
            Decision::Keep(accepted) => {
                self.check_seen(
                    &name.to_string(),
                    &self.plan.salt.column(&name.to_string(), column),
                )?;
                self.look_at_definition(&name, column, &accepted);
                Ok(Action::Keep)
            }
            Decision::Mask(mask) => self.masked(mask, &root, table, column, has_rows, edits),
            Decision::Follow(_) | Decision::Undecided => Err("has no decision".to_owned()),
        }
    }

    /// Finds the decision for a column, and the column that it comes from.
    fn decide(
        &self,
        name: &ColumnName,
        column: &Column,
        has_rows: bool,
    ) -> Outcome<(ColumnName, ColumnPlan)> {
        let table = self.plan.tables.get(&name.table);
        let own = table.and_then(|table| table.columns.get(&name.column));
        if has_rows {
            own.ok_or("is not in the plan")?;
            let (root, decision) = self.plan.root(name)?;
            return Ok((root, decision.clone()));
        }
        // Without rows only the definition can hold a real value.
        let decision = match own {
            Some(ColumnPlan::Whole(keep @ Decision::Keep(_))) => keep.clone(),
            _ if column.is_computed => Decision::Computed,
            _ => Decision::Mask(fitting(&column.shape, false)),
        };
        Ok((name.clone(), ColumnPlan::Whole(decision)))
    }

    fn by_path(
        &mut self,
        name: &ColumnName,
        table: &Table,
        column: &Column,
        paths: BTreeMap<String, Decision>,
        edits: &mut Edits,
    ) -> Outcome<Action> {
        if !matches!(
            column.shape,
            Shape::Json | Shape::Text(_) | Shape::Binary(_)
        ) {
            return Err("holds no JSON".to_owned());
        }
        let mut leaves = BTreeMap::new();
        for (path, decision) in paths {
            let shown = format!("{name} at {path}");
            let title = format!("{} at {path}", name.column);
            let leaf = match decision {
                Decision::Mask(mask) => {
                    let scope = self.key.scope(&scope_name(mask, &shown));
                    Leaf::Mask(Box::new(json::leaf_masker(mask, scope)))
                }
                Decision::Keep(accepted) => {
                    self.report
                        .chosen
                        .entry(name.table.clone())
                        .or_default()
                        .push((0, plain(&title)));
                    Leaf::Keep(accepted)
                }
                _ => continue,
            };
            leaves.insert(path, leaf);
        }
        if let Some((range, value)) = &column.default
            && !value.bytes().is_empty()
        {
            let masked = json::mask_paths(value.bytes(), &mut leaves, &mut BTreeSet::new())?;
            edits.push((
                range.clone(),
                written(&Value::Text(masked), table.backslash),
            ));
        }
        self.name_keys(name);
        Ok(Action::Paths(leaves))
    }

    fn name_keys(&mut self, name: &ColumnName) {
        let columns = self.report.keys.entry(name.table.clone()).or_default();
        columns.push(plain(&name.column));
    }

    /// Checks that something that is copied is what the plan was made for.
    pub(crate) fn check_seen(&mut self, title: &str, now: &str) -> Outcome<()> {
        match self.plan.seen.get(title) {
            Some(seen) if seen.split(", ").any(|seen| seen == now) => Ok(()),
            Some(seen) => Err(format!(
                "{} is not what the plan was made for: it was {}, and is {now}. Look at it, and when keep is still right write {} = {} under [seen]",
                plain(title),
                plain(seen),
                toml_text(title),
                toml_text(now)
            )),
            None => {
                self.report.unseen.push(plain(title));
                Ok(())
            }
        }
    }

    /// Looks at the default and the list of a column whose definition stays.
    fn look_at_definition(&mut self, name: &ColumnName, column: &Column, accepted: &[Finding]) {
        let mut evidence = Evidence::default();
        if let Some((_, value)) = &column.default {
            evidence.add(value, &column.shape);
        }
        if let Shape::Enum(members) | Shape::Set(members) = &column.shape {
            for member in members {
                evidence.add_text(member);
            }
        }
        self.report.look_at(&name.to_string(), &evidence, accepted);
    }

    fn masked(
        &mut self,
        mask: Mask,
        root: &ColumnName,
        table: &Table,
        column: &Column,
        has_rows: bool,
        edits: &mut Edits,
    ) -> Outcome<Action> {
        let is_unique = table.has_unique(&column.name);
        let is_followed = self.plan.followed.contains(root);
        let scope = self.key.scope(&scope_name(mask, &root.to_string()));
        let name = table.name.column(&column.name).folded();
        let rule = self.rule_for(&name, root, column, is_unique, is_followed)?;
        // Only a unique key needs invented texts to differ. The parent of a
        // foreign key has one, and other masks exchange letters one by one.
        let is_text = matches!(column.shape, Shape::Text(_)) && mask.is_shared();
        let mut masker = Masker::new(
            mask,
            column.shape.clone(),
            scope,
            rule.collation,
            Use {
                is_distinct: is_unique || (is_followed && (rule.is_unique || !is_text)),
                is_linked: is_followed,
            },
        );
        if has_rows {
            check_mask(mask, table, column, is_unique, is_followed)?;
            if let Some(problem) = masker.too_short() {
                return Err(problem.to_owned());
            }
        }
        if let Some((range, value)) = &column.default {
            let invented = masker
                .apply_default(value)
                .map_err(|problem| format!("has a default that {problem}"))?;
            if invented != *value {
                edits.push((range.clone(), written(&invented, table.backslash)));
            }
        }
        if let (Some(range), Shape::Enum(members) | Shape::Set(members)) =
            (&column.members, &column.shape)
        {
            if mask == Mask::Text {
                let names: Vec<String> = (0..members.len())
                    .map(|place| format!("'{}'", renamed_member(place)))
                    .collect();
                edits.push((range.clone(), names.join(",").into_bytes()));
            } else {
                let seen = self.plan.salt.column(&name.to_string(), column);
                self.check_seen(&name.to_string(), &seen)?;
                self.report
                    .chosen
                    .entry(name.table.clone())
                    .or_default()
                    .push((0, format!("the list of {}", plain(&name.column))));
                self.look_at_definition(&name, column, &[]);
            }
        }
        if column.members.is_none() || mask == Mask::Text {
            self.note_mark(&name.to_string(), |seen| seen.contains(' '));
        }
        if has_rows && mask == Mask::Text && column.shape == Shape::Json {
            self.name_keys(&table.name.column(&column.name).folded());
        }
        Ok(Action::Mask(Box::new(masker)))
    }

    /// How a column compares, or the group that it follows.
    fn rule_for(
        &mut self,
        name: &ColumnName,
        root: &ColumnName,
        column: &Column,
        is_unique: bool,
        is_followed: bool,
    ) -> Outcome<Rule> {
        let own = Rule {
            collation: column.collation,
            is_unique: is_unique || is_followed,
        };
        if !is_followed || !matches!(column.shape, Shape::Text(_)) {
            return Ok(own);
        }
        let now = Compared {
            by: column.compares_by.clone(),
            is_unique,
        };
        if let Some(rule) = self.plan.rules.get(root) {
            if self.plan.collations.get(&name.to_string()) == Some(&now) {
                return Ok(*rule);
            }
            return Err(format!(
                "follows others, and does not compare as it did when the plan was made: make the plan again, or write {} = {} under [collations]",
                toml_text(&name.to_string()),
                toml_text(&now.to_string())
            ));
        }
        // Without the help of the plan all have to compare in the same way.
        let first = self.first_rules.entry(root.clone()).or_insert(own);
        if first.collation == own.collation {
            Ok(own)
        } else {
            Err(format!(
                "follows a column that compares in another way, and the plan does not say how: make the plan again, or write {} = {} and one line for each of the others under [collations]",
                toml_text(&name.to_string()),
                toml_text(&now.to_string())
            ))
        }
    }

    /// Checks that a reference holds after both sides are masked.
    fn check_references(&mut self, table: &Table, problems: &mut Vec<String>) {
        for reference in &table.references {
            let Some(target_table) = self.plan.known(&reference.table) else {
                let (from, to) = (table.name.to_string(), reference.table.to_string());
                self.report.doubts.push(format!(
                    "{} refers to {}, which is not in the dump",
                    plain(&from),
                    plain(&to)
                ));
                continue;
            };
            let has_rows = self.plan.extent(target_table) == Extent::Everything;
            for (column, target) in reference.columns.iter().zip(&reference.targets) {
                let child = table.name.column(column).folded();
                let parent = target_table.column(target).folded();
                let Ok(own) = self.plan.root(&child) else {
                    continue;
                };
                let is_kept =
                    |plan: &ColumnPlan| matches!(plan, ColumnPlan::Whole(Decision::Keep(_)));
                let is_null = *own.1 == ColumnPlan::Whole(Decision::Mask(Mask::Null));
                let holds = self
                    .plan
                    .root(&parent)
                    .is_ok_and(|other| own.0 == other.0 || (is_kept(own.1) && is_kept(other.1)));
                if is_null || (holds && has_rows) {
                    continue;
                }
                let (child, parent) = (plain(&child.to_string()), plain(&parent.to_string()));
                problems.push(if has_rows {
                    format!("{child} refers to {parent}: write \"follow {parent}\"")
                } else {
                    format!("{child} refers to {parent}, whose rows are left out: write \"null\"")
                });
            }
        }
    }
}

/// Says why a mask does not fit a column.
pub(crate) fn check_mask(
    mask: Mask,
    table: &Table,
    column: &Column,
    is_unique: bool,
    is_followed: bool,
) -> Outcome<()> {
    let word = mask.word();
    if let Some(instead) = mask.misfit(&column.shape) {
        return Err(format!("cannot be {word}: its type takes {instead}"));
    }
    if mask == Mask::Null && !column.is_nullable {
        return Err("cannot be null: it is defined as NOT NULL".to_owned());
    }
    if is_followed && mask == Mask::Random {
        return Err(format!("cannot be {word}: another column follows it"));
    }
    if !is_unique {
        return Ok(());
    }
    if !mask.is_distinct() {
        return Err(format!(
            "cannot be {word}: it is part of a unique key, and two rows could get the same value"
        ));
    }
    let room = match column.shape {
        Shape::Text(room) | Shape::Binary(room) => room,
        _ => u64::MAX,
    };
    let lengths = table
        .keys
        .iter()
        .filter(|key| key.is_unique)
        .flat_map(|key| &key.columns)
        .filter(|(name, _)| name.eq_ignore_ascii_case(&column.name))
        .filter_map(|(_, length)| *length);
    // Text and mail addresses start with what makes them differ.
    let is_enough = |length: u64| {
        length >= room
            || (matches!(mask, Mask::Text | Mask::Email) && length >= words::TAG_LENGTH as u64)
    };
    if mask != Mask::Null && !lengths.min().is_none_or(is_enough) {
        return Err(format!(
            "cannot be {word}: only its first characters are in a unique key, use null{}",
            if room >= words::TAG_LENGTH as u64 {
                " or text"
            } else {
                ""
            }
        ));
    }
    Ok(())
}

/// Names the randomness of a column. Columns with the same name turn equal
/// values into equal ones.
fn scope_name(mask: Mask, column: &str) -> String {
    if mask.is_shared() {
        mask.word().to_owned()
    } else {
        format!("{} {column}", mask.word())
    }
}

fn written(value: &Value, backslash: bool) -> Vec<u8> {
    let mut out = vec![];
    value.write(backslash, &mut out);
    out
}
