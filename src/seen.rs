//! What a plan was made for. A plan says `keep` about a column of numbers, and
//! that is no answer for names that somebody puts there later.

use crate::shape::Shape;
use crate::table::Column;
use crate::value::Value;

const SALT_BYTES: usize = 16;
/// A mark tells one change in a million apart from none. It also confirms a
/// guess, so it only stands for what is copied or still has to be decided on.
const MARK_LENGTH: usize = 5;
/// A default with fewer letters says nothing about anybody.
const SHORT: usize = 2;

pub(crate) struct Salt([u8; 32]);

impl Salt {
    pub(crate) fn random() -> Result<(Self, String), getrandom::Error> {
        let mut bytes = [0; SALT_BYTES];
        getrandom::fill(&mut bytes)?;
        let text = blake3::hash(&bytes).to_hex();
        let text = text[..SALT_BYTES * 2].to_owned();
        Ok((Self::read(&text), text))
    }

    pub(crate) fn read(text: &str) -> Self {
        Self(blake3::derive_key(
            "umpty dumpmask 2026 marks in a plan",
            text.as_bytes(),
        ))
    }

    /// A short mark for a piece of code. Space makes no difference.
    pub(crate) fn mark(&self, title: &str, content: &[u8]) -> String {
        let mut hasher = blake3::Hasher::new_keyed(&self.0);
        hasher.update(title.as_bytes()).update(&[0]);
        for word in content.split(u8::is_ascii_whitespace) {
            hasher.update(word);
        }
        hasher.finalize().to_hex()[..MARK_LENGTH].to_owned()
    }

    /// What kind of values a column has, with a mark for the texts in its
    /// definition.
    pub(crate) fn column(&self, title: &str, column: &Column) -> String {
        let kind = match column.shape {
            Shape::Integer { .. } => "integer",
            Shape::Text(_) => "text",
            Shape::Binary(_) => "binary",
            Shape::Float { .. } => "float",
            Shape::DateTime | Shape::Timestamp => "moment",
            _ => &column.kind,
        };
        let mut texts = vec![];
        if let Shape::Enum(members) | Shape::Set(members) = &column.shape {
            for member in members {
                texts.extend_from_slice(member);
                texts.push(0);
            }
        }
        if let Some((_, Value::Text(text))) = &column.default
            && text
                .iter()
                .filter(|byte| byte.is_ascii_alphabetic())
                .count()
                > SHORT
        {
            texts.push(1);
            texts.extend_from_slice(text);
        }
        if texts.is_empty() {
            kind.to_owned()
        } else {
            format!("{kind} {}", self.mark(title, &texts))
        }
    }
}
