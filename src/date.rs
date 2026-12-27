//! Moves dates and times to others nearby. No two get the same one.

use crate::secret::Scope;

const DAY: i64 = 86_400;
/// A date stays within its own block of this many days.
const BLOCK: i64 = 365;
const YEAR_BLOCK: i64 = 5;
const FIRST_YEAR: i64 = 1901;
const LONGEST_TIME: i64 = 838 * 3600 + 3599;
/// Seconds since 1970 of the last moment of a `TIMESTAMP`, in MySQL and in
/// newer MariaDB.
const LAST_TIMESTAMPS: [i64; 2] = [2_147_483_647, 4_294_967_295];
/// The start of the year 1 and the end of the year 9999.
const FIRST_SECOND: i64 = -62_135_596_800;
const LAST_SECOND: i64 = 253_402_300_799;
/// Numbers from here on count milliseconds.
const MILLISECONDS: i64 = 100_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Range {
    Any,
    Timestamp,
}

/// Moves a date, a date with a time, a time or a year, written as the server
/// does. Returns `None` when it is none of these.
pub(crate) fn shift(text: &str, range: Range, scope: &Scope) -> Option<String> {
    if !text.is_ascii() {
        return None;
    }
    if text.len() == 4 {
        let year = digits(text)?;
        return Some(format!("{:04}", shift_year(year, scope)));
    }
    let is_date = text.len() >= 10 && &text[4..5] == "-";
    if !is_date {
        return shift_time(text, scope);
    }
    let (date, rest) = text.split_at(10);
    let (year, month, day) = (
        digits(&date[..4])?,
        digits(&date[5..7])?,
        digits(&date[8..])?,
    );
    if &date[7..8] != "-" || month > 12 || day > days_in(year, month) {
        return None;
    }
    let clock = match rest.as_bytes().first() {
        None => None,
        Some(b' ' | b'T') => Some(Clock::parse(&rest[1..])?),
        Some(_) => return None,
    };
    if month == 0 || day == 0 {
        // Servers accept these for a date of which only a part is known.
        let year = if year == 0 {
            0
        } else {
            shift_year(year, scope)
        };
        return Some(format!("{year:04}-{month:02}-{day:02}{rest}"));
    }
    let separator = rest.get(..1).unwrap_or_default();
    let midnight = days_from_civil(year, month, day) * DAY;
    let seconds = clock.as_ref().map_or(0, |clock| clock.seconds);
    let limit = match range {
        Range::Any if year == 0 => (i64::MIN, i64::MAX),
        Range::Any => (FIRST_SECOND, LAST_SECOND),
        Range::Timestamp if midnight + seconds <= LAST_TIMESTAMPS[0] => (1, LAST_TIMESTAMPS[0]),
        Range::Timestamp => (1, LAST_TIMESTAMPS[1]),
    };
    let moved = move_seconds(midnight + seconds, limit, scope);
    let (year, month, day) = civil_from_days(moved.div_euclid(DAY));
    let time = clock.map_or(String::new(), |clock| {
        clock.with(moved.rem_euclid(DAY), scope)
    });
    Some(format!("{year:04}-{month:02}-{day:02}{separator}{time}"))
}

/// Moves a number of seconds or milliseconds since 1970. Zero stays.
pub(crate) fn shift_number(number: i64, limit: i64, scope: &Scope) -> i64 {
    if number == 0 {
        return 0;
    }
    if number.abs() >= MILLISECONDS {
        let within = (i64::MIN / 1000, limit / 1000 - 1);
        let seconds = move_seconds(number.div_euclid(1000), within, scope);
        let mut digits = [u32::try_from(number.rem_euclid(1000)).unwrap_or(0)];
        scope.permute(&mut digits, &[1000], b"milliseconds");
        return seconds * 1000 + i64::from(digits[0]);
    }
    // Zero means that there is no date, so nothing else becomes zero.
    let least = if number > 0 { 1 } else { i64::MIN };
    let most = if number > 0 { limit } else { -1 };
    move_seconds(number, (least, most), scope)
}

