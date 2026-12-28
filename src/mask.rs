//! Turns one value into an invented one that fits its column.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::LazyLock;

use crate::collation::Collation;
use crate::date::{self, Range};
use crate::decision::Mask;
use crate::detect;
use crate::json;
use crate::secret::{Dice, Same, Scope};
use crate::shape::Shape;
use crate::value::Value;
use crate::words;

const EMAIL_DOMAIN: &str = "@example.com";
/// A country code that no country has.
const PHONE_START: &str = "+999";
const PHONE_DIGITS: std::ops::RangeInclusive<usize> = 6..=11;
/// Below this many letters two values soon become the same one.
pub(crate) const SHORTEST_TAG: usize = 9;
/// More values than this are not remembered. They take 10 MB.
pub(crate) const MOST_SEEN: usize = 400_000;
/// So many letters show whether some values differ by an accent only.
const MOST_SPELLINGS: usize = 10_000;
/// Among more capitals two patterns never become the same one by chance.
const LONGEST_PATTERN: usize = 256;
const HEXADECIMAL_LENGTHS: [usize; 3] = [32, 40, 64];

/// What the values of a column have to do for others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Use {
    /// Two different values may never become the same one.
    pub(crate) is_distinct: bool,
    /// Another column has the same values, so what the server calls equal has
    /// to stay equal.
    pub(crate) is_linked: bool,
}

pub(crate) struct Masker {
    pub(crate) mask: Mask,
    shape: Shape,
    scope: Scope,
    collation: Collation,
    use_as: Use,
    /// Short or shortened values that were invented, with what they were made
    /// of, both as hashes. They could clash by chance, and that would show here.
    seen: HashMap<u64, u64>,
    same: Same,
    rows: u64,
    /// The first different values, to notice when there are no more.
    pub(crate) few: Few,
    spellings: Spellings,
    /// The longest whole number that was replaced.
    pub(crate) most_digits: usize,
}

impl Masker {
    pub(crate) fn new(
        mask: Mask,
        shape: Shape,
        scope: Scope,
        collation: Collation,
        use_as: Use,
    ) -> Self {
        let (mask, same) = mask.parts();
        let is_seeded = matches!(
            mask,
            Mask::Text | Mask::Email | Mask::Name | Mask::FirstName | Mask::LastName
        );
        let spellings = if is_seeded && !use_as.is_linked && collation.ignores_spelling() {
            Spellings::Counting(HashMap::new())
        } else {
            Spellings::Same
        };
        Self {
            mask,
            shape,
            scope,
            collation,
            use_as,
            seen: HashMap::new(),
            same,
            rows: 0,
            few: Few::default(),
            spellings,
            most_digits: 0,
        }
    }

    /// The most characters that fit.
    fn room(&self) -> usize {
        match self.shape {
            Shape::Text(most) | Shape::Binary(most) => usize::try_from(most).unwrap_or(usize::MAX),
            _ => usize::MAX,
        }
    }

