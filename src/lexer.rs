//! Cuts a dump into tokens without reading more than one token into memory.

use std::io::{ErrorKind, Read};
use std::ops::Range;

use memchr::{memchr, memchr_iter, memchr2, memmem};

use crate::error::{Error, Result};

const CHUNK: usize = 256 * 1024;
/// The largest packet that a server accepts, so no value can be larger.
const LARGEST_TOKEN: usize = 1 << 30;
const SANDBOX: &[u8] = b"/*M!999999\\- enable the sandbox mode */";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Space,
    /// A comment that no server runs.
    Comment,
    /// The first line of a newer MariaDB dump, for the client.
    Sandbox,
    /// The start of a comment that a server of some version runs.
    Open,
    Close,
    Word,
    /// A quoted identifier.
    Name,
    Text,
    Number,
    Symbol(u8),
    /// The end of a statement.
    End,
}

/// How quotes are read. It follows the `sql_mode` that the dump sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Quoting {
    pub(crate) backslash: bool,
    pub(crate) ansi: bool,
}

impl Default for Quoting {
    fn default() -> Self {
        Self {
            backslash: true,
            ansi: false,
        }
    }
}

pub(crate) struct Lexer<R> {
    input: R,
    buffer: Vec<u8>,
    start: usize,
    end: usize,
    filled: usize,
    at_eof: bool,
    line: u64,
    pub(crate) quoting: Quoting,
    double_end: bool,
    tokens: u64,
    /// Whether a text between dollar signs can start here, as the body of a
    /// routine in another language does.
    pub(crate) takes_dollars: bool,
}

impl<R: Read> Lexer<R> {
    pub(crate) fn new(input: R) -> Self {
        Self {
            input,
            buffer: vec![0; CHUNK],
            start: 0,
            end: 0,
            filled: 0,
            at_eof: false,
            line: 1,
            quoting: Quoting::default(),
            double_end: false,
            tokens: 0,
            takes_dollars: false,
        }
    }

    /// The bytes of the current token.
    pub(crate) fn token(&self) -> &[u8] {
        &self.buffer[self.start..self.end]
    }

    /// The line on which the current token starts.
    pub(crate) fn line(&self) -> u64 {
        self.line
    }

    pub(crate) fn error(&self, what: impl Into<String>) -> Error {
        Error::dump(self.line, what)
    }