/// Repeats the permutation until the result is allowed. The start is allowed,
/// so this ends, and no two starts end at the same place.
fn move_seconds(seconds: i64, limit: (i64, i64), scope: &Scope) -> i64 {
    let mut moved = seconds;
    loop {
        let day = moved.div_euclid(DAY);
        let block = day.div_euclid(BLOCK);
        let mut place = u32::try_from(day.rem_euclid(BLOCK)).unwrap_or(0);
        loop {
            let mut digits = [place / 20, place % 20];
            scope.permute(&mut digits, &[20, 20], &block.to_le_bytes());
            place = digits[0] * 20 + digits[1];
            if i64::from(place) < BLOCK {
                break;
            }
        }
        let new_day = block * BLOCK + i64::from(place);
        let mut second = moved.rem_euclid(DAY);
        // Midnight stays, because it mostly means that there is no time.
        if second != 0 {
            second = permute_second(second, new_day, scope);
            while second == 0 {
                second = permute_second(second, new_day, scope);
            }
        }
        moved = new_day * DAY + second;
        if (limit.0..=limit.1).contains(&moved) {
            return moved;
        }
    }
}

fn permute_second(second: i64, context: i64, scope: &Scope) -> i64 {
    let second = u32::try_from(second).unwrap_or(0);
    let mut digits = [second / 360, second % 360];
    scope.permute(&mut digits, &[240, 360], &context.to_le_bytes());
    i64::from(digits[0] * 360 + digits[1])
}

fn shift_year(year: i64, scope: &Scope) -> i64 {
    if year == 0 {
        return 0;
    }
    let block = (year - FIRST_YEAR).div_euclid(YEAR_BLOCK);
    let mut place = [u32::try_from((year - FIRST_YEAR).rem_euclid(YEAR_BLOCK)).unwrap_or(0)];
    scope.permute(&mut place, &[5], &block.to_le_bytes());
    FIRST_YEAR + block * YEAR_BLOCK + i64::from(place[0])
}

fn shift_time(text: &str, scope: &Scope) -> Option<String> {
    let (sign, rest) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text),
    };
    let clock = Clock::parse(rest)?;
    if clock.seconds > LONGEST_TIME {
        return None;
    }
    if clock.seconds == 0 {
        return Some(sign.to_owned() + &clock.with(0, scope));
    }
    let mut moved = clock.seconds;
    loop {
        let days = moved.div_euclid(DAY);
        moved = days * DAY + permute_second(moved.rem_euclid(DAY), days, scope);
        if (1..=LONGEST_TIME).contains(&moved) {
            return Some(sign.to_owned() + &clock.with(moved, scope));
        }
    }
}

struct Clock<'a> {
    seconds: i64,
    fraction: &'a str,
}

impl<'a> Clock<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let (clock, fraction) = text.split_once('.').unwrap_or((text, ""));
        let mut parts = clock.split(':');
        let (hours, minutes, seconds) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some()
            || !(2..=3).contains(&hours.len())
            || !fraction.bytes().all(is_digit)
        {
            return None;
        }
        let (hours, minutes, seconds) = (digits(hours)?, digits(minutes)?, digits(seconds)?);
        (minutes < 60 && seconds < 60).then_some(Self {
            seconds: hours * 3600 + minutes * 60 + seconds,
            fraction,
        })
    }

    /// Writes another time with as many digits after the point.
    fn with(&self, seconds: i64, scope: &Scope) -> String {
        let mut text = format!(
            "{:02}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        );
        if !self.fraction.is_empty() {
            let mut digits: Vec<u32> = self
                .fraction
                .bytes()
                .map(|digit| u32::from(digit - b'0'))
                .collect();
            let radix = vec![10; digits.len()];
            // No fraction stays none, and no other one becomes none.
            if digits.iter().any(|digit| *digit != 0) {
                scope.permute(&mut digits, &radix, b"fraction");
                while digits.iter().all(|digit| *digit == 0) {
                    scope.permute(&mut digits, &radix, b"fraction");
                }
            }
            text.push('.');
            text.extend(
                digits
                    .iter()
                    .filter_map(|digit| char::from_digit(*digit, 10)),
            );
        }
        text
    }
}

fn is_digit(byte: u8) -> bool {
    byte.is_ascii_digit()
}

fn digits(text: &str) -> Option<i64> {
    let is_number = !text.is_empty() && text.bytes().all(is_digit);
    is_number.then(|| text.parse().ok()).flatten()
}

