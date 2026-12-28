//! A statement that was read as a whole, and changes to it.

use std::ops::Range;

use crate::error::{Error, Result};
use crate::language::kind_of;
use crate::lexer::{Kind, Quoting, Token, unquote};
use crate::name::TableName;
use crate::value::{Value, from_hexadecimal};

pub(crate) struct Statement {
    pub(crate) raw: Vec<u8>,
    pub(crate) tokens: Vec<Token>,
    pub(crate) line: u64,
    pub(crate) quoting: Quoting,
}

/// Parts of a statement with what comes in their place.
pub(crate) type Edits = Vec<(Range<usize>, Vec<u8>)>;

impl Statement {
    pub(crate) fn error(&self, what: impl Into<String>) -> Error {
        Error::dump(self.line, what)
    }

    /// The tokens that mean something to a server.
    pub(crate) fn cursor(&self) -> Cursor<'_> {
        let is_meant = |token: &&Token| {
            !matches!(
                token.kind,
                Kind::Space | Kind::Comment | Kind::Open | Kind::Close | Kind::End
            )
        };
        Cursor {
            statement: self,
            tokens: self.tokens.iter().filter(is_meant).cloned().collect(),
            at: 0,
        }
    }

    pub(crate) fn bytes(&self, range: &Range<usize>) -> &[u8] {
        &self.raw[range.clone()]
    }

    /// The tokens within a part.
    pub(crate) fn within(&self, range: &Range<usize>) -> impl Iterator<Item = &Token> {
        self.tokens
            .iter()
            .filter(|token| range.start <= token.range.start && token.range.end <= range.end)
    }

    /// Widens a part to take in the space before it.
    pub(crate) fn with_space(&self, range: Range<usize>) -> Range<usize> {
        let before = self
            .tokens
            .iter()
            .take_while(|token| token.range.end <= range.start)
            .last();
        match before {
            Some(token) if token.kind == Kind::Space => token.range.start..range.end,
            _ => range,
        }
    }

    /// Writes the statement with its changes. A change inside another one is
    /// left out.
    pub(crate) fn write(&self, mut edits: Edits, out: &mut Vec<u8>) {
        edits.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
        let mut at = 0;
        for (range, replacement) in edits {
            if range.start < at {
                continue;
            }
            out.extend_from_slice(&self.raw[at..range.start]);
            out.extend_from_slice(&replacement);
            at = range.end;
        }
        out.extend_from_slice(&self.raw[at..]);
    }
}

/// Walks through the tokens of a statement.
#[derive(Clone)]
pub(crate) struct Cursor<'a> {
    pub(crate) statement: &'a Statement,
    pub(crate) tokens: Vec<Token>,
    pub(crate) at: usize,
}

impl<'a> Cursor<'a> {
    pub(crate) fn kind(&self) -> Option<Kind> {
        self.tokens.get(self.at).map(|token| token.kind)
    }

    /// The place of the current token, or the end.
    pub(crate) fn range(&self) -> Range<usize> {
        self.tokens.get(self.at).map_or(
            self.statement.raw.len()..self.statement.raw.len(),
            |token| token.range.clone(),
        )
    }

    /// The end of the token before this one.
    pub(crate) fn end_before(&self) -> usize {
        self.at
            .checked_sub(1)
            .and_then(|before| self.tokens.get(before))
            .map_or(0, |token| token.range.end)
    }

