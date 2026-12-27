//! One value of a row, as the dump writes it.

use crate::lexer::quote;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Value {
    Null,
    Default,
    Number(Vec<u8>),
    Text(Vec<u8>),
    /// Bytes that the dump marks as such or writes in hexadecimal.
    Binary(Vec<u8>),
    /// The digits of `b'101'`.
    Bits(Vec<u8>),
}

impl Value {
    pub(crate) fn text(text: impl Into<Vec<u8>>) -> Self {
        Self::Text(text.into())
    }

    /// The content, without how it is written. Empty for `NULL`.
    pub(crate) fn bytes(&self) -> &[u8] {
        match self {
            Self::Null | Self::Default => &[],
            Self::Number(bytes) | Self::Text(bytes) | Self::Binary(bytes) | Self::Bits(bytes) => {
                bytes
            }
        }
    }

    pub(crate) fn write(&self, backslash: bool, out: &mut Vec<u8>) {
        match self {
            Self::Null => out.extend_from_slice(b"NULL"),
            Self::Default => out.extend_from_slice(b"DEFAULT"),
            Self::Number(digits) => out.extend_from_slice(digits),
            Self::Text(text) => quote(text, backslash, out),
            Self::Binary(bytes) if bytes.is_empty() => out.extend_from_slice(b"''"),
            Self::Binary(bytes) => {
                out.extend_from_slice(b"0x");
                for byte in bytes {
                    out.push(b"0123456789ABCDEF"[usize::from(byte >> 4)]);
                    out.push(b"0123456789ABCDEF"[usize::from(byte & 15)]);
                }
            }
            Self::Bits(bits) => {
                out.extend_from_slice(b"b'");
                out.extend_from_slice(bits);
                out.push(b'\'');
            }
        }
    }
}

/// Reads the digits of a number in hexadecimal.
pub(crate) fn from_hexadecimal(digits: &[u8]) -> Option<Vec<u8>> {
    let digit = |byte: &u8| char::from(*byte).to_digit(16);
    let (first, pairs) = digits.split_at(digits.len() % 2);
    let mut bytes = Vec::with_capacity(digits.len() / 2 + 1);
    if let [first] = first {
        bytes.push(digit(first)?.to_le_bytes()[0]);
    }
    for pair in pairs.chunks(2) {
        bytes.push((digit(&pair[0])? * 16 + digit(&pair[1])?).to_le_bytes()[0]);
    }
    Some(bytes)
}
