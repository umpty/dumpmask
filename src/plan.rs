//! The plan: a TOML file with a decision for every column.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use toml::{Table as Toml, Value as TomlValue};

use crate::collation::{self, Collation};
use crate::decision::{Decision, Mask};
use crate::detect::Finding;
use crate::name::{ColumnName, TableName, plain};
use crate::seen::Salt;

pub(crate) const VERSION: i64 = 1;
/// The name that stands for all rows of a table.
pub(crate) const ROWS: &str = "*";
/// The name under which the salt of the marks stands.
pub(crate) const SALT: &str = "salt";
/// Stands behind the collation of a column with a unique key.
pub(crate) const UNIQUE: &str = "unique";
const DECIDE: &str = "DECIDE";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Choice {
    Keep(Vec<Finding>),
    Drop,
    Undecided,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ColumnPlan {
    Whole(Decision),
    /// Decisions for the paths inside JSON.
    Paths(BTreeMap<String, Decision>),
}

/// What stays of a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Extent {
    Everything,
    /// The definition without the rows.
    Definition,
    Nothing,
}

#[derive(Debug)]
pub(crate) struct TablePlan {
    pub(crate) extent: Extent,
    /// By name in lowercase.
    pub(crate) columns: HashMap<String, ColumnPlan>,
}

pub(crate) struct Plan {
    pub(crate) keeps_comments: bool,
    pub(crate) keeps_definers: bool,
    pub(crate) keeps_server: bool,
    pub(crate) code: BTreeMap<String, Choice>,
    pub(crate) tables: BTreeMap<TableName, TablePlan>,
    /// What the plan was made for, by name. Empty when it was written by hand.
    pub(crate) seen: HashMap<String, String>,
    pub(crate) salt: Salt,
    /// The columns that others follow.
    pub(crate) followed: HashSet<ColumnName>,
    /// How the server compares each text, by the name of the column.
    pub(crate) collations: HashMap<String, Compared>,
    /// For columns that are followed: the rule that all who follow share.
    pub(crate) rules: HashMap<ColumnName, Rule>,
}

/// How a column compares its texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Compared {
    pub(crate) by: String,
    pub(crate) is_unique: bool,
}

impl std::fmt::Display for Compared {
    fn fmt(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        out.write_str(&self.by)?;
        if self.is_unique {
            write!(out, ", {UNIQUE}")?;
        }
        Ok(())
    }
}

/// How a group of columns compares its texts.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rule {
    pub(crate) collation: Collation,
    pub(crate) is_unique: bool,
}

impl TablePlan {
    pub(crate) fn has_rows(&self) -> bool {
        self.extent == Extent::Everything
    }
}

impl Plan {
    /// The name under which the plan knows a table. Servers that ignore case
    /// write it in lowercase where another table refers to it.
    pub(crate) fn known(&self, table: &TableName) -> Option<&TableName> {
        let exact = self.tables.get_key_value(table).map(|(name, _)| name);
        exact.or_else(|| {
            let mut names = self.tables.keys();
            names.find(|name| name.is_like(table))
        })
    }

    pub(crate) fn extent(&self, table: &TableName) -> Extent {
        self.tables
            .get(table)
            .map_or(Extent::Everything, |plan| plan.extent)
    }

