//! Turns one value into an invented one that fits its column.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::date::{self, Range};
use crate::decision::Mask;
use crate::detect;
use crate::json;
use crate::secret::{Dice, Scope};
use crate::shape::Shape;
use crate::value::Value;
use crate::words;

const EMAIL_DOMAIN: &str = "@example.com";
/// A country code that no country has.
const PHONE_START: &str = "+999";
const PHONE_DIGITS: std::ops::RangeInclusive<usize> = 6..=11;
/// Below this many characters two mail addresses are soon the same.
const SHORTEST_TAG: usize = 4;
/// Servers read numbers in JSON as doubles.
const JSON_EXPONENT: i32 = 308;
const HEXADECIMAL_LENGTHS: [usize; 3] = [32, 40, 64];

/// How exactly a column compares its values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Comparison {
    /// Case and accents make no difference.
    Folded,
    Exact,
}

pub(crate) struct Masker {
    pub(crate) mask: Mask,
    shape: Shape,
    scope: Scope,
    comparison: Comparison,
    /// Whether two different values may never become the same one.
    is_distinct: bool,
    rows: u64,
    /// The longest whole number that was replaced.
    pub(crate) most_digits: usize,
}

impl Masker {
    pub(crate) fn new(
        mask: Mask,
        shape: Shape,
        scope: Scope,
        comparison: Comparison,
        is_distinct: bool,
    ) -> Self {
        Self {
            mask,
            shape,
            scope,
            comparison,
            is_distinct,
            rows: 0,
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
            Mask::Email if self.is_distinct => (
                words::TAG_LENGTH + EMAIL_DOMAIN.len(),
                "is too short for email without clashes, use code",
            ),
            Mask::Email => (
                SHORTEST_TAG + EMAIL_DOMAIN.len(),
                "is too short for email, use code",
            ),
            Mask::Phone => (
                PHONE_START.len() + PHONE_DIGITS.end(),
                "is too short for phone, use code",
            ),
            Mask::Text if self.is_distinct => (
                words::TAG_LENGTH,
                "is too short for text without clashes, use code",
            ),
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
                if number == 0 {
                    return Ok(value.clone());
                }
                self.most_digits = self.most_digits.max(digits.len());
                Ok(like(
                    value,
                    sign.to_owned() + &self.permute_number(digits, number, limit),
                ))
            }
            Shape::Decimal => self.decimal(value, i32::MAX),
            Shape::Float { largest_exponent } => self.decimal(value, *largest_exponent),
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
            | Shape::Unknown => Ok(Value::Text(self.text(value.bytes()).into_bytes())),
        }
    }

    /// The default of a column, which is a value like any other. A random one
    /// says nothing about anybody and stays.
    pub(crate) fn apply_default(&mut self, value: &Value) -> Result<Value, &'static str> {
        if self.mask == Mask::Random {
            return Ok(value.clone());
        }
        self.apply(value)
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
        let moved = self.decimal(&Value::Number(text.into()), JSON_EXPONENT)?;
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
    fn permute_number(&self, digits: &str, number: u64, limit: u64) -> String {
        let mut moved = digits.to_owned();
        loop {
            moved = permute_digits(&moved, &self.scope);
            if number > limit || moved.parse::<u64>().is_ok_and(|moved| moved <= limit) {
                return moved;
            }
        }
    }

    fn decimal(&self, value: &Value, largest_exponent: i32) -> Result<Value, &'static str> {
        let wrong = "is not the number that its type asks for";
        let text = std::str::from_utf8(value.bytes()).map_err(|_| wrong)?;
        let (mantissa, exponent) = match text.find(['e', 'E']) {
            Some(at) => text.split_at(at),
            None => (text, ""),
        };
        let is_number = |character: char| character.is_ascii_digit() || "+-.".contains(character);
        if !mantissa.contains(|character: char| character.is_ascii_digit())
            || !mantissa.chars().all(is_number)
        {
            return Err(wrong);
        }
        let mut moved = permute_digits(mantissa, &self.scope);
        let power: i32 = if exponent.is_empty() {
            0
        } else {
            exponent[1..].parse().map_err(|_| wrong)?
        };
        if power >= largest_exponent
            && let Some(first) = moved.find(|character: char| matches!(character, '1'..='9'))
        {
            moved.replace_range(first..=first, "1");
        }
        Ok(like(value, moved + exponent))
    }

    fn member(&self, value: &[u8], members: &[Vec<u8>]) -> Result<Vec<u8>, &'static str> {
        if value.is_empty() {
            return Ok(vec![]);
        }
        let place = members
            .iter()
            .position(|member| member.eq_ignore_ascii_case(value))
            .ok_or("is not in the list of its type")?;
        if self.mask == Mask::Random {
            let sides = u32::try_from(members.len()).unwrap_or(1);
            return Ok(members[self.chance().below(sides) as usize].clone());
        }
        Ok(renamed_member(place).into_bytes())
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

    pub(crate) fn text(&self, value: &[u8]) -> String {
        if value.is_empty() {
            return String::new();
        }
        let seed = self.seed(value);
        let mut dice = self.scope.dice(&seed);
        match self.mask {
            Mask::Name => {
                self.fitting(words::first_name(&mut dice) + " " + &words::last_name(&mut dice))
            }
            Mask::FirstName => self.fitting(words::first_name(&mut dice)),
            Mask::LastName => self.fitting(words::last_name(&mut dice)),
            Mask::Email => {
                let length = (self.room() - EMAIL_DOMAIN.len()).min(words::TAG_LENGTH);
                words::tag(&mut dice, length) + EMAIL_DOMAIN
            }
            Mask::Phone => {
                let digits: Vec<u8> = value.iter().copied().filter(u8::is_ascii_digit).collect();
                let mut dice = self
                    .scope
                    .dice(if digits.is_empty() { &seed } else { &digits });
                let length = digits
                    .len()
                    .saturating_sub(3)
                    .clamp(*PHONE_DIGITS.start(), *PHONE_DIGITS.end());
                let digits = (0..length).filter_map(|_| char::from_digit(dice.below(10), 10));
                PHONE_START.chars().chain(digits).collect()
            }
            Mask::Iban if detect::is_iban(value) => self.account(value),
            Mask::Ip => match std::str::from_utf8(value).unwrap_or("").parse() {
                Ok(address) => self.address(address, &mut dice),
                Err(_) => self.code(value),
            },
            Mask::Date => std::str::from_utf8(value)
                .ok()
                .and_then(|text| date::shift(text, Range::Any, &self.scope))
                .unwrap_or_else(|| self.code(value)),
            Mask::Iban | Mask::Number | Mask::Code => self.code(value),
            _ => {
                let length = std::str::from_utf8(value)
                    .map_or(value.len(), |text| text.chars().count())
                    .min(self.room());
                let mut text = String::new();
                if self.is_distinct {
                    text = words::tag(&mut dice, words::TAG_LENGTH);
                }
                let length = length.max(text.len());
                words::fill(&mut text, length, &mut dice);
                text
            }
        }
    }

    fn fitting(&self, mut text: String) -> String {
        text.truncate(self.room());
        text
    }

    /// The bytes that decide the invented value. Values that the column calls
    /// equal have the same ones.
    fn seed(&self, value: &[u8]) -> Vec<u8> {
        let folded = fold(value);
        if self.comparison == Comparison::Exact && folded != value {
            return value.to_vec();
        }
        folded
    }

    /// Replaces letters by letters and digits by digits. Different values stay
    /// different.
    fn code(&self, value: &[u8]) -> String {
        let text: String = match std::str::from_utf8(value) {
            Ok(text) => text.to_owned(),
            Err(_) => value.iter().copied().map(char::from).collect(),
        };
        if text.bytes().all(|byte| byte.is_ascii_digit()) {
            return permute_digits(&text, &self.scope);
        }
        if is_hexadecimal(&text) {
            return self.hexadecimal(&text);
        }
        let mut letters = Vec::new();
        let (mut digits, mut radix, mut context) = (vec![], vec![], vec![]);
        for character in text.chars() {
            if let Some(digit) = character.to_digit(10) {
                digits.push(digit);
                radix.push(10);
                letters.push(b'0');
            } else if let Some(letter) = self.letter(character) {
                digits.push(u32::from(letter - b'a'));
                radix.push(26);
                letters.push(if character.is_uppercase() { b'A' } else { b'a' });
            } else if character.is_ascii() {
                letters.push(0);
                context.extend_from_slice(character.to_string().as_bytes());
            } else {
                letters.push(b'?');
                context.extend_from_slice(character.to_string().as_bytes());
            }
        }
        let mut dice = self.scope.dice(&self.seed(value));
        self.scope.permute(&mut digits, &radix, &context);
        let mut digits = digits.into_iter();
        text.chars()
            .zip(letters)
            .map(|(character, letter)| match letter {
                0 => character,
                b'?' => char::from(b'a' + dice.below(26).to_le_bytes()[0]),
                first => char::from(first + digits.next().unwrap_or(0).to_le_bytes()[0]),
            })
            .collect()
    }

    /// The plain letter that a character counts as.
    fn letter(&self, character: char) -> Option<u8> {
        if character.is_ascii_alphabetic() {
            return Some(character.to_ascii_lowercase() as u8);
        }
        if character.is_ascii() || self.comparison == Comparison::Exact {
            return None;
        }
        match fold(character.to_string().as_bytes())[..] {
            [letter] if letter.is_ascii_lowercase() => Some(letter),
            _ => None,
        }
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

    /// Invents a bank account of the same country with valid check digits.
    fn account(&self, value: &[u8]) -> String {
        let plain: Vec<u8> = value
            .iter()
            .filter(|byte| **byte != b' ')
            .map(u8::to_ascii_uppercase)
            .collect();
        let mut account = plain[..2].to_vec();
        account.extend_from_slice(b"00");
        account.extend_from_slice(self.code(&plain[4..]).as_bytes());
        let check = 98 - detect::iban_remainder(&account);
        account.splice(2..4, format!("{check:02}").into_bytes());
        let mut account = account.into_iter();
        value
            .iter()
            .map(|byte| match byte {
                b' ' => ' ',
                _ => char::from(account.next().unwrap_or(b'0')),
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

/// Replaces the digits of a number. Zeros in front stay, and the digit after
/// them does not become a zero.
fn permute_digits(text: &str, scope: &Scope) -> String {
    let first = text.find(|character: char| matches!(character, '1'..='9'));
    let Some(first) = first else {
        return text.to_owned();
    };
    let (start, rest) = text.split_at(first);
    let mut digits: Vec<u32> = rest
        .chars()
        .filter_map(|character| character.to_digit(10))
        .collect();
    let mut radix = vec![10; digits.len()];
    digits[0] -= 1;
    radix[0] = 9;
    scope.permute(&mut digits, &radix, b"digits");
    digits[0] += 1;
    let mut digits = digits.into_iter();
    let moved = rest.chars().map(|character| {
        if character.is_ascii_digit() {
            char::from_digit(digits.next().unwrap_or(0), 10).unwrap_or('0')
        } else {
            character
        }
    });
    start.chars().chain(moved).collect()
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

/// Removes what most collations ignore: case, accents and spaces at the end.
fn fold(value: &[u8]) -> Vec<u8> {
    if value.is_ascii() {
        let mut folded = value.to_ascii_lowercase();
        folded.truncate(folded.trim_ascii_end().len());
        return folded;
    }
    match std::str::from_utf8(value) {
        Ok(text) => text
            .trim_end_matches(' ')
            .nfkd()
            .filter(|character| !is_combining_mark(*character))
            .flat_map(char::to_lowercase)
            .collect::<String>()
            .into_bytes(),
        Err(_) => value.to_vec(),
    }
}
