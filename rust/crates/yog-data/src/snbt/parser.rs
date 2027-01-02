use std::borrow::Cow;
use std::fmt;
use std::ops::Range;

mod modern;
mod typed;
pub use typed::{read_modern_value, read_value};

/// The reason a structural SNBT read failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnbtErrorKind {
    ExpectedCompound,
    ExpectedKey,
    ExpectedColon,
    ExpectedValue,
    ExpectedSeparator,
    UnterminatedString,
    InvalidEscape,
    TrailingInput,
    DepthLimit,
    MixedListTypes,
    InvalidNumber,
    EmptyKey,
    ByteLimit,
    ValueLimit,
}

/// A structural parse error at a UTF-8 byte offset.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SnbtError {
    pub offset: usize,
    pub kind: SnbtErrorKind,
}

impl fmt::Display for SnbtError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "SNBT {:?} at byte {}", self.kind, self.offset)
    }
}

impl std::error::Error for SnbtError {}

pub(super) struct Field<'a> {
    pub name: Cow<'a, str>,
    pub value: Range<usize>,
}

// Minecraft's maximum NBT nesting depth. Reject before using the stack.
pub(super) const MAX_DEPTH: usize = 512;

pub(super) struct Parser<'a> {
    input: &'a str,
    offset: usize,
    modern: bool,
}

impl<'a> Parser<'a> {
    pub fn new(input: &'a str) -> Self {
        Self {
            input,
            offset: 0,
            modern: false,
        }
    }

    fn fail(&self, kind: SnbtErrorKind) -> SnbtError {
        SnbtError {
            offset: self.offset,
            kind,
        }
    }

    pub fn whitespace(&mut self) {
        self.offset = self.input.len() - self.input[self.offset..].trim_start().len();
    }

    fn peek(&self) -> Option<u8> {
        self.input.as_bytes().get(self.offset).copied()
    }

    fn take(&mut self, byte: u8) -> bool {
        if self.peek() != Some(byte) {
            return false;
        }
        self.offset += 1;
        true
    }

    fn expect(&mut self, byte: u8, kind: SnbtErrorKind) -> Result<(), SnbtError> {
        self.take(byte).then_some(()).ok_or_else(|| self.fail(kind))
    }

    pub fn finish(&mut self) -> Result<(), SnbtError> {
        self.whitespace();
        if self.offset == self.input.len() {
            Ok(())
        } else {
            Err(self.fail(SnbtErrorKind::TrailingInput))
        }
    }

    fn nesting(&self, depth: usize) -> Result<(), SnbtError> {
        if depth <= MAX_DEPTH {
            Ok(())
        } else {
            Err(self.fail(SnbtErrorKind::DepthLimit))
        }
    }

    pub fn compound(
        &mut self,
        depth: usize,
        mut fields: Option<&mut Vec<Field<'a>>>,
    ) -> Result<usize, SnbtError> {
        self.nesting(depth)?;
        self.whitespace();
        self.expect(b'{', SnbtErrorKind::ExpectedCompound)?;
        self.whitespace();
        if self.take(b'}') {
            return Ok(self.offset - 1);
        }
        loop {
            let name = self.key()?;
            self.whitespace();
            self.expect(b':', SnbtErrorKind::ExpectedColon)?;
            let value = self.value(depth + 1)?;
            if let Some(fields) = fields.as_mut() {
                fields.push(Field { name, value });
            }
            self.whitespace();
            if self.take(b'}') {
                return Ok(self.offset - 1);
            }
            self.expect(b',', SnbtErrorKind::ExpectedSeparator)?;
            self.whitespace();
            // The game's compound parser accepts a trailing comma.
            if self.take(b'}') {
                return Ok(self.offset - 1);
            }
        }
    }

    fn key(&mut self) -> Result<Cow<'a, str>, SnbtError> {
        if matches!(self.peek(), Some(b'"' | b'\'')) {
            return self.quoted();
        }
        self.atom()
            .map(Cow::Borrowed)
            .ok_or_else(|| self.fail(SnbtErrorKind::ExpectedKey))
    }

    fn atom(&mut self) -> Option<&'a str> {
        let start = self.offset;
        while self.peek().is_some_and(unquoted) {
            self.offset += 1;
        }
        (self.offset > start).then(|| &self.input[start..self.offset])
    }

    // Only the quote delimiter and backslash are escapes in classic SNBT.
    pub fn quoted(&mut self) -> Result<Cow<'a, str>, SnbtError> {
        let quote = self
            .peek()
            .ok_or_else(|| self.fail(SnbtErrorKind::UnterminatedString))?;
        self.offset += 1;
        let start = self.offset;
        let mut segment = start;
        let mut decoded: Option<String> = None;
        while let Some(byte) = self.peek() {
            match byte {
                byte if byte == quote => {
                    let end = self.offset;
                    self.offset += 1;
                    return Ok(match decoded {
                        Some(mut text) => {
                            text.push_str(&self.input[segment..end]);
                            Cow::Owned(text)
                        }
                        None => Cow::Borrowed(&self.input[start..end]),
                    });
                }
                b'\\' => {
                    let end = self.offset;
                    self.offset += 1;
                    let escaped = self
                        .peek()
                        .ok_or_else(|| self.fail(SnbtErrorKind::UnterminatedString))?;
                    let text = decoded.get_or_insert_with(String::new);
                    text.push_str(&self.input[segment..end]);
                    if self.modern {
                        text.push(self.modern_escape(escaped)?);
                    } else {
                        if escaped != quote && escaped != b'\\' {
                            return Err(self.fail(SnbtErrorKind::InvalidEscape));
                        }
                        text.push(escaped as char);
                        self.offset += 1;
                    }
                    segment = self.offset;
                }
                _ => self.offset += 1,
            }
        }
        Err(self.fail(SnbtErrorKind::UnterminatedString))
    }

    pub fn value(&mut self, depth: usize) -> Result<Range<usize>, SnbtError> {
        self.whitespace();
        let start = self.offset;
        match self.peek() {
            Some(b'{') => {
                self.compound(depth, None)?;
            }
            Some(b'[') => self.list(depth)?,
            Some(b'"' | b'\'') => {
                self.quoted()?;
            }
            _ => {
                self.atom()
                    .ok_or_else(|| self.fail(SnbtErrorKind::ExpectedValue))?;
            }
        }
        Ok(start..self.offset)
    }

    fn list(&mut self, depth: usize) -> Result<(), SnbtError> {
        self.nesting(depth)?;
        self.offset += 1;
        self.whitespace();
        // Byte, int and long arrays use the same bracketed field layout.
        let rest = &self.input.as_bytes()[self.offset..];
        if matches!(rest, [b'B' | b'I' | b'L', b';', ..]) {
            self.offset += 2;
            self.whitespace();
        }
        if self.take(b']') {
            return Ok(());
        }
        loop {
            self.value(depth + 1)?;
            self.whitespace();
            if self.take(b']') {
                return Ok(());
            }
            self.expect(b',', SnbtErrorKind::ExpectedSeparator)?;
            self.whitespace();
            if self.take(b']') {
                return Ok(());
            }
        }
    }
}

pub(super) fn unquoted(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b'+')
}