    /// Reads a plan. The error names every problem in it.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let toml: Toml = text
            .parse()
            .map_err(|error: toml::de::Error| format!("the plan is not valid TOML: {error}"))?;
        let mut problems = vec![];
        let mut plan = Self {
            keeps_comments: false,
            keeps_definers: false,
            keeps_server: false,
            code: BTreeMap::new(),
            tables: BTreeMap::new(),
            seen: HashMap::new(),
            salt: Salt::read(""),
            followed: HashSet::new(),
            collations: HashMap::new(),
            rules: HashMap::new(),
        };
        if toml.get("version") != Some(&TomlValue::Integer(VERSION)) {
            return Err(format!("the plan does not start with version = {VERSION}"));
        }
        for (key, value) in &toml {
            match (key.as_str(), value) {
                ("version", _) => {}
                ("settings", TomlValue::Table(settings)) => plan.settings(settings, &mut problems),
                ("code", TomlValue::Table(code)) => plan.code(code, &mut problems),
                ("seen", TomlValue::Table(seen)) => plan.read_seen(seen, &mut problems),
                ("collations", TomlValue::Table(texts)) => {
                    plan.read_collations(texts, &mut problems);
                }
                ("tables", TomlValue::Table(tables)) => plan.tables(tables, &mut problems),
                _ => problems.push(format!("the plan has an unknown part: {}", plain(key))),
            }
        }
        if problems.is_empty() {
            plan.resolve(&mut problems);
        }
        if problems.is_empty() {
            plan.make_rules();
            return Ok(plan);
        }
        Err(problems.join("\n"))
    }

    fn settings(&mut self, settings: &Toml, problems: &mut Vec<String>) {
        for (key, value) in settings {
            let keeps = match value.as_str() {
                Some("keep") => true,
                Some("drop") => false,
                _ => {
                    problems.push(format!("{}: write \"keep\" or \"drop\"", plain(key)));
                    continue;
                }
            };
            match key.as_str() {
                "comments" => self.keeps_comments = keeps,
                "definers" => self.keeps_definers = keeps,
                "server" => self.keeps_server = keeps,
                _ => problems.push(format!("the plan has an unknown setting: {}", plain(key))),
            }
        }
    }

    fn read_seen(&mut self, seen: &Toml, problems: &mut Vec<String>) {
        for (title, value) in seen {
            match value.as_str() {
                Some(salt) if title == SALT => self.salt = Salt::read(salt),
                Some(text) => _ = self.seen.insert(title.clone(), text.to_owned()),
                None => problems.push(format!("{}: write what was seen", plain(title))),
            }
        }
    }

    fn read_collations(&mut self, texts: &Toml, problems: &mut Vec<String>) {
        for (name, value) in texts {
            let text = value.as_str().unwrap_or_default();
            let mut words = text.split(", ");
            let by = words.next().unwrap_or_default();
            let more = words.next();
            if !(by.is_empty() || collation::is_name(by)) || !matches!(more, None | Some(UNIQUE)) {
                problems.push(format!("{}: write the name of a collation", plain(name)));
                continue;
            }
            let compared = Compared {
                by: by.to_owned(),
                is_unique: more.is_some(),
            };
            self.collations.insert(name.clone(), compared);
        }
    }

    /// Finds one rule for every group of columns that follow each other. Where
    /// one of them is not known there is none.
    fn make_rules(&mut self) {
        let mut groups: HashMap<ColumnName, Vec<(ColumnName, Option<&Compared>)>> = HashMap::new();
        for (table, plan) in &self.tables {
            for column in plan.columns.keys() {
                let name = table.column(column).folded();
                let Ok((root, _)) = self.root(&name) else {
                    continue;
                };
                if self.followed.contains(&root) {
                    let compared = self.collations.get(&name.to_string());
                    groups.entry(root).or_default().push((name, compared));
                }
            }
        }
        let rules = groups.into_iter().filter_map(|(root, mut members)| {
            members.sort_by(|one, other| one.0.cmp(&other.0));
            let members: Option<Vec<_>> = members
                .into_iter()
                .map(|(_, compared)| {
                    compared.map(|compared| (Collation::new(&compared.by), compared.is_unique))
                })
                .collect();
            let members = members?;
            let rule = Rule {
                collation: Collation::of_group(&members),
                is_unique: members.iter().any(|(_, is_unique)| *is_unique),
            };
            Some((root, rule))
        });
        self.rules = rules.collect();
    }

    fn code(&mut self, code: &Toml, problems: &mut Vec<String>) {
        for (title, value) in code {
            let choice = match value.as_str() {
                Some("drop") => Ok(Choice::Drop),
                Some(text) => match Decision::parse(text) {
                    Ok(Decision::Keep(accepted)) => Ok(Choice::Keep(accepted)),
                    Ok(Decision::Undecided) => Ok(Choice::Undecided),
                    _ => Err(()),
                },
                None => Err(()),
            };
            match choice {
                Ok(choice) => _ = self.code.insert(title.clone(), choice),
                Err(()) => {
                    problems.push(format!("{}: write \"keep\" or \"drop\"", plain(title)));
                }
            }
        }
    }

    fn tables(&mut self, tables: &Toml, problems: &mut Vec<String>) {
        for (key, value) in tables {
            let (Some(name), TomlValue::Table(columns)) = (TableName::parse(key), value) else {
                problems.push(format!("{} is not a table with columns", plain(key)));
                continue;
            };
            let mut table = TablePlan {
                extent: Extent::Everything,
                columns: HashMap::new(),
            };
            for (column, value) in columns {
                let place = plain(&name.column(column).to_string());
                if column == ROWS {
                    match value.as_str() {
                        Some("empty") => table.extent = Extent::Definition,
                        Some("drop") => table.extent = Extent::Nothing,
                        _ => problems.push(format!("{place}: write \"empty\" or \"drop\"")),
                    }
                    continue;
                }
                match read_column(value) {
                    Ok(decision) => {
                        if table
                            .columns
                            .insert(column.to_lowercase(), decision)
                            .is_some()
                        {
                            problems.push(format!("{place} is in the plan twice"));
                        }
                    }
                    Err(problem) => problems.push(format!("{place}: {problem}")),
                }
            }
            self.tables.insert(name, table);
        }
    }

    /// Checks that everything that is followed leads to a decision.
    fn resolve(&mut self, problems: &mut Vec<String>) {
        for (table, plan) in &self.tables {
            if !plan.has_rows() {
                continue;
            }
            for (column, decision) in &plan.columns {
                let ColumnPlan::Whole(Decision::Follow(_)) = decision else {
                    continue;
                };
                let name = table.column(column);
                match self.root(&name) {
                    Ok((root, _)) => _ = self.followed.insert(root),
                    Err(problem) => {
                        problems.push(format!("{}: {problem}", plain(&name.to_string())));
                    }
                }
            }
        }
        problems.sort();
    }

    /// The column at the end of a chain of followers, and its decision.
    pub(crate) fn root(&self, name: &ColumnName) -> Result<(ColumnName, &ColumnPlan), String> {
        let mut at = name.folded();
        let mut steps = 0;
        loop {
            let table = self.tables.get(&at.table);
            let shown = plain(&at.to_string());
            if steps > 0 && table.is_some_and(|table| !table.has_rows()) {
                return Err(format!("follows {shown}, whose rows are left out"));
            }
            let decision = table
                .and_then(|table| table.columns.get(&at.column))
                .ok_or_else(|| format!("follows {shown}, which is not in the plan"))?;
            match decision {
                ColumnPlan::Whole(Decision::Follow(next)) => at = next.folded(),
                ColumnPlan::Paths(_) | ColumnPlan::Whole(Decision::Computed) if steps > 0 => {
                    return Err(format!("cannot follow {shown}"));
                }
                _ => return Ok((at, decision)),
            }
            steps += 1;
            if steps > 100 {
                return Err("follows itself".to_owned());
            }
        }
    }

    /// Everything that still needs a decision.
    pub(crate) fn undecided(&self) -> Vec<String> {
        let mut found = vec![];
        for (table, plan) in &self.tables {
            if !plan.has_rows() {
                continue;
            }
            let mut columns: Vec<_> = plan.columns.iter().collect();
            columns.sort_by_key(|(column, _)| *column);
            for (column, decision) in columns {
                let name = plain(&table.column(column).to_string());
                match decision {
                    ColumnPlan::Whole(Decision::Undecided) => found.push(name),
                    ColumnPlan::Paths(paths) => found.extend(
                        paths
                            .iter()
                            .filter(|(_, decision)| **decision == Decision::Undecided)
                            .map(|(path, _)| format!("{name} at {}", plain(path))),
                    ),
                    ColumnPlan::Whole(_) => {}
                }
            }
        }
        let code = self.code.iter();
        found.extend(
            code.filter(|(_, choice)| **choice == Choice::Undecided)
                .map(|(title, _)| plain(title)),
        );
        found
    }
}

