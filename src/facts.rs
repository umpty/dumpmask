//! What the values of a column have in common. It counts and keeps no value.

use std::collections::{BTreeMap, HashSet};

use serde_json::Value as Json;

use crate::detect;
use crate::evidence::Evidence;
use crate::json;
use crate::mask::Few;
use crate::shape::Shape;
use crate::value::Value;

/// More paths than this are no structure that somebody can decide on.
const MOST_PATHS: usize = 64;
/// How many of a hundred values have to be of a kind to call the column so.
const MOSTLY: u64 = 80;
/// Fewer numbers than this pass a check by chance.
const ENOUGH: u64 = 5;
const MANY_WORDS: usize = 4;

#[derive(Debug, Default)]
pub(crate) struct Facts {
    /// The values that are not `NULL` and not empty.
    pub(crate) filled: u64,
    emails: u64,
    phones: u64,
    accounts: u64,
    cards: u64,
    national_numbers: u64,
    addresses: u64,
    json: u64,
    php: u64,
    sentences: u64,
    numbers: u64,
    /// Values with a letter outside a to z.
    pub(crate) foreign: u64,
    /// Values with a capital behind the 15th letter.
    pub(crate) far_capitals: u64,
    /// The lowest and the highest whole number.
    pub(crate) span: Option<(i64, i64)>,
    pub(crate) evidence: Evidence,
    /// The whole numbers of a column, as long as there are not many.
    pub(crate) numbers_seen: Numbers,
    few: Few,
    pub(crate) paths: BTreeMap<String, Self>,
    /// Whether a key in the JSON is no name, or there are too many of them.
    pub(crate) has_wild_paths: bool,
}

/// How many different whole numbers are remembered in a column.
const MOST_NUMBERS: usize = 10_000;

#[derive(Debug, Default)]
pub(crate) struct Numbers {
    set: HashSet<i64>,
    is_full: bool,
}

impl Numbers {
    fn add(&mut self, number: i64) {
        if self.is_full {
            return;
        }
        self.set.insert(number);
        if self.set.len() > MOST_NUMBERS {
            self.set = HashSet::new();
            self.is_full = true;
        }
    }

    /// Whether every number here is also in the other, when both are known.
    pub(crate) fn is_within(&self, other: &Self) -> bool {
        !self.is_full && !other.is_full && !self.set.is_empty() && self.set.is_subset(&other.set)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Email,
    Account,
    Address,
    Phone,
    NationalNumber,
    Card,
    Json,
    Php,
    Sentence,
}

impl Kind {
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Email => "mail addresses",
            Self::Account => "bank accounts",
            Self::Address => "IP addresses",
            Self::Phone => "phone numbers",
            Self::NationalNumber => "citizen service numbers",
            Self::Card => "card numbers",
            Self::Json => "JSON",
            Self::Php => "serialized PHP",
            Self::Sentence => "free text",
        }
    }
}

impl Facts {
    pub(crate) fn add(&mut self, value: &Value, shape: &Shape) {
        let bytes = value.bytes();
        if bytes.is_empty() {
            return;
        }
        self.filled += 1;
        self.few.add(bytes);
        self.evidence.add(value, shape);
        if matches!(value, Value::Binary(_) | Value::Bits(_)) {
            return;
        }
        self.look_at(bytes);
        if matches!(shape, Shape::Integer { .. })
            && let Some(number) = std::str::from_utf8(bytes)
                .ok()
                .and_then(|text| text.parse::<i64>().ok())
        {
            self.numbers_seen.add(number);
        }
        self.json += u64::from(matches!(bytes.trim_ascii(), b"{}" | b"[]"));
        if detect::is_json(bytes)
            && let Ok(json) = serde_json::from_slice::<Json>(bytes)
        {
            self.json += 1;
            json::visit(&json, &mut |path, leaf, is_plain| {
                self.add_path(path, leaf, is_plain);
            });
        }
    }

    fn look_at(&mut self, bytes: &[u8]) {
        if let Some(number) = std::str::from_utf8(bytes)
            .ok()
            .and_then(|text| text.parse::<i64>().ok())
        {
            self.numbers += 1;
            let (least, most) = self.span.unwrap_or((number, number));
            self.span = Some((least.min(number), most.max(number)));
        }
        self.foreign += u64::from(!bytes.is_ascii());
        self.far_capitals += u64::from(
            std::str::from_utf8(bytes)
                .is_ok_and(|text| text.chars().skip(15).any(char::is_uppercase)),
        );
        let words = bytes.split(u8::is_ascii_whitespace).count();
        for (count, is_one) in [
            (&mut self.emails, detect::is_email(bytes)),
            (&mut self.phones, detect::is_phone(bytes)),
            (&mut self.accounts, detect::is_iban(bytes)),
            (&mut self.cards, detect::is_card(bytes)),
            (
                &mut self.national_numbers,
                detect::is_national_number(bytes),
            ),
            (&mut self.addresses, detect::is_ip(bytes)),
            (&mut self.php, detect::is_php(bytes)),
            (&mut self.sentences, words >= MANY_WORDS),
        ] {
            *count += u64::from(is_one);
        }
    }

    fn add_path(&mut self, path: &str, leaf: &Json, is_plain: bool) {
        let is_new = !self.paths.contains_key(path);
        if self.has_wild_paths || !is_plain || (is_new && self.paths.len() == MOST_PATHS) {
            self.has_wild_paths = true;
            self.paths.clear();
            return;
        }
        let facts = self.paths.entry(path.to_owned()).or_default();
        let text = match leaf {
            Json::String(text) => text.clone(),
            Json::Number(number) => number.to_string(),
            Json::Bool(flag) => flag.to_string(),
            _ => return,
        };
        if !text.is_empty() {
            facts.filled += 1;
            facts.few.add(text.as_bytes());
            facts.look_at(text.as_bytes());
        }
    }

    /// The kind of most values, with how many there are.
    pub(crate) fn kind(&self) -> Option<(Kind, u64)> {
        let is_mostly = |count: u64| count > 0 && count * 100 >= self.filled * MOSTLY;
        for (kind, count) in [
            (Kind::Email, self.emails),
            (Kind::Account, self.accounts),
            (Kind::Address, self.addresses),
            (Kind::Json, self.json),
            (Kind::Php, self.php),
            (Kind::Phone, self.phones),
        ] {
            if is_mostly(count) {
                return Some((kind, count));
            }
        }
        for (kind, count) in [
            (Kind::NationalNumber, self.national_numbers),
            (Kind::Card, self.cards),
        ] {
            if count >= ENOUGH && is_mostly(count) {
                return Some((kind, count));
            }
        }
        (self.sentences * 2 > self.filled).then_some((Kind::Sentence, self.sentences))
    }

    pub(crate) fn is_all_numbers(&self) -> bool {
        self.numbers == self.filled
    }

    /// Whether a few different values come back again and again.
    pub(crate) fn is_few(&self) -> bool {
        self.few.is_few()
    }

    /// Whether every value is 0 or 1.
    pub(crate) fn is_flag(&self) -> bool {
        let is_within = |(least, most)| least >= 0 && most <= 1;
        self.filled > 0 && self.is_all_numbers() && self.span.is_some_and(is_within)
    }

    /// Whether every value is JSON, so that it can be masked by path.
    pub(crate) fn is_all_json(&self) -> bool {
        self.json > 0 && self.json == self.filled
    }
}