    /// Reads more input. Returns whether there was any.
    fn fill(&mut self) -> Result<bool> {
        if self.at_eof {
            return Ok(false);
        }
        if self.start > 0 {
            self.buffer.copy_within(self.start..self.filled, 0);
            self.filled -= self.start;
            self.end -= self.start;
            self.start = 0;
        }
        if self.filled == self.buffer.len() {
            if self.filled >= LARGEST_TOKEN {
                return Err(self.error("a value is larger than any server accepts"));
            }
            self.buffer.resize(self.filled * 2, 0);
        } else if self.buffer.len() > CHUNK && self.filled < CHUNK / 2 {
            self.buffer.truncate(CHUNK);
            self.buffer.shrink_to_fit();
        }
        loop {
            match self.input.read(&mut self.buffer[self.filled..]) {
                Ok(0) => {
                    self.at_eof = true;
                    return Ok(false);
                }
                Ok(count) => {
                    self.filled += count;
                    return Ok(true);
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(Error::Read(error)),
            }
        }
    }

    /// The byte at an offset from the start of the token.
    fn peek(&mut self, offset: usize) -> Result<Option<u8>> {
        while self.start + offset >= self.filled {
            if !self.fill()? {
                return Ok(None);
            }
        }
        Ok(Some(self.buffer[self.start + offset]))
    }

    fn starts_with(&mut self, wanted: &[u8]) -> Result<bool> {
        for (offset, byte) in wanted.iter().enumerate() {
            if self.peek(offset)? != Some(*byte) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Names a dump that is not UTF-8 or starts with a byte order mark.
    fn check_encoding(&mut self) -> Result<()> {
        let mut head = [0_u8; 4];
        for (place, byte) in head.iter_mut().enumerate() {
            *byte = self.peek(place)?.unwrap_or(b' ');
        }
        let is_mark = head[..2] == [0xff, 0xfe] || head[..2] == [0xfe, 0xff];
        let is_wide = head[1] == 0 && head[3] == 0 && head[0] != 0 && head[2] != 0;
        let is_wide_big = head[0] == 0 && head[2] == 0 && head[1] != 0 && head[3] != 0;
        if is_mark || is_wide || is_wide_big {
            return Err(self.error(
                "the dump is UTF-16, which dumpmask does not read: write it again as UTF-8, for example with --result-file, or in PowerShell with Out-File -Encoding utf8NoBOM",
            ));
        }
        if head[..3] == [0xef, 0xbb, 0xbf] {
            return Err(self.error(
                "the dump starts with a byte order mark (UTF-8 BOM), which a server does not write: remove the first three bytes, or save the file as UTF-8 without a byte order mark",
            ));
        }
        Ok(())
    }

    /// Moves to the next token, or returns `None` at the end of the input.
    pub(crate) fn next(&mut self) -> Result<Option<Kind>> {
        self.line += memchr_iter(b'\n', &self.buffer[self.start..self.end]).count() as u64;
        self.start = self.end;
        if self.tokens == 0 {
            self.check_encoding()?;
        }
        self.tokens += 1;
        let Some(first) = self.peek(0)? else {
            return Ok(None);
        };
        let (kind, length) = match first {
            b' ' | b'\t' | b'\r' | b'\n' => (Kind::Space, self.while_byte(0, is_space)?),
            b';' if self.double_end => {
                if self.peek(1)? == Some(b';') {
                    (Kind::End, 2)
                } else {
                    (Kind::Symbol(b';'), 1)
                }
            }
            b';' => (Kind::End, 1),
            b'"' if self.quoting.ansi => (Kind::Name, self.quoted(first, false)?),
            b'\'' | b'"' => (Kind::Text, self.quoted(first, self.quoting.backslash)?),
            b'`' => (Kind::Name, self.quoted(first, false)?),
            b'#' => (Kind::Comment, self.until(1, b"\n")?),
            b'-' if self.starts_comment()? => (Kind::Comment, self.until(2, b"\n")?),
            b'/' if self.starts_with(b"/*")? => self.block()?,
            b'*' if self.peek(1)? == Some(b'/') => (Kind::Close, 2),
            b'0'..=b'9' => (Kind::Number, self.number()?),
            b'$' if self.takes_dollars && self.dollar_tag()? > 0 => {
                let tag = self.dollar_tag()?;
                let mark = self.buffer[self.start..self.start + tag].to_vec();
                (Kind::Text, self.until(tag, &mark)?)
            }
            _ if is_word(first) => (Kind::Word, self.while_byte(1, is_word)?),
            b'!'..=b'~' if first != b'\\' => (Kind::Symbol(first), 1),
            _ => return Err(self.error("a character that no dump has here")),
        };
        self.end = self.start + length;
        Ok(Some(kind))
    }

    /// The length of `$$` or `$tag$`, or 0 when neither is here.
    fn dollar_tag(&mut self) -> Result<usize> {
        let end = self.while_byte(1, |byte| is_word(byte) && byte != b'$')?;
        Ok(if self.peek(end)? == Some(b'$') {
            end + 1
        } else {
            0
        })
    }

    fn starts_comment(&mut self) -> Result<bool> {
        Ok(self.peek(1)? == Some(b'-') && self.peek(2)?.is_none_or(|byte| byte <= b' '))
    }

    fn while_byte(&mut self, from: usize, test: fn(u8) -> bool) -> Result<usize> {
        let mut length = from;
        while self.peek(length)?.is_some_and(test) {
            length += 1;
        }
        Ok(length)
    }

    fn number(&mut self) -> Result<usize> {
        let mut length = 1;
        let is_hexadecimal = self.starts_with(b"0x")?;
        while let Some(byte) = self.peek(length)? {
            let after = self.buffer[self.start + length - 1];
            let is_sign =
                matches!(byte, b'+' | b'-') && matches!(after, b'e' | b'E') && !is_hexadecimal;
            if !(is_word(byte) || byte == b'.' || is_sign) {
                break;
            }
            length += 1;
        }
        Ok(length)
    }

    /// The length up to and with a mark, or up to the end of the input for a
    /// line comment.
    fn until(&mut self, from: usize, mark: &[u8]) -> Result<usize> {
        let mut from = from;
        loop {
            let seen = &self.buffer[self.start..self.filled];
            if let Some(found) = seen.get(from..).and_then(|rest| memmem::find(rest, mark)) {
                return Ok(from + found + mark.len());
            }
            from = from.max((seen.len() + 1).saturating_sub(mark.len()));
            if !self.fill()? {
                if mark == b"\n" {
                    return Ok(self.filled - self.start);
                }
                return Err(self.error("the dump ends inside a comment or a text"));
            }
        }
    }

    fn block(&mut self) -> Result<(Kind, usize)> {
        if self.starts_with(SANDBOX)? {
            return Ok((Kind::Sandbox, SANDBOX.len()));
        }
        let digits = if self.starts_with(b"/*!")? {
            3
        } else if self.starts_with(b"/*M!")? {
            4
        } else {
            return Ok((Kind::Comment, self.until(2, b"*/")?));
        };
        Ok((
            Kind::Open,
            self.while_byte(digits, |byte| byte.is_ascii_digit())?,
        ))
    }

    fn quoted(&mut self, quote: u8, backslash: bool) -> Result<usize> {
        let mut length = 1;
        loop {
            let seen = &self.buffer[(self.start + length).min(self.filled)..self.filled];
            let found = if backslash {
                memchr2(quote, b'\\', seen)
            } else {
                memchr(quote, seen)
            };
            let Some(found) = found else {
                length += seen.len();
                if self.fill()? {
                    continue;
                }
                return Err(self.error("the dump ends inside quotes that open here"));
            };
            let is_escape = seen[found] == b'\\';
            length += found + 1;
            if is_escape {
                if self.peek(length)?.is_some() {
                    length += 1;
                }
            } else if self.peek(length)? == Some(quote) {
                length += 1;
            } else {
                return Ok(length);
            }
        }
    }

    /// Reads the rest of a `DELIMITER` line, which only the client understands.
    pub(crate) fn delimiter_line(&mut self) -> Result<()> {
        let length = self.until(self.end - self.start, b"\n")?;
        let line = &self.buffer[self.end..self.start + length];
        self.double_end = match line.trim_ascii() {
            b";" => false,
            b";;" => true,
            _ => return Err(self.error("a delimiter other than ; and ;; is not supported")),
        };
        self.end = self.start + length;
        Ok(())
    }
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$') || byte >= 0x80
}

/// A token of a statement that was read as a whole.
#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub(crate) kind: Kind,
    pub(crate) range: Range<usize>,
}

/// The value of a quoted text or name.
pub(crate) fn unquote(token: &[u8], backslash: bool) -> Vec<u8> {
    let quote = token[0];
    if quote == b'$' {
        let tag = memchr(b'$', &token[1..]).map_or(1, |end| end + 2);
        return token[tag..token.len() - tag].to_vec();
    }
    let inner = &token[1..token.len() - 1];
    let mut value = Vec::with_capacity(inner.len());
    let mut bytes = inner.iter().copied();
    while let Some(byte) = bytes.next() {
        if byte == b'\\' && backslash && quote != b'`' {
            match bytes.next() {
                Some(b'0') => value.push(0),
                Some(b'b') => value.push(8),
                Some(b'n') => value.push(b'\n'),
                Some(b'r') => value.push(b'\r'),
                Some(b't') => value.push(b'\t'),
                Some(b'Z') => value.push(26),
                Some(other) => value.push(other),
                None => {}
            }
        } else {
            value.push(byte);
            if byte == quote {
                bytes.next();
            }
        }
    }
    value
}

/// Writes a value as a quoted text.
pub(crate) fn quote(value: &[u8], backslash: bool, out: &mut Vec<u8>) {
    out.push(b'\'');
    for &byte in value {
        match byte {
            b'\'' if !backslash => out.extend_from_slice(b"''"),
            b'\'' | b'"' | b'\\' if backslash => out.extend_from_slice(&[b'\\', byte]),
            0 if backslash => out.extend_from_slice(b"\\0"),
            b'\n' if backslash => out.extend_from_slice(b"\\n"),
            b'\r' if backslash => out.extend_from_slice(b"\\r"),
            26 if backslash => out.extend_from_slice(b"\\Z"),
            _ => out.push(byte),
        }
    }
    out.push(b'\'');
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives one byte at a time, so that every boundary is met.
    struct Trickle<'a>(&'a [u8]);

    impl Read for Trickle<'_> {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            let Some((first, rest)) = self.0.split_first() else {
                return Ok(0);
            };
            out[0] = *first;
            self.0 = rest;
            Ok(1)
        }
    }

    fn tokens(input: impl Read) -> Result<Vec<(Kind, String)>> {
        let mut lexer = Lexer::new(input);
        let mut found = Vec::new();
        while let Some(kind) = lexer.next()? {
            found.push((kind, String::from_utf8_lossy(lexer.token()).into_owned()));
        }
        Ok(found)
    }

    const SAMPLE: &str = "/*M!999999\\- enable the sandbox mode */ \n-- c\n--x\n/*!50003 SET a='it''s \\' ;'*/;\
        #y\nINSERT `a``b` VALUES (-1.5e-10,0x1e+2,\"q\"\"\",_binary 'z\\\\');/**/";

    #[test]
    fn cuts_every_kind_of_token_at_any_boundary() {
        let found = tokens(SAMPLE.as_bytes()).unwrap();
        assert_eq!(found, tokens(Trickle(SAMPLE.as_bytes())).unwrap());
        let joined: String = found.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(joined, SAMPLE);
        let has = |kind, text: &str| assert!(found.contains(&(kind, text.into())), "{text}");
        has(Kind::Sandbox, "/*M!999999\\- enable the sandbox mode */");
        has(Kind::Comment, "-- c\n");
        has(Kind::Symbol(b'-'), "-");
        has(Kind::Open, "/*!50003");
        has(Kind::Text, "'it''s \\' ;'");
        has(Kind::Comment, "#y\n");
        has(Kind::Name, "`a``b`");
        has(Kind::Number, "1.5e-10");
        has(Kind::Number, "0x1e");
        has(Kind::Text, "\"q\"\"\"");
        has(Kind::Text, "'z\\\\'");
        has(Kind::Comment, "/**/");
    }

    #[test]
    fn refuses_what_does_not_end() {
        for input in [
            "/*M!999999\\- x */",
            "'a",
            "'a\\'",
            "`a",
            "/* a",
            "\\! ls",
            "a\u{0}b",
        ] {
            assert!(tokens(input.as_bytes()).is_err(), "{input}");
        }
        let error = tokens("a\n\nb 'c".as_bytes()).unwrap_err().to_string();
        assert!(error.starts_with("line 3: "), "{error}");
    }

    #[test]
    fn reads_a_value_larger_than_the_buffer() {
        let large = format!("'{}' x", "a".repeat(3 * CHUNK));
        let found = tokens(large.as_bytes()).unwrap();
        assert_eq!(found[0].1.len(), 3 * CHUNK + 2);
        assert_eq!(found[2], (Kind::Word, "x".into()));
    }

    #[test]
    fn quotes_and_unquotes() {
        let value = b"\0a'b\"c\\d\ne\rf\x1ag\t\xff";
        for backslash in [true, false] {
            let mut quoted = Vec::new();
            quote(value, backslash, &mut quoted);
            assert_eq!(unquote(&quoted, backslash), value);
        }
        assert_eq!(unquote(b"'\\%\\x''y'", true), b"%x'y");
        assert_eq!(unquote(b"`a\\``b`", true), b"a\\`b");
    }
}
