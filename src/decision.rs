//! What a plan says about one column.

use crate::detect::Finding;
use crate::name::{self, ColumnName};
use crate::secret::Same;
use crate::shape::Shape;

/// How values are replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Mask {
    Null,
    Empty,
    Text,
    Name,
    FirstName,
    LastName,
    Email,
    Phone,
    Iban,
    Ip,
    Number,
    Code,
    Date,
    Random,
    /// The same as `Number` and `Code`, but a value can stay what it is.
    NumberOrSame,
    CodeOrSame,
}

pub(crate) const MASKS: &[(&str, Mask)] = &[
    ("null", Mask::Null),
    ("empty", Mask::Empty),
    ("text", Mask::Text),
    ("name", Mask::Name),
    ("first-name", Mask::FirstName),
    ("last-name", Mask::LastName),
    ("email", Mask::Email),
    ("phone", Mask::Phone),
    ("iban", Mask::Iban),
    ("ip", Mask::Ip),
    ("number", Mask::Number),
    ("code", Mask::Code),
    ("date", Mask::Date),
    ("random", Mask::Random),
    ("number or same", Mask::NumberOrSame),
    ("code or same", Mask::CodeOrSame),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Decision {
    /// Copy the values, although they look like these kinds of data.
    Keep(Vec<Finding>),
    Mask(Mask),
    /// Do what is done with another column, so that both stay equal.
    Follow(ColumnName),
    /// The server computes the value again.
    Computed,
    Undecided,
}

impl Mask {
    pub(crate) fn word(self) -> &'static str {
        MASKS
            .iter()
            .find(|(_, mask)| *mask == self)
            .map_or("", |(word, _)| word)
    }

    /// The mask without what it says about values that stay.
    pub(crate) fn parts(self) -> (Self, Same) {
        match self {
            Self::NumberOrSame => (Self::Number, Same::ByChance),
            Self::CodeOrSame => (Self::Code, Same::ByChance),
            _ => (self, Same::Never),
        }
    }

    /// Whether two different values never become the same one.
    pub(crate) fn is_distinct(self) -> bool {
        matches!(
            self.parts().0,
            Self::Null
                | Self::Text
                | Self::Email
                | Self::Iban
                | Self::Ip
                | Self::Number
                | Self::Code
                | Self::Date
        )
    }

    /// Whether equal values become equal in all columns with this mask, also
    /// when they do not follow each other.
    pub(crate) fn is_shared(self) -> bool {
        !matches!(
            self.parts().0,
            Self::Number | Self::Code | Self::Date | Self::Random | Self::Null | Self::Empty
        )
    }

    /// Says what is wrong with this mask for a type.
    pub(crate) fn misfit(self, shape: &Shape) -> Option<&'static str> {
        let plain = self.parts().0;
        let (fits, instead) = match shape {
            Shape::Integer { most, .. } => (
                matches!(plain, Self::Number | Self::Random)
                    || (self == Self::Date && *most >= 0x7FFF_FFFF),
                "number, or for a time since 1970 date, or for 0 and 1 random",
            ),
            Shape::Decimal | Shape::Float { .. } => (plain == Self::Number, "number"),
            Shape::Bit(_) => (self == Self::Random, "random"),
            Shape::Date | Shape::DateTime | Shape::Timestamp | Shape::Time | Shape::Year => {
                (self == Self::Date, "date")
            }
            Shape::Text(_) => (self != Self::Random, ""),
            Shape::Binary(_) => (self != Self::Random && self != Self::CodeOrSame, ""),
            Shape::Enum(_) | Shape::Set(_) => (
                matches!(self, Self::Text | Self::Random),
                "random, or text to rename the values",
            ),
            Shape::Json => (
                self == Self::Text,
                "text, or a table with a decision for each path",
            ),
            Shape::Geometry(_) | Shape::Vector | Shape::Unknown => (false, "null or empty"),
            Shape::Uuid => (self == Self::Code, "code"),
            Shape::Inet4 | Shape::Inet6 => (self == Self::Ip, "ip"),
        };
        let is_blank = self == Self::Null || (self == Self::Empty && *shape != Shape::Unknown);
        (!fits && !is_blank).then_some(instead)
    }
}

/// The mask that fits a type when nothing is known about the values.
pub(crate) fn fitting(shape: &Shape, is_unique: bool) -> Mask {
    const SHORT: u64 = 15;
    match shape {
        Shape::Integer { is_flag: true, .. } | Shape::Bit(_) if !is_unique => Mask::Random,
        Shape::Integer { .. } | Shape::Decimal | Shape::Float { .. } | Shape::Bit(_) => {
            Mask::Number
        }
        Shape::Date | Shape::DateTime | Shape::Timestamp | Shape::Time | Shape::Year => Mask::Date,
        Shape::Text(most) if is_unique || *most < SHORT => Mask::Code,
        Shape::Text(_) | Shape::Enum(_) | Shape::Set(_) => Mask::Text,
        Shape::Binary(_) | Shape::Uuid => Mask::Code,
        Shape::Json | Shape::Geometry(_) | Shape::Vector => Mask::Empty,
        Shape::Inet4 | Shape::Inet6 => Mask::Ip,
        Shape::Unknown => Mask::Null,
    }
}

impl Decision {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let mut words = text.split_ascii_whitespace();
        match words.next() {
            Some("keep") => words
                .map(|word| {
                    Finding::parse(word).ok_or_else(|| {
                        format!(
                            "keep can be followed by {}, not by {word:?}",
                            Finding::words()
                        )
                    })
                })
                .collect::<Result<_, _>>()
                .map(Self::Keep),
            Some("follow") => {
                let rest = text.trim_start()["follow".len()..].trim();
                name::parse_column(rest)
                    .map(Self::Follow)
                    .ok_or_else(|| "write follow table.column".to_owned())
            }
            Some("computed") if words.next().is_none() => Ok(Self::Computed),
            Some("DECIDE") => Ok(Self::Undecided),
            _ => {
                let words: Vec<&str> = text.split_ascii_whitespace().collect();
                let words = words.join(" ");
                let known = MASKS.iter().find(|(known, _)| *known == words);
                known.map(|(_, mask)| Self::Mask(*mask)).ok_or_else(unknown)
            }
        }
    }
}

fn unknown() -> String {
    let words: Vec<&str> = MASKS.iter().map(|(word, _)| *word).collect();
    format!(
        "a decision is keep, follow table.column, {}",
        words.join(", ")
    )
}
