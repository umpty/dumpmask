//! Recognizes kinds of data in values. It says what it sees and never that
//! there is nothing.

use memchr::memchr_iter;

/// A kind of data that points to a person, or that hides what it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Finding {
    Email,
    Phone,
    Iban,
    Card,
    Json,
    Php,
    Binary,
}

const FINDINGS: &[(Finding, &str, &str)] = &[
    (Finding::Email, "email", "mail addresses"),
    (Finding::Phone, "phone", "phone numbers"),
    (Finding::Iban, "iban", "bank accounts"),
    (Finding::Card, "card", "card numbers"),
    (Finding::Json, "json", "JSON"),
    (Finding::Php, "php", "serialized PHP"),
    (Finding::Binary, "binary", "binary data that is not read"),
];

/// Country codes with the length of their bank accounts.
const IBAN_LENGTHS: &str = "AD24AE23AL28AT20AZ28BA20BE16BG22BH22BR29BY28CH21CR22CY28CZ24DE22\
DK18DO28EE20EG29ES24FI18FO18FR27GB22GE22GI23GL18GR27GT28HR21HU28IE22IL23IQ23IS26IT27JO30KW30\
KZ20LB28LC32LI21LT20LU20LV21LY25MC27MD24ME22MK19MR27MT31MU30NL18NO15PK24PL28PS29PT25QA29RO24\
RS22SA24SC31SD18SE24SI19SK24SM27ST25SV28TL23TN24TR26UA29VA22VG24XK20";
const SHORTEST_IBAN: usize = 15;
const LONGEST_IBAN: usize = 34;

impl Finding {
    pub(crate) fn parse(word: &str) -> Option<Self> {
        let found = FINDINGS.iter().find(|(_, known, _)| *known == word);
        found.map(|(finding, _, _)| *finding)
    }

    fn entry(self) -> &'static (Self, &'static str, &'static str) {
        FINDINGS
            .iter()
            .find(|(finding, _, _)| *finding == self)
            .unwrap_or(&FINDINGS[0])
    }

    pub(crate) fn word(self) -> &'static str {
        self.entry().1
    }

    pub(crate) fn description(self) -> &'static str {
        self.entry().2
    }

    pub(crate) fn words() -> String {
        let words: Vec<&str> = FINDINGS.iter().map(|(_, word, _)| *word).collect();
        words.join(", ")
    }
}

/// Everything recognized anywhere in a value.
pub(crate) fn scan(value: &[u8]) -> Vec<Finding> {
    let mut found = scan_plain(value);
    if found.is_empty()
        && let Some(inner) = decode_base64(value)
    {
        found = scan_plain(&inner);
        found.retain(|finding| *finding != Finding::Binary);
    }
    found
}

fn scan_plain(value: &[u8]) -> Vec<Finding> {
    let mut found = vec![];
    if value.len() < 4 {
        if is_binary(value) {
            found.push(Finding::Binary);
        }
        return found;
    }
    if contains_email(value) {
        found.push(Finding::Email);
    }
    if contains_phone(value) {
        found.push(Finding::Phone);
    }
    if contains_iban(value) {
        found.push(Finding::Iban);
    }
    if is_card(value) {
        found.push(Finding::Card);
    }
    if is_json(value) {
        found.push(Finding::Json);
    }
    if is_php(value) {
        found.push(Finding::Php);
    }
    if is_binary(value) {
        found.push(Finding::Binary);
    }
    found
}

fn is_local(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(byte, b'.' | b'_' | b'%' | b'+' | b'-' | b'\'')
        || byte >= 0x80
}

fn is_domain(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-') || byte >= 0x80
}

/// The domain after an at sign that belongs to a mail address.
fn domain_at(value: &[u8], at: usize) -> Option<&[u8]> {
    if at == 0 || !is_local(value[at - 1]) {
        return None;
    }
    let rest = &value[at + 1..];
    let end = rest
        .iter()
        .position(|byte| !is_domain(*byte))
        .unwrap_or(rest.len());
    let domain = rest[..end].trim_ascii_end();
    let domain = domain.strip_suffix(b".").unwrap_or(domain);
    let point = domain.iter().rposition(|byte| *byte == b'.')?;
    let last = &domain[point + 1..];
    let is_top = last.len() >= 2 && last.iter().all(|byte| !byte.is_ascii_digit());
    (point > 0 && is_top).then_some(domain)
}