    pub(crate) fn bytes(&self) -> &'a [u8] {
        &self.statement.raw[self.range()]
    }

    pub(crate) fn is(&self, word: &str) -> bool {
        self.kind() == Some(Kind::Word) && self.bytes().eq_ignore_ascii_case(word.as_bytes())
    }

    /// Steps over words when all of them are here.
    pub(crate) fn take(&mut self, words: &str) -> bool {
        let start = self.at;
        for word in words.split(' ') {
            if !self.is(word) {
                self.at = start;
                return false;
            }
            self.at += 1;
        }
        true
    }

    pub(crate) fn take_symbol(&mut self, symbol: u8) -> bool {
        let is_here = self.kind() == Some(Kind::Symbol(symbol));
        self.at += usize::from(is_here);
        is_here
    }

    pub(crate) fn is_done(&self) -> bool {
        self.at >= self.tokens.len()
    }

    pub(crate) fn unexpected(&self) -> Error {
        self.statement.error(format!(
            "this {}statement has a form that dumpmask does not know",
            kind_of(self.statement)
        ))
    }

    /// An identifier, quoted or not.
    pub(crate) fn name(&mut self) -> Result<String> {
        let name = match self.kind() {
            Some(Kind::Name) => unquote(self.bytes(), false),
            Some(Kind::Word | Kind::Number) => self.bytes().to_vec(),
            _ => return Err(self.unexpected()),
        };
        if name.is_empty() {
            return Err(self.statement.error("a name is empty"));
        }
        self.at += 1;
        String::from_utf8(name).map_err(|_| self.statement.error("a name is not UTF-8"))
    }

    pub(crate) fn table_name(&mut self, database: Option<&str>) -> Result<TableName> {
        let first = self.name()?;
        if self.take_symbol(b'.') {
            return Ok(TableName {
                database: Some(first),
                table: self.name()?,
            });
        }
        Ok(TableName {
            database: database.map(str::to_owned),
            table: first,
        })
    }

    /// Steps over what stands in brackets, which start here.
    pub(crate) fn brackets(&mut self) -> Result<Range<usize>> {
        let start = self.range().start;
        let mut depth = 0_usize;
        loop {
            match self.kind() {
                Some(Kind::Symbol(b'(')) => depth += 1,
                Some(Kind::Symbol(b')')) => depth = depth.saturating_sub(1),
                None => return Err(self.unexpected()),
                _ => {}
            }
            self.at += 1;
            if depth == 0 {
                return Ok(start..self.end_before());
            }
        }
    }

    /// A literal value. Leaves the cursor alone when there is none.
    pub(crate) fn literal(&mut self) -> Option<Value> {
        let backslash = self.statement.quoting.backslash;
        let next = self.tokens.get(self.at + 1).cloned();
        let next_text = next
            .filter(|token| token.kind == Kind::Text)
            .map(|token| unquote(&self.statement.raw[token.range], backslash));
        let bytes = self.bytes();
        let (value, length) = match (self.kind()?, next_text) {
            (Kind::Text, _) => (Value::Text(unquote(bytes, backslash)), 1),
            (Kind::Number, _) => (number(bytes)?, 1),
            (Kind::Symbol(b'-'), _) => {
                let digits = self.tokens.get(self.at + 1)?;
                let text = &self.statement.raw[bytes_from(self.range().start, digits)];
                (
                    (digits.kind == Kind::Number).then(|| Value::Number(text.to_vec()))?,
                    2,
                )
            }
            (Kind::Word, _) if bytes.eq_ignore_ascii_case(b"null") => (Value::Null, 1),
            (Kind::Word, _) if bytes.eq_ignore_ascii_case(b"default") => (Value::Default, 1),
            (Kind::Word, Some(text)) => (introduced(bytes, text)?, 2),
            _ => return None,
        };
        self.at += length;
        Some(value)
    }
}

fn bytes_from(start: usize, token: &Token) -> Range<usize> {
    start..token.range.end
}

/// A number, or bytes that are written as one.
pub(crate) fn number(token: &[u8]) -> Option<Value> {
    if let Some(digits) = token.strip_prefix(b"0x") {
        return from_hexadecimal(digits).map(Value::Binary);
    }
    let is_number = token
        .iter()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-'));
    is_number.then(|| Value::Number(token.to_vec()))
}

/// The character sets that a dump writes in front of a text.
const CHARSETS: &[&[u8]] = &[b"utf8mb4", b"utf8mb3", b"utf8", b"latin1", b"ascii"];

/// A text with a word in front that says how to read it.
pub(crate) fn introduced(word: &[u8], text: Vec<u8>) -> Option<Value> {
    match word {
        b"b" | b"B" => {
            let is_bits = text.iter().all(|byte| matches!(byte, b'0' | b'1'));
            is_bits.then_some(Value::Bits(text))
        }
        b"x" | b"X" if !text.len().is_multiple_of(2) => None,
        b"x" | b"X" => from_hexadecimal(&text).map(Value::Binary),
        _ if word.eq_ignore_ascii_case(b"_binary") => Some(Value::Binary(text)),
        [b'_', name @ ..] if CHARSETS.contains(&name.to_ascii_lowercase().as_slice()) => {
            Some(Value::Text(text))
        }
        _ => None,
    }
}