fn read_column(value: &TomlValue) -> Result<ColumnPlan, String> {
    match value {
        TomlValue::String(text) => Decision::parse(text).map(ColumnPlan::Whole),
        TomlValue::Table(paths) => paths
            .iter()
            .map(|(path, value)| {
                let text = value.as_str().ok_or("a path needs a decision in quotes")?;
                if !path.starts_with(crate::json::ROOT) {
                    return Err(format!("the path {} does not start with $", plain(path)));
                }
                let decision = Decision::parse(text)?;
                let fits = match &decision {
                    Decision::Keep(_) | Decision::Undecided => true,
                    Decision::Mask(mask) => *mask != Mask::Random,
                    Decision::Follow(_) | Decision::Computed => false,
                };
                if fits {
                    Ok((path.clone(), decision))
                } else {
                    Err(format!("{text} does not fit a path inside JSON"))
                }
            })
            .collect::<Result<_, _>>()
            .map(ColumnPlan::Paths),
        _ => Err(format!("write a decision in quotes, such as \"{DECIDE}\"")),
    }
}

/// Writes a text as TOML does.
pub(crate) fn toml_text(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
        match character {
            '"' | '\\' => {
                out.push('\\');
                out.push(character);
            }
            _ if plain(character.encode_utf8(&mut [0; 4])).len() > 4 => {
                _ = write!(out, "\\U{:08X}", u32::from(character));
            }
            _ => out.push(character),
        }
    }
    out.push('"');
    out
}