/// Whether a domain is reserved for examples, so that nobody gets mail there.
fn is_reserved(domain: &[u8]) -> bool {
    let domain = domain.to_ascii_lowercase();
    [
        "example.com",
        "example.org",
        "example.net",
        ".example",
        ".invalid",
        ".test",
    ]
    .iter()
    .any(|reserved| domain.ends_with(reserved.as_bytes()))
}

fn contains_email(value: &[u8]) -> bool {
    memchr_iter(b'@', value)
        .any(|at| domain_at(value, at).is_some_and(|domain| !is_reserved(domain)))
}

pub(crate) fn is_email(value: &[u8]) -> bool {
    let value = value.trim_ascii();
    let mut signs = memchr_iter(b'@', value);
    let (Some(at), None) = (signs.next(), signs.next()) else {
        return false;
    };
    value[..at].iter().all(|byte| is_local(*byte))
        && domain_at(value, at).is_some_and(|domain| domain.len() == value.len() - at - 1)
}

fn is_separator(byte: u8) -> bool {
    matches!(byte, b' ' | b'-' | b'.' | b'(' | b')' | b'/')
}

fn contains_phone(value: &[u8]) -> bool {
    memchr_iter(b'+', value).any(|plus| {
        let is_start = plus == 0 || !value[plus - 1].is_ascii_alphanumeric();
        let rest = &value[plus + 1..];
        let end = rest
            .iter()
            .position(|byte| !(byte.is_ascii_digit() || is_separator(*byte)))
            .unwrap_or(rest.len());
        let digits = rest[..end].iter().filter(|byte| byte.is_ascii_digit());
        is_start
            && rest.first().is_some_and(u8::is_ascii_digit)
            && (9..=15).contains(&digits.count())
            && !rest.starts_with(b"999")
    })
}

/// Whether the whole value can be a phone number.
pub(crate) fn is_phone(value: &[u8]) -> bool {
    let value = value.trim_ascii();
    let is_formatted = value.iter().enumerate().all(|(at, byte)| {
        byte.is_ascii_digit() || is_separator(*byte) || (at == 0 && *byte == b'+')
    });
    let digits = value.iter().filter(|byte| byte.is_ascii_digit()).count();
    let is_international = value.first() == Some(&b'+') && (8..=15).contains(&digits);
    is_formatted && (is_international || is_local_phone(value))
}

/// Whether some digits are a phone number without the code of a country. They
/// start with one zero, or with two and that code.
fn is_local_phone(value: &[u8]) -> bool {
    let digits: Vec<u8> = value.iter().copied().filter(u8::is_ascii_digit).collect();
    let is_number = match digits[..] {
        [b'0', b'0', b'1'..=b'9', ..] => (11..=15).contains(&digits.len()),
        [b'0', b'1'..=b'9', ..] => (9..=11).contains(&digits.len()),
        _ => false,
    };
    let mut separators = value.iter().filter(|byte| is_separator(**byte));
    let is_decimal = separators.next() == Some(&b'.') && separators.next().is_none();
    is_number && !is_decimal
}

/// Whether a phone number without the code of a country stands in a text.
pub(crate) fn contains_local_phone(value: &[u8]) -> bool {
    let mut rest = value;
    while let Some(start) = rest.iter().position(|byte| matches!(byte, b'0' | b'(')) {
        let is_start = start == 0
            || !(rest[start - 1].is_ascii_alphanumeric() || b".,-/:+".contains(&rest[start - 1]));
        let part = &rest[start..];
        let end = part
            .iter()
            .position(|byte| !(byte.is_ascii_digit() || is_separator(*byte)))
            .unwrap_or(part.len());
        let number = part[..end].trim_ascii_end();
        let is_end = part
            .get(number.len())
            .is_none_or(|byte| !byte.is_ascii_alphanumeric() && *byte != b':');
        if is_start && is_end && is_local_phone(number) {
            return true;
        }
        rest = &part[end.max(1)..];
    }
    false
}

fn iban_length(country: &[u8]) -> Option<usize> {
    IBAN_LENGTHS
        .as_bytes()
        .chunks(4)
        .find(|entry| entry[..2] == *country)
        .and_then(|entry| std::str::from_utf8(&entry[2..]).ok()?.parse().ok())
}