    /// Says why invented values cannot fit the column.
    pub(crate) fn too_short(&self) -> Option<&'static str> {
        let (needed, what) = match self.mask {
            Mask::Email => (
                words::TAG_LENGTH + EMAIL_DOMAIN.len(),
                "is too short for email, use code",
            ),
            Mask::Phone => (
                PHONE_START.len() + PHONE_DIGITS.end(),
                "is too short for phone, use code",
            ),
            Mask::Text if matches!(self.shape, Shape::Text(_) | Shape::Binary(_)) => {
                (words::TAG_LENGTH, "is too short for text, use code")
            }
            _ => (0, ""),
        };
        (self.room() < needed).then_some(what)
    }

    /// Invents a value. The error says what is wrong with the given one.
    pub(crate) fn apply(&mut self, value: &Value) -> Result<Value, &'static str> {
        self.rows += 1;
        match (self.mask, value) {
            (_, Value::Default) => return Ok(Value::Default),
            (_, Value::Null) | (Mask::Null, _) => return Ok(Value::Null),
            (Mask::Empty, _) => return Ok(self.empty(value)),
            (Mask::Number | Mask::Code, _) => self.few.add(value.bytes()),
            _ => {}
        }
        match &self.shape {
            Shape::Integer { .. } if self.mask == Mask::Random => {
                Ok(Value::Number(vec![b'0' + self.chance().bit()]))
            }
            Shape::Integer { most, least, .. } => {
                let digits = std::str::from_utf8(value.bytes())
                    .map_err(|_| "is not the number that its type asks for")?;
                let (is_negative, digits) = match digits.strip_prefix('-') {
                    Some(digits) => (true, digits),
                    None => (false, digits),
                };
                let limit = if is_negative { *least } else { *most };
                let sign = if is_negative { "-" } else { "" };
                let number: u64 = digits
                    .parse()
                    .map_err(|_| "is not the number that its type asks for")?;
                if self.mask == Mask::Date {
                    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
                    let number: i64 = value_with_sign(sign, digits)?;
                    let moved = date::shift_number(number, limit, &self.scope);
                    return Ok(like(value, moved.to_string()));
                }
                if number == 0 && (is_negative || self.same == Same::Never) {
                    return Ok(value.clone());
                }
                self.most_digits = self.most_digits.max(digits.len());
                Ok(like(
                    value,
                    sign.to_owned() + &self.permute_number(digits, number, limit, is_negative),
                ))
            }
            Shape::Decimal => self.decimal(value, None),
            Shape::Float { largest } => self.decimal(value, Some(*largest)),
            Shape::Bit(length) => {
                let mut dice = self.chance();
                Ok(Value::Bits(
                    (0..*length).map(|_| b'0' + dice.bit()).collect(),
                ))
            }
            Shape::Date | Shape::DateTime | Shape::Time | Shape::Year | Shape::Timestamp => {
                let range = if self.shape == Shape::Timestamp {
                    Range::Timestamp
                } else {
                    Range::Any
                };
                std::str::from_utf8(value.bytes())
                    .ok()
                    .and_then(|text| date::shift(text, range, &self.scope))
                    .map(|moved| like(value, moved))
                    .ok_or("is not the date or time that its type asks for")
            }
            Shape::Enum(members) => self.member(value.bytes(), members).map(Value::Text),
            Shape::Set(members) => self.members(value.bytes(), members).map(Value::Text),
            Shape::Json => json::mask_all(value.bytes(), &self.scope)
                .map(Value::Text)
                .ok_or("is not JSON"),
            Shape::Binary(_) if self.mask == Mask::Code => {
                let mut bytes = value.bytes().to_vec();
                self.scope.permute_bytes(&mut bytes);
                Ok(Value::Binary(bytes))
            }
            Shape::Text(_)
            | Shape::Binary(_)
            | Shape::Uuid
            | Shape::Inet4
            | Shape::Inet6
            | Shape::Geometry(_)
            | Shape::Vector
            | Shape::Unknown => self
                .text(value.bytes())
                .map(|text| Value::Text(text.into_bytes())),
        }
    }

    /// The default of a column, which is a value like any other. A random one
    /// says nothing about anybody and stays.
    pub(crate) fn apply_default(&mut self, value: &Value) -> Result<Value, &'static str> {
        match (&self.shape, value) {
            (Shape::Integer { .. }, Value::Number(_) | Value::Text(_))
                if self.mask == Mask::Random && !matches!(value.bytes(), b"0" | b"1") =>
            {
                Ok(like(value, "0".to_owned()))
            }
            _ if self.mask == Mask::Random => Ok(value.clone()),
            _ => self.apply(value),
        }
    }

    /// Chance that has nothing to do with the value.
    fn chance(&self) -> Dice {
        self.scope.dice(&self.rows.to_le_bytes())
    }

    /// A flag inside JSON.
    pub(crate) fn flip(&mut self) -> bool {
        self.rows += 1;
        self.chance().bit() == 1
    }

    /// A number inside JSON, where every mask but `date` keeps its digits.
    pub(crate) fn number(&self, text: &str) -> Result<String, &'static str> {
        if self.mask == Mask::Date
            && let Ok(number) = text.parse::<i64>()
        {
            return Ok(date::shift_number(number, i64::MAX, &self.scope).to_string());
        }
        let moved = self.decimal(&Value::Number(text.into()), Some(f64::MAX))?;
        Ok(String::from_utf8_lossy(moved.bytes()).into_owned())
    }

    fn empty(&self, value: &Value) -> Value {
        match &self.shape {
            Shape::Integer { .. } | Shape::Decimal | Shape::Float { .. } => {
                Value::Number(b"0".into())
            }
            Shape::Bit(_) => Value::Bits(b"0".into()),
            Shape::Date => Value::text("1970-01-02"),
            Shape::DateTime | Shape::Timestamp => Value::text("1970-01-02 00:00:00"),
            Shape::Time => Value::text("00:00:00"),
            Shape::Year => Value::Number(b"1970".into()),
            Shape::Text(_) | Shape::Binary(_) | Shape::Set(_) | Shape::Unknown => Value::text(""),
            Shape::Enum(members) => Value::Text(members.first().cloned().unwrap_or_default()),
            Shape::Json => Value::text("{}"),
            Shape::Geometry(kind) => {
                let system = value.bytes().first_chunk().copied().unwrap_or_default();
                Value::Binary(kind.smallest(system))
            }
            Shape::Vector => Value::Binary(vec![0; value.bytes().len()]),
            Shape::Uuid => Value::text("00000000-0000-0000-0000-000000000000"),
            Shape::Inet4 => Value::text("0.0.0.0"),
            Shape::Inet6 => Value::text("::"),
        }
    }

    /// Replaces a positive number by one with as many digits that is not
    /// above the limit, when the given one is not.
    fn permute_number(&self, digits: &str, number: u64, limit: u64, is_negative: bool) -> String {
        let mut moved = digits.to_owned();
        let same = self.same;
        // A zero can only be told from other numbers when it never changes.
        let has_zero = same == Same::ByChance && number < 10 && !is_negative;
        loop {
            moved = if has_zero {
                let (zeros, digit) = moved.split_at(moved.len() - 1);
                zeros.to_owned() + &permute_all(digit, Last::Any, &self.scope)
            } else {
                permute_digits(&moved, Last::Any, &self.scope, same)
            };
            if number > limit || moved.parse::<u64>().is_ok_and(|moved| moved <= limit) {
                return moved;
            }
        }
    }

    /// Replaces the digits of a number and keeps its sign, point and exponent.
    /// A number with a largest exponent is no larger than its type allows.
    fn decimal(&self, value: &Value, largest: Option<f64>) -> Result<Value, &'static str> {
        let wrong = "is not the number that its type asks for";
        let text = std::str::from_utf8(value.bytes()).map_err(|_| wrong)?;
        let (mantissa, exponent) = match text.find(['e', 'E']) {
            Some(at) => text.split_at(at),
            None => (text, ""),
        };
        let is_number = |character: char| character.is_ascii_digit() || "+-.".contains(character);
        let real: f64 = text.parse().map_err(|_| wrong)?;
        if !mantissa.chars().all(is_number) {
            return Err(wrong);
        }
        // 1.5 and 1.50 are the same number, so the last digit of a fraction
        // does not become a zero where the server writes none.
        let last = if largest.is_some() && mantissa.contains('.') {
            Last::NotZero
        } else {
            Last::Any
        };
        let same = if self.mask == Mask::Text {
            Same::ByChance
        } else {
            self.same
        };
        let whole = mantissa.split('.').next().unwrap_or_default();
        let has_zero = same == Same::ByChance && whole.len() == 1 && exponent.is_empty();
        let mut moved = mantissa.to_owned();
        loop {
            moved = if has_zero {
                permute_all(&moved, last, &self.scope)
            } else {
                permute_digits(&moved, last, &self.scope, same)
            };
            let invented = moved.clone() + exponent;
            let fits = |number: f64| largest.is_none_or(|largest| number.abs() <= largest);
            if !fits(real) || invented.parse().is_ok_and(fits) {
                return Ok(like(value, invented));
            }
        }
    }

    fn member(&self, value: &[u8], members: &[Vec<u8>]) -> Result<Vec<u8>, &'static str> {
        if value.is_empty() {
            return Ok(vec![]);
        }
        let place = members
            .iter()
            .position(|member| member == value)
            .or_else(|| {
                members
                    .iter()
                    .position(|member| member.eq_ignore_ascii_case(value))
            })
            .ok_or("is not in the list of its type")?;
        if self.mask == Mask::Random {
            let sides = u32::try_from(members.len()).unwrap_or(1);
            return Ok(members[self.chance().below(sides) as usize].clone());
        }
        // The order of the real list is no secret, so the new names have another.
        let place = u32::try_from(place).unwrap_or(0);
        let count = u32::try_from(members.len()).unwrap_or(1);
        Ok(renamed_member(self.scope.place_in_order(place, count) as usize).into_bytes())
    }

    fn members(&self, value: &[u8], members: &[Vec<u8>]) -> Result<Vec<u8>, &'static str> {
        if value.is_empty() || self.mask == Mask::Random {
            let first = value.split(|byte| *byte == b',').next().unwrap_or_default();
            return self.member(first, members);
        }
        let renamed: Result<Vec<_>, _> = value
            .split(|byte| *byte == b',')
            .map(|part| self.member(part, members))
            .collect();
        Ok(renamed?.join(&b','))
    }

    pub(crate) fn text(&mut self, value: &[u8]) -> Result<String, &'static str> {
        if value.is_empty() {
            return Ok(String::new());
        }
        let text = match std::str::from_utf8(value) {
            Ok(text) => text.to_owned(),
            Err(_) => value.iter().copied().map(char::from).collect(),
        };
        let spelled = self.spelled(&text, self.use_as.is_linked);
        self.compare_spelling(&text, &spelled.seed);
        let mut dice = self.scope.dice(spelled.seed.as_bytes());
        Ok(match self.mask {
            Mask::Name | Mask::FirstName | Mask::LastName => loop {
                let name = match self.mask {
                    Mask::FirstName => words::first_name(&mut dice),
                    Mask::LastName => words::last_name(&mut dice),
                    _ => words::first_name(&mut dice) + " " + &words::last_name(&mut dice),
                };
                // A name on the list is not invented for somebody who has it.
                if !name.eq_ignore_ascii_case(text.trim_end()) {
                    break self.fitting(name);
                }
            },
            Mask::Email => {
                let tag = words::tag(&mut dice, words::TAG_LENGTH);
                let tag = self.short_capitals(tag, &spelled, value)?;
                self.with_spaces(tag + EMAIL_DOMAIN, &spelled)?
            }
            Mask::Phone => self.phone(&text, &mut dice),
            Mask::Iban if detect::is_iban(value) => self.account(&text),
            Mask::Ip => match text.parse() {
                Ok(address) => self.address(address, &mut dice),
                Err(_) if self.use_as.is_distinct => return Err("is no IP address"),
                Err(_) => self.code(&text)?,
            },
            Mask::Date => match date::shift(&text, Range::Any, &self.scope) {
                Some(moved) => moved,
                None if self.use_as.is_distinct => return Err("is no date"),
                None => self.code(&text)?,
            },
            Mask::Iban | Mask::Number | Mask::Code => self.code(&text)?,
            _ => {
                let mut invented = words::tag(&mut dice, words::TAG_LENGTH);
                let length = text.chars().count() - spelled.spaces;
                // As many letters as the real value has, so that each of its
                // capitals has a place.
                let spaces = length.saturating_sub(spelled.capitals.len());
                let length = length.min(self.room()).max(words::TAG_LENGTH);
                words::fill(&mut invented, length, spaces, &mut dice);
                self.with_spaces(self.capitals(&invented, &spelled), &spelled)?
            }
        })
    }

    fn fitting(&self, mut text: String) -> String {
        text.truncate(self.room());
        text
    }

    /// Takes a text apart into what every collation without case compares, and
    /// the rest of its spelling.
    fn spelled(&self, text: &str, is_linked: bool) -> Spelled {
        let trimmed = text.trim_end_matches(' ');
        let mut spelled = Spelled {
            seed: String::with_capacity(trimmed.len()),
            capitals: vec![],
            spaces: text.len() - trimmed.len(),
            has_split_pair: false,
        };
        let mut before = ' ';
        for character in trimmed.chars() {
            let small = self.collation.lower(character, !is_linked);
            if self.collation.splits_pair(before, character) {
                spelled.has_split_pair = true;
                spelled.seed.push(SPLIT);
            }
            before = character;
            if character.is_alphabetic() {
                spelled.capitals.push(small != character);
            }
            spelled.seed.push(if is_linked {
                self.collation.plain(small)
            } else {
                small
            });
        }
        spelled
    }

    /// Notices when two values that the server calls equal come apart.
    fn compare_spelling(&mut self, text: &str, seed: &str) {
        let Spellings::Counting(known) = &self.spellings else {
            return;
        };
        let is_full = known.len() >= MOST_SPELLINGS;
        if is_full && text.is_ascii() {
            return;
        }
        let plain = self.spelled(text, true).seed;
        let next = match &mut self.spellings {
            Spellings::Counting(_) if is_full => (plain != seed).then_some(Spellings::Unsure),
            Spellings::Counting(known) => known
                .insert(hash_of(plain.as_bytes()), hash_of(seed.as_bytes()))
                .filter(|before| *before != hash_of(seed.as_bytes()))
                .map(|_| Spellings::Apart),
            _ => None,
        };
        if let Some(next) = next {
            self.spellings = next;
        }
    }

    /// Whether a value never stays what it is.
    pub(crate) fn changes_all(&self) -> bool {
        matches!(self.mask, Mask::Number | Mask::Code) && self.same == Same::Never
    }

    pub(crate) fn spellings(&self) -> &Spellings {
        &self.spellings
    }

    /// Writes capitals where the real value has them, or in places that only
    /// the key tells when one stands far into it. So values that differ in case
    /// only stay different where case counts, and equal where it does not.
    fn capitals(&self, text: &str, spelled: &Spelled) -> String {
        let is_far = |capitals: &[bool]| {
            let last = capitals.iter().rposition(|is_capital| *is_capital);
            last.is_some_and(|last| last >= words::TAG_LENGTH)
        };
        let mut capitals = spelled.capitals.clone();
        if is_far(&capitals) && capitals.len() <= LONGEST_PATTERN {
            let mut digits: Vec<u32> = capitals.iter().copied().map(u32::from).collect();
            let radix = vec![2; digits.len()];
            loop {
                self.scope.permute(&mut digits, &radix, b"capitals");
                capitals = digits.iter().map(|digit| *digit == 1).collect();
                if is_far(&capitals) {
                    break;
                }
            }
        } else if is_far(&capitals) {
            capitals = self.pattern(spelled, capitals.len());
        }
        write_capitals(text, &capitals)
    }

    /// Capitals by chance, always the same for the same ones.
    fn pattern(&self, spelled: &Spelled, length: usize) -> Vec<bool> {
        let pattern: Vec<u8> = spelled.capitals.iter().copied().map(u8::from).collect();
        let mut dice = self.scope.dice(&pattern);
        std::iter::once(true)
            .chain((1..length).map(|_| dice.bit() == 1))
            .collect()
    }

    /// The same for a text that can have fewer letters than the real value.
    fn short_capitals(
        &mut self,
        tag: String,
        spelled: &Spelled,
        value: &[u8],
    ) -> Result<String, &'static str> {
        let last = spelled.capitals.iter().rposition(|is_capital| *is_capital);
        match last {
            None => Ok(tag),
            Some(last) if last < tag.len() => Ok(write_capitals(&tag, &spelled.capitals)),
            Some(_) => {
                let written = write_capitals(&tag, &self.pattern(spelled, tag.len()));
                if self.collation.counts_case() {
                    self.no_clash(&written, value)?;
                }
                Ok(written)
            }
        }
    }

    /// Puts the spaces back that the real value ends with. Some collations
    /// count them.
    fn with_spaces(&self, mut text: String, spelled: &Spelled) -> Result<String, &'static str> {
        let room = self.room().saturating_sub(text.len());
        if room < spelled.spaces && self.use_as.is_distinct {
            return Err("ends with more spaces than fit behind an invented one, use code");
        }
        text.extend(std::iter::repeat_n(' ', spelled.spaces.min(room)));
        Ok(text)
    }

    /// Remembers a value that could be the same as another one by chance, and
    /// stops when it is.
    fn no_clash(&mut self, invented: &str, value: &[u8]) -> Result<(), &'static str> {
        if !self.use_as.is_distinct {
            return Ok(());
        }
        let (key, source) = (hash_of(invented.as_bytes()), hash_of(value));
        if self.seen.len() >= MOST_SEEN && !self.seen.contains_key(&key) {
            return Err(
                "cannot be compared with all others: there are more than 400000 whose invented ones could be the same, use text or null",
            );
        }
        match self.seen.insert(key, source) {
            Some(other) if other != source => {
                Err("got the same invented value as another one, use text or null")
            }
            _ => Ok(()),
        }
    }

    fn phone(&self, text: &str, dice: &mut Dice) -> String {
        let digits: Vec<u8> = text.bytes().filter(u8::is_ascii_digit).collect();
        let mut by_digits = self.scope.dice(&digits);
        let dice = if digits.is_empty() {
            dice
        } else {
            &mut by_digits
        };
        let length = digits
            .len()
            .saturating_sub(3)
            .clamp(*PHONE_DIGITS.start(), *PHONE_DIGITS.end());
        let digits = (0..length).filter_map(|_| char::from_digit(dice.below(10), 10));
        PHONE_START.chars().chain(digits).collect()
    }

    /// Replaces letters by letters and digits by digits. Different values stay
    /// different.
    fn code(&mut self, text: &str) -> Result<String, &'static str> {
        let trimmed = text.trim_end_matches(' ');
        let collation = self.collation;
        let is_foreign =
            |character: char| !is_sign(character) && collation.place(character).is_none();
        let is_strange = trimmed.contains(is_foreign) || self.spelled(trimmed, true).has_split_pair;
        if self.use_as.is_distinct && is_strange {
            return self.foreign_code(trimmed, &text[trimmed.len()..]);
        }
        Ok(self.plain_code(trimmed) + &text[trimmed.len()..])
    }

    /// Invents a text for one with letters that have no order among those of
    /// the alphabet, so that they cannot be exchanged one by one.
    fn foreign_code(&mut self, text: &str, spaces: &str) -> Result<String, &'static str> {
        let mut spelled = self.spelled(text, true);
        let mut room = self.room().saturating_sub(spaces.len());
        let mut end = spaces;
        if room < SHORTEST_TAG {
            // No place for the spaces, and they can be what makes it differ.
            spelled.seed.push_str(spaces);
            room = self.room();
            end = "";
        }
        if room < SHORTEST_TAG {
            return Err(
                "has letters that others cannot take the place of, and is too short for an invented text, use null",
            );
        }
        let mut dice = self.scope.dice(spelled.seed.as_bytes());
        let tag = words::tag(&mut dice, room.min(words::TAG_LENGTH));
        if tag.len() < words::TAG_LENGTH {
            self.no_clash(&tag, spelled.seed.as_bytes())?;
        }
        Ok(self.short_capitals(tag, &spelled, text.as_bytes())? + end)
    }

    fn plain_code(&self, text: &str) -> String {
        if text.bytes().all(|byte| byte.is_ascii_digit()) {
            return if self.same == Same::ByChance {
                permute_all(text, Last::Any, &self.scope)
            } else {
                permute_digits(text, Last::Any, &self.scope, self.same)
            };
        }
        if is_hexadecimal(text) {
            return self.hexadecimal(text);
        }
        let mut dice = self.scope.dice(self.spelled(text, true).seed.as_bytes());
        let collation = self.collation;
        let (mut digits, mut radix, mut context) = (vec![], vec![], vec![]);
        for character in text.chars() {
            if let Some(digit) = character.to_digit(10) {
                digits.push(digit);
                radix.push(10);
            } else if let Some(place) = collation.place(character) {
                digits.push(place);
                radix.push(collation.letters());
            } else if is_sign(character) {
                context.push(character as u8);
            } else {
                context.push(b'?');
            }
        }
        self.scope
            .permute_with(&mut digits, &radix, &context, self.same);
        let mut digits = digits.into_iter();
        let mut next = || digits.next().unwrap_or(0);
        text.chars()
            .map(|character| {
                if character.is_ascii_digit() {
                    char::from_digit(next(), 10).unwrap_or('0')
                } else if collation.place(character).is_some() {
                    collation.letter(next(), character.is_uppercase())
                } else if is_sign(character) {
                    character
                } else {
                    char::from(b'a' + dice.below(26).to_le_bytes()[0])
                }
            })
            .collect()
    }

    fn hexadecimal(&self, text: &str) -> String {
        let is_upper = text.contains(|character: char| character.is_ascii_uppercase());
        let mut digits: Vec<u32> = text
            .chars()
            .filter_map(|character| character.to_digit(16))
            .collect();
        let radix = vec![16; digits.len()];
        self.scope.permute(&mut digits, &radix, b"hexadecimal");
        let mut digits = digits.into_iter();
        text.chars()
            .map(|character| {
                if character == '-' {
                    return character;
                }
                let digit = char::from_digit(digits.next().unwrap_or(0), 16).unwrap_or('0');
                if is_upper {
                    digit.to_ascii_uppercase()
                } else {
                    digit
                }
            })
            .collect()
    }

    /// Invents a bank account of the same country with valid check digits, with
    /// spaces and small letters where the real one has them.
    fn account(&self, text: &str) -> String {
        let plain: String = text
            .chars()
            .filter(|character| *character != ' ')
            .map(|character| character.to_ascii_uppercase())
            .collect();
        let rest = self.plain_code(&plain[4..]);
        let account = plain[..2].to_owned() + "00" + &rest;
        let check = 98 - detect::iban_remainder(account.as_bytes());
        let account = format!("{}{check:02}{rest}", &plain[..2]);
        let mut account = account.chars();
        text.chars()
            .map(|character| match character {
                ' ' => ' ',
                _ if character.is_ascii_lowercase() => {
                    account.next().unwrap_or('0').to_ascii_lowercase()
                }
                _ => account.next().unwrap_or('0'),
            })
            .collect()
    }

    fn address(&self, address: IpAddr, dice: &mut Dice) -> String {
        match address {
            IpAddr::V4(address) => {
                let mut bytes = address.octets();
                self.scope.permute_bytes(&mut bytes);
                Ipv4Addr::from(bytes).to_string()
            }
            IpAddr::V6(_) => {
                // The block that is reserved for documentation.
                let mut parts = [0x2001, 0x0db8, 0, 0, 0, 0, 0, 0];
                for part in &mut parts[2..] {
                    *part = u16::try_from(dice.below(0x1_0000)).unwrap_or(0);
                }
                Ipv6Addr::from(parts).to_string()
            }
        }
    }
}