pub(crate) fn toml_key(key: &str) -> String {
    let is_bare = |character: char| character.is_ascii_alphanumeric() || "_-".contains(character);
    if !key.is_empty() && key.chars().all(is_bare) {
        key.to_owned()
    } else {
        toml_text(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_plan() {
        let plan = Plan::parse(
            r#"
version = 1
[settings]
comments = "keep"
[code]
"view v" = "keep email"
"trigger t" = "DECIDE"
[tables.users]
ID = "number"
bsn = "DECIDE"
[tables.users.prefs]
"$.a" = "keep"
"$.b" = "DECIDE"
[tables.orders]
user_id = "follow users.id"
[tables.log]
"*" = "empty"
"#,
        )
        .unwrap();
        assert!(plan.keeps_comments && !plan.keeps_definers);
        assert_eq!(
            plan.undecided(),
            ["users.bsn", "users.prefs at $.b", "trigger t"]
        );
        let child = crate::name::parse_column("orders.user_id").unwrap();
        let (root, decision) = plan.root(&child).unwrap();
        assert_eq!(root.to_string(), "users.id");
        assert_eq!(*decision, ColumnPlan::Whole(Decision::Mask(Mask::Number)));
        assert!(plan.followed.contains(&root));
    }

    #[test]
    fn names_what_is_wrong() {
        for (text, problem) in [
            ("", "version = 1"),
            ("version = 2", "version = 1"),
            ("x", "not valid TOML"),
            ("version = 1\nextra = 1", "unknown part: extra"),
            ("version = 1\n[settings]\nx = \"keep\"", "unknown setting"),
            (
                "version = 1\n[settings]\ncomments = 1",
                "\"keep\" or \"drop\"",
            ),
            ("version = 1\n[code]\nx = \"email\"", "\"keep\" or \"drop\""),
            ("version = 1\n[tables]\nx = 1", "not a table"),
            ("version = 1\n[tables.t]\na = 1", "decision in quotes"),
            (
                "version = 1\n[tables.t]\na = \"mail\"",
                "a decision is keep",
            ),
            (
                "version = 1\n[tables.t]\na = \"keep mail\"",
                "keep can be followed by",
            ),
            (
                "version = 1\n[tables.t]\na = \"follow b\"",
                "follow table.column",
            ),
            (
                "version = 1\n[tables.t]\na = \"follow t.b\"",
                "not in the plan",
            ),
            (
                "version = 1\n[tables.t]\na = \"follow t.a\"",
                "follows itself",
            ),
            (
                "version = 1\n[tables.t]\na = \"keep\"\nA = \"keep\"",
                "twice",
            ),
            (
                "version = 1\n[tables.t]\n\"*\" = \"keep\"",
                "\"empty\" or \"drop\"",
            ),
            ("version = 1\n[tables.t.a]\nx = \"keep\"", "start with $"),
            (
                "version = 1\n[tables.t.a]\n\"$.x\" = \"random\"",
                "does not fit",
            ),
            (
                "version = 1\n[tables.t]\na = \"follow s.b\"\n[tables.s]\nb = \"keep\"\n\"*\" = \"empty\"",
                "left out",
            ),
        ] {
            let error = Plan::parse(text).err().unwrap();
            assert!(error.contains(problem), "{text}: {error}");
        }
    }

    #[test]
    fn writes_text_that_toml_reads_back() {
        for text in ["plain", "a b", "\"q\\\"", "\u{1b}\n\u{202e}", "\u{e9}"] {
            let line = format!("{} = {}", toml_key(text), toml_text(text));
            let toml: Toml = line.parse().unwrap();
            assert_eq!(toml[text].as_str(), Some(text));
        }
    }
}