fn contains_iban(value: &[u8]) -> bool {
    if value.len() < SHORTEST_IBAN {
        return false;
    }
    let mut before = b' ';
    for (at, window) in value.windows(4).enumerate() {
        let is_country = window[..2].iter().all(u8::is_ascii_uppercase)
            || window[..2].iter().all(u8::is_ascii_lowercase);
        let is_start = is_country
            && window[2..].iter().all(u8::is_ascii_digit)
            && !before.is_ascii_alphanumeric();
        before = window[0];
        let Some(length) = is_start
            .then(|| iban_length(&window[..2].to_ascii_uppercase()))
            .flatten()
        else {
            continue;
        };
        let mut account = Vec::with_capacity(LONGEST_IBAN);
        let mut rest = value[at..].iter().peekable();
        while account.len() < length {
            match rest.next() {
                Some(b' ') => {}
                Some(byte) if byte.is_ascii_alphanumeric() => {
                    account.push(byte.to_ascii_uppercase());
                }
                _ => break,
            }
        }
        let is_end = rest.next().is_none_or(|byte| !byte.is_ascii_alphanumeric());
        if account.len() == length && is_end && iban_remainder(&account) == 1 {
            return true;
        }
    }
    false
}

/// Whether the whole value is a valid bank account.
pub(crate) fn is_iban(value: &[u8]) -> bool {
    let account: Vec<u8> = value
        .iter()
        .filter(|byte| **byte != b' ')
        .map(u8::to_ascii_uppercase)
        .collect();
    account.len() >= SHORTEST_IBAN
        && account.iter().all(u8::is_ascii_alphanumeric)
        && iban_length(&account[..2]) == Some(account.len())
        && iban_remainder(&account) == 1
}

/// The remainder that is 1 for a valid account.
pub(crate) fn iban_remainder(account: &[u8]) -> u32 {
    let turned = account[4..].iter().chain(&account[..4]);
    turned.fold(0, |rest, byte| match byte {
        b'0'..=b'9' => (rest * 10 + u32::from(byte - b'0')) % 97,
        letter => (rest * 100 + u32::from(letter.wrapping_sub(b'A')) + 10) % 97,
    })
}

/// Whether the whole value can be a card number, also by its check digit.
pub(crate) fn is_card(value: &[u8]) -> bool {
    if value.len() > 24 || !matches!(value.first(), Some(b'3'..=b'6')) {
        return false;
    }
    let mut digits = Vec::with_capacity(19);
    for byte in value {
        match byte {
            b'0'..=b'9' => digits.push(u32::from(byte - b'0')),
            b' ' | b'-' => {}
            _ => return false,
        }
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(place, digit)| match (place % 2, digit * 2) {
            (0, _) => *digit,
            (_, double) if double > 9 => double - 9,
            (_, double) => double,
        })
        .sum();
    (14..=19).contains(&digits.len()) && sum.is_multiple_of(10)
}

/// Whether nine digits pass the check of a Dutch citizen service number.
pub(crate) fn is_national_number(value: &[u8]) -> bool {
    if value.len() != 9 || !value.iter().all(u8::is_ascii_digit) || value == b"000000000" {
        return false;
    }
    let sum: i32 = value
        .iter()
        .zip([9, 8, 7, 6, 5, 4, 3, 2, -1])
        .map(|(digit, weight)| i32::from(digit - b'0') * weight)
        .sum();
    sum % 11 == 0
}

pub(crate) fn is_ip(value: &[u8]) -> bool {
    std::str::from_utf8(value).is_ok_and(|text| text.parse::<std::net::IpAddr>().is_ok())
}

/// Whether the value is a JSON object or list with something in it.
pub(crate) fn is_json(value: &[u8]) -> bool {
    let value = value.trim_ascii();
    if !matches!(
        (value.first(), value.last()),
        (Some(b'{'), Some(b'}')) | (Some(b'['), Some(b']'))
    ) {
        return false;
    }
    if value[1..value.len() - 1].trim_ascii().is_empty() {
        return false;
    }
    match serde_json::from_slice::<serde::de::IgnoredAny>(value) {
        Ok(_) => true,
        // Too deep to read is no reason to call it harmless.
        Err(error) => error.to_string().starts_with("recursion limit"),
    }
}

/// Whether the value starts as serialized PHP does, or as a session of PHP,
/// which has a name and a bar in front.
pub(crate) fn is_php(value: &[u8]) -> bool {
    let bar = value.iter().position(|byte| *byte == b'|');
    is_serialized(value) || bar.is_some_and(|bar| is_serialized(&value[bar + 1..]))
}