/// Whether a character stays in a code: a digit counts here, because it has a
/// place of its own.
fn is_sign(character: char) -> bool {
    character.is_ascii() && !character.is_ascii_alphabetic()
}

/// Stands between two letters that are not the pair that they look like. No
/// text has this character.
const SPLIT: char = '\u{e001}';

/// The first different values of a column.
#[derive(Debug, Default)]
pub(crate) struct Few {
    values: u64,
    different: Vec<u64>,
}

impl Few {
    /// So few different values can be guessed one by one.
    const MOST: usize = 10;

    pub(crate) fn add(&mut self, value: &[u8]) {
        self.values += 1;
        if self.different.len() <= Self::MOST {
            let hash = hash_of(value);
            if !self.different.contains(&hash) {
                self.different.push(hash);
            }
        }
    }

    /// Whether a few values come back again and again.
    pub(crate) fn is_few(&self) -> bool {
        (1..=Self::MOST).contains(&self.different.len())
            && self.values >= 2 * self.different.len() as u64
    }
}

/// What is known about values that differ only by what the server ignores.
#[derive(Debug)]
pub(crate) enum Spellings {
    /// They cannot come apart.
    Same,
    Counting(HashMap<u64, u64>),
    /// Two of them did.
    Apart,
    /// There were too many values to say it.
    Unsure,
}

