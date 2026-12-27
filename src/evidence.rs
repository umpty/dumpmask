//! Counts what is recognized in values that are copied as they are.

use std::collections::BTreeMap;

use crate::detect::{self, Finding};
use crate::shape::Shape;
use crate::value::Value;

/// One in ten long numbers passes the check of a card number by chance.
const CARDS_AT_LEAST: u64 = 5;
const CARDS_OF_TEN: u64 = 9;

#[derive(Debug, Default, Clone)]
pub(crate) struct Evidence {
    pub(crate) values: u64,
    found: BTreeMap<Finding, u64>,
}

impl Evidence {
    pub(crate) fn add(&mut self, value: &Value, shape: &Shape) {
        let bytes = value.bytes();
        if bytes.is_empty() {
            return;
        }
        self.values += 1;
        let is_opaque = matches!(shape, Shape::Geometry(_) | Shape::Vector | Shape::Unknown)
            || (matches!(value, Value::Binary(_)) && std::str::from_utf8(bytes).is_err());
        match value {
            _ if is_opaque => self.count(Finding::Binary),
            Value::Bits(_) => {}
            Value::Number(_) => {
                if detect::is_card(bytes) {
                    self.count(Finding::Card);
                }
            }
            _ => self.add_text(bytes),
        }
    }

    /// Counts what is in a text without counting the text.
    pub(crate) fn add_text(&mut self, text: &[u8]) {
        for finding in detect::scan(text) {
            self.count(finding);
        }
    }

    fn count(&mut self, finding: Finding) {
        *self.found.entry(finding).or_default() += 1;
    }

    /// What was found and is no coincidence, with how often.
    pub(crate) fn conclusive(&self) -> impl Iterator<Item = (Finding, u64)> {
        self.found
            .iter()
            .map(|(finding, count)| (*finding, *count))
            .filter(|(finding, count)| {
                *finding != Finding::Card
                    || (*count >= CARDS_AT_LEAST && count * 10 >= self.values * CARDS_OF_TEN)
            })
    }
}
