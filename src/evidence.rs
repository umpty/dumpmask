//! Counts what is recognized in values that are copied as they are.

use std::collections::BTreeMap;

use crate::detect::{self, Finding};
use crate::shape::Shape;
use crate::value::Value;

/// One in ten long numbers passes the check of a card number by chance.
const CARDS_AT_LEAST: u64 = 5;
const CARDS_OF_TEN: u64 = 9;
const DOUBTFUL_CARDS_OF_TEN: u64 = 3;

#[derive(Debug, Default, Clone)]
pub(crate) struct Evidence {
    pub(crate) values: u64,
    found: BTreeMap<Finding, u64>,
    /// Values that can be phone numbers without the code of a country.
    local_phones: u64,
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
        let found = detect::scan(text);
        if !found.contains(&Finding::Phone) && detect::contains_local_phone(text) {
            self.local_phones += 1;
        }
        for finding in found {
            self.count(finding);
        }
    }

    fn count(&mut self, finding: Finding) {
        *self.found.entry(finding).or_default() += 1;
    }

    /// What was found and is worth to name, with how often.
    pub(crate) fn found(&self) -> BTreeMap<Finding, u64> {
        let mut found = self.found.clone();
        if self.local_phones > 0 {
            *found.entry(Finding::Phone).or_default() += self.local_phones;
        }
        found.retain(|finding, count| {
            *finding != Finding::Card || *count * 10 >= self.values * DOUBTFUL_CARDS_OF_TEN
        });
        found
    }

    /// Whether a finding is no coincidence.
    pub(crate) fn is_certain(&self, finding: Finding) -> bool {
        let count = self.found.get(&finding).copied().unwrap_or(0);
        match finding {
            Finding::Card => count >= CARDS_AT_LEAST && count * 10 >= self.values * CARDS_OF_TEN,
            Finding::Phone => count > 0 || self.local_phones * 2 >= self.values,
            _ => count > 0,
        }
    }
}
