//! Whole numbers that may refer to a row somewhere else, judged by their name.

use std::collections::{HashMap, HashSet};

use crate::name::TableName;
use crate::shape::Shape;

const ENDINGS: &[&str] = &["no", "nr", "num", "ref", "by", "code", "key"];
const QUANTITIES: &[&str] = &[
    "qty",
    "quantity",
    "quantities",
    "count",
    "amount",
    "price",
    "cost",
    "total",
    "sum",
    "weight",
    "stock",
    "size",
    "length",
    "width",
    "height",
    "age",
    "year",
    "views",
    "hits",
    "points",
    "score",
    "rating",
    "sort",
    "position",
    "discount",
    "tax",
    "vat",
    "balance",
    "limit",
    "duration",
    "minutes",
    "seconds",
    "hours",
    "days",
];

/// The names of the tables of a dump, and of the columns in each of them.
#[derive(Default)]
pub(crate) struct Names {
    tables: HashSet<String>,
    columns: HashMap<String, HashSet<TableName>>,
}

impl Names {
    pub(crate) fn add<'a>(&mut self, table: &TableName, columns: impl Iterator<Item = &'a str>) {
        self.tables.insert(table.table.to_lowercase());
        for column in columns {
            self.columns
                .entry(column.to_lowercase())
                .or_default()
                .insert(table.clone());
        }
    }

    /// Whether the name of a whole number says that it can refer to a row.
    pub(crate) fn is_reference(&self, table: &TableName, column: &str, shape: &Shape) -> bool {
        if !matches!(shape, Shape::Integer { is_flag: false, .. }) {
            return false;
        }
        let name = column.to_lowercase();
        let words = words_of(column);
        let has_ending = words.len() > 1
            && words
                .last()
                .is_some_and(|last| ENDINGS.contains(&last.as_str()));
        let is_table = [
            name.clone(),
            format!("{name}s"),
            name.strip_suffix('s').unwrap_or(&name).to_owned(),
        ]
        .iter()
        .any(|name| self.tables.contains(name));
        let is_column_elsewhere = self
            .columns
            .get(&name)
            .is_some_and(|tables| tables.iter().any(|other| other != table));
        (words.len() > 1 && words.iter().any(|word| word == "id"))
            || has_ending
            || words.iter().any(|word| word == "parent")
            || is_table
            || is_column_elsewhere
    }
}

/// Whether the name of a whole number says that it counts, weighs or sorts.
pub(crate) fn is_quantity(column: &str) -> bool {
    words_of(column)
        .iter()
        .any(|word| QUANTITIES.contains(&word.as_str()))
}

/// The words in a name such as `billing_firstName`.
pub(crate) fn words_of(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut was_lower = false;
    for character in name.chars() {
        let starts = character.is_uppercase() && was_lower;
        if starts || !character.is_alphabetic() {
            words.push(String::new());
        }
        if character.is_alphabetic()
            && let Some(word) = words.last_mut()
        {
            word.extend(character.to_lowercase());
        }
        was_lower = character.is_lowercase();
    }
    words.retain(|word| !word.is_empty());
    words
}