fn days_in(year: i64, month: i64) -> i64 {
    let is_leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    match month {
        2 if is_leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01, after Howard Hinnant's public description.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = (shifted_month + 2) % 12 + 1;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::secret::Key;

    fn scope() -> Scope {
        Key::derived_from(b"a secret of a test").scope("date")
    }

    #[test]
    fn converts_days_both_ways() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 2, 29), 11_016);
        for days in (-800_000..3_000_000).step_by(17) {
            let (year, month, day) = civil_from_days(days);
            assert_eq!(days_from_civil(year, month, day), days);
        }
    }

    #[test]
    fn moves_every_day_to_another_place_of_its_own() {
        let mut seen = HashSet::new();
        for days in 0..4000 {
            let (year, month, day) = civil_from_days(days);
            let date = format!("{year:04}-{month:02}-{day:02}");
            let moved = shift(&date, Range::Any, &scope()).unwrap();
            assert_ne!(moved, date);
            let (year, month, day) = (&moved[..4], &moved[5..7], &moved[8..]);
            let place = days_from_civil(
                year.parse().unwrap(),
                month.parse().unwrap(),
                day.parse().unwrap(),
            );
            assert!((place - days).abs() < BLOCK, "{date} {moved}");
            assert!(seen.insert(moved));
        }
    }

    #[test]
    fn keeps_the_shape_and_what_means_no_date() {
        for same in [
            "0000-00-00",
            "0000-00-00 00:00:00",
            "00:00:00",
            "00:00:00.00",
            "0000",
        ] {
            assert_eq!(shift(same, Range::Any, &scope()).as_deref(), Some(same));
        }
        for text in [
            "1980-02-03",
            "1980-00-00",
            "2024-02-29 11:12:13",
            "2024-02-29T11:12:13.123456",
            "9999-12-31 23:59:59",
            "0001-01-01",
            "-120:10:11.5",
            "838:59:59",
            "2155",
            "1901",
        ] {
            let moved = shift(text, Range::Any, &scope()).unwrap();
            assert_eq!(moved.len(), text.len(), "{text} {moved}");
            let shape =
                |text: &str| text.replace(|character: char| character.is_ascii_digit(), "0");
            assert_eq!(shape(&moved), shape(text));
        }
        let midnight = shift("2024-02-03 00:00:00", Range::Any, &scope()).unwrap();
        assert!(midnight.ends_with(" 00:00:00"));
        for wrong in [
            "",
            "x",
            "2024-13-01",
            "2024-01-01x",
            "2024-01-01 1",
            "1:2",
            "1:99:00",
            "2024/01/01",
        ] {
            assert_eq!(shift(wrong, Range::Any, &scope()), None, "{wrong}");
        }
    }

    #[test]
    fn stays_within_the_limits_of_a_timestamp() {
        for second in (1..60).chain(3500..3600) {
            let text = format!("1970-01-01 00:{:02}:{:02}", second / 60, second % 60);
            let moved = shift(&text, Range::Timestamp, &scope()).unwrap();
            assert!(moved.as_str() > "1970-01-01 00:00:00", "{moved}");
        }
        for day in 1..=18 {
            let moved = shift(
                &format!("2038-01-{day:02} 10:00:00"),
                Range::Timestamp,
                &scope(),
            )
            .unwrap();
            assert!(moved.as_str() <= "2038-01-19 03:14:07", "{moved}");
        }
    }

    #[test]
    fn moves_seconds_and_milliseconds() {
        let mut seen = HashSet::new();
        for number in 1_700_000_000..1_700_005_000 {
            let moved = shift_number(number, i64::from(i32::MAX), &scope());
            assert!((moved - number).abs() < BLOCK * DAY);
            assert!(seen.insert(moved));
        }
        let moved = shift_number(1_700_000_000_123, i64::MAX, &scope());
        assert!(
            (moved - 1_700_000_000_123).abs() < BLOCK * DAY * 1000 && moved != 1_700_000_000_123
        );
        assert_eq!(shift_number(0, 100, &scope()), 0);
        assert!(shift_number(-5, i64::from(i32::MAX), &scope()) < 0);
    }

    #[test]
    fn no_date_stays_under_any_key() {
        for number in 0..5000_u32 {
            let scope = Key::derived_from(&number.to_le_bytes()).scope("date");
            for date in ["1977-07-07", "2024-02-29 11:12:13"] {
                let moved = shift(date, Range::Any, &scope).unwrap();
                assert_ne!(moved[..10], date[..10], "{number}");
            }
        }
    }
}