/// A hash that means nothing outside this run.
fn hash_of(bytes: &[u8]) -> u64 {
    static STATE: LazyLock<RandomState> = LazyLock::new(RandomState::new);
    STATE.hash_one(bytes)
}

/// Makes capitals of the letters whose place says so.
fn write_capitals(text: &str, capitals: &[bool]) -> String {
    let mut capitals = capitals.iter();
    text.chars()
        .map(|letter| {
            if letter.is_ascii_alphabetic() && capitals.next() == Some(&true) {
                letter.to_ascii_uppercase()
            } else {
                letter
            }
        })
        .collect()
}

/// The parts of a text that decide what is invented for it.
struct Spelled {
    seed: String,
    /// For each letter whether it is a capital.
    capitals: Vec<bool>,
    /// How many spaces it ends with.
    spaces: usize,
    has_split_pair: bool,
}

/// What the member of a list is called after `text`.
pub(crate) fn renamed_member(place: usize) -> String {
    format!("value{}", place + 1)
}

fn value_with_sign(sign: &str, digits: &str) -> Result<i64, &'static str> {
    (sign.to_owned() + digits)
        .parse()
        .map_err(|_| "is too large for a time since 1970")
}

/// Writes text in quotes when the given value has them.
fn like(value: &Value, text: String) -> Value {
    match value {
        Value::Number(_) => Value::Number(text.into_bytes()),
        _ => Value::Text(text.into_bytes()),
    }
}