fn is_serialized(value: &[u8]) -> bool {
    let value = value.trim_ascii_start();
    let (Some(kind), Some(b':')) = (value.first(), value.get(1)) else {
        return false;
    };
    if !matches!(kind, b'a' | b'O' | b'C' | b's' | b'E') {
        return false;
    }
    let rest = &value[2..];
    let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let opens = match kind {
        b'a' => b'{',
        _ => b'"',
    };
    digits > 0 && rest.get(digits) == Some(&b':') && rest.get(digits + 1) == Some(&opens)
}

pub(crate) fn is_binary(value: &[u8]) -> bool {
    value
        .iter()
        .any(|byte| *byte < 9 || (14..=26).contains(byte) || (28..32).contains(byte))
}

/// The text inside base64, when it is text.
fn decode_base64(value: &[u8]) -> Option<Vec<u8>> {
    if value.len() < 16 || value.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(value.len() * 3 / 4);
    let (mut bits, mut count) = (0_u32, 0);
    for byte in value {
        let six = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' => continue,
            _ => return None,
        };
        bits = bits << 6 | u32::from(six);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count).to_le_bytes()[0]);
        }
    }
    (std::str::from_utf8(&out).is_ok() && !is_binary(&out)).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_points_to_a_person() {
        for (value, finding) in [
            ("mail j.doe+x@corp-mail.co.uk now", Finding::Email),
            ("<JAN@CORP.NL>", Finding::Email),
            ("call +31 6 12 34 56 78", Finding::Phone),
            ("(+1) x +1-202-555-0143", Finding::Phone),
            ("to NL91 ABNA 0417 1643 00, please", Finding::Iban),
            ("DE89370400440532013000", Finding::Iban),
            ("nl91 abna 0417 1643 00", Finding::Iban),
            ("4111 1111 1111 1111", Finding::Card),
            ("{\"a\": [1]}", Finding::Json),
            ("a:1:{s:5:\"email\";s:1:\"x\";}", Finding::Php),
            ("O:8:\"stdClass\":0:{}", Finding::Php),
            ("user|a:1:{i:0;s:3:\"Jan\";}", Finding::Php),
            (&("[".repeat(300) + &"]".repeat(300)), Finding::Json),
            ("a\u{0}b", Finding::Binary),
            ("eyJlbWFpbCI6ImpAZG9lLm5sIn0=", Finding::Json),
        ] {
            assert!(scan(value.as_bytes()).contains(&finding), "{value}");
        }
    }

    #[test]
    fn leaves_ordinary_values_alone() {
        for value in [
            "",
            "abc",
            "active",
            "user@example.com",
            "a@b",
            "@media screen.css",
            "2024-01-01 10:00:00+00:00",
            "+99912345678901",
            "d41d8cd98f00b204e9800998ecf8427e",
            "NL12ABCD",
            "DE00370400440532013000",
            "{}",
            "[]",
            "{not json}",
            "a:b:c",
            "4111 1111 1111 1112",
            "Zm9vYmFyYmF6cXV4Zm9v",
        ] {
            assert_eq!(scan(value.as_bytes()), vec![], "{value}");
        }
    }

    #[test]
    fn recognizes_whole_values() {
        assert!(is_email(b"a@b.nl") && !is_email(b"to a@b.nl") && !is_email(b"a@b.nl, c@d.nl"));
        for number in [
            "0612345678",
            "06-12345678",
            "(020) 123 4567",
            "020 1234567",
            "0031612345678",
        ] {
            assert!(is_phone(number.as_bytes()), "{number}");
            let text = format!("bel {number}, na zessen");
            assert!(contains_local_phone(text.as_bytes()), "{text}");
        }
        for other in [
            "12345678",
            "06 call me",
            "00012345678",
            "01-02-2024",
            "0.123456789",
            "2024-01-02 03:04:05",
            "10.0.0.1",
        ] {
            assert!(!is_phone(other.as_bytes()), "{other}");
            assert!(!contains_local_phone(other.as_bytes()), "{other}");
        }
        assert!(is_iban(b"nl91abna0417164300") && !is_iban(b"NL92ABNA0417164300"));
        assert!(is_national_number(b"111222333") && !is_national_number(b"111222334"));
        assert!(is_ip(b"::1") && is_ip(b"10.0.0.1") && !is_ip(b"10.0.0.300"));
    }
}