/// Whether the last digit of a number may become a zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Last {
    Any,
    NotZero,
}

/// Replaces the digits of a number. Zeros in front stay, and the digit after
/// them does not become a zero.
fn permute_digits(text: &str, last: Last, scope: &Scope, same: Same) -> String {
    let first = text.find(|character: char| matches!(character, '1'..='9'));
    let Some(first) = first else {
        return text.to_owned();
    };
    let (start, rest) = text.split_at(first);
    start.to_owned() + &permute_from(rest, 1, last, scope, same)
}

/// Replaces all digits, zeros in front as well. A digit can stay what it is.
fn permute_all(text: &str, last: Last, scope: &Scope) -> String {
    permute_from(text, 0, last, scope, Same::ByChance)
}

/// Replaces all digits by others, the first by one that is not below `lowest`.
fn permute_from(text: &str, lowest: u32, last: Last, scope: &Scope, same: Same) -> String {
    let mut digits: Vec<u32> = text
        .chars()
        .filter_map(|character| character.to_digit(10))
        .collect();
    if digits.is_empty() {
        return text.to_owned();
    }
    let mut radix = vec![10; digits.len()];
    digits[0] -= lowest;
    radix[0] -= lowest;
    let end = digits.len() - 1;
    let shift = u32::from(last == Last::NotZero && end > 0 && digits[end] != 0);
    digits[end] -= shift;
    radix[end] -= shift;
    let context: &[u8] = if shift == 0 { b"digits" } else { b"fraction" };
    scope.permute_with(&mut digits, &radix, context, same);
    digits[end] += shift;
    digits[0] += lowest;
    let mut digits = digits.into_iter();
    text.chars()
        .map(|character| {
            if character.is_ascii_digit() {
                char::from_digit(digits.next().unwrap_or(0), 10).unwrap_or('0')
            } else {
                character
            }
        })
        .collect()
}

/// Whether a text is a UUID or a hash. Those stay what they are.
fn is_hexadecimal(text: &str) -> bool {
    let digits = text.bytes().filter(u8::is_ascii_hexdigit).count();
    if !HEXADECIMAL_LENGTHS.contains(&digits) {
        return false;
    }
    let has_both = text.contains(|character: char| character.is_ascii_uppercase())
        && text.contains(|character: char| character.is_ascii_lowercase());
    let is_uuid = text.len() == 36
        && digits == 32
        && [8, 13, 18, 23]
            .iter()
            .all(|place| text.as_bytes()[*place] == b'-');
    !has_both && (text.len() == digits || is_uuid)
}
