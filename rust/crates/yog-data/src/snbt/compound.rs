use super::parser::{Field, Parser, SnbtError, unquoted};
use std::borrow::Cow;

/// A borrowed, structurally checked SNBT compound. Raw values are borrowed
/// slices rather than rebuilt strings; duplicate keys use the last field.
pub struct SnbtCompound<'a> {
    source: &'a str,
    fields: Vec<Field<'a>>,
    closing: usize,
}

impl<'a> SnbtCompound<'a> {
    /// Read one compound, refusing malformed structure or trailing input.
    pub fn parse(source: &'a str) -> Result<Self, SnbtError> {
        let mut parser = Parser::new(source);
        let mut fields = Vec::new();
        let closing = parser.compound(1, Some(&mut fields))?;
        parser.finish()?;
        Ok(Self {
            source,
            fields,
            closing,
        })
    }

    /// The original spelling of a named, top-level value.
    pub fn raw(&self, key: &str) -> Option<&'a str> {
        self.field(key)
            .map(|field| &self.source[field.value.clone()])
    }

    /// Decode a quoted string, borrowing it when no escape is needed.
    /// Missing fields and non-quoted values return None.
    pub fn quoted_string(&self, key: &str) -> Option<Cow<'a, str>> {
        let raw = self.raw(key)?;
        if !raw.starts_with(['"', '\'']) {
            return None;
        }
        Parser::new(raw).quoted().ok()
    }

    /// Replace or add exactly one field, preserving all other source bytes.
    /// The replacement must itself be one structurally valid SNBT value.
    pub fn with_raw(&self, key: &str, value: &str) -> Result<String, SnbtError> {
        let mut parser = Parser::new(value);
        parser.value(2)?;
        parser.finish()?;
        Ok(self.replace(key, value))
    }

    fn replace(&self, key: &str, value: &str) -> String {
        let mut output = String::new();
        if let Some(field) = self.field(key) {
            output.push_str(&self.source[..field.value.start]);
            output.push_str(value);
            output.push_str(&self.source[field.value.end..]);
        } else {
            let body = &self.source[..self.closing];
            output.push_str(body);
            if !self.fields.is_empty() && !body.trim_end().ends_with(',') {
                output.push(',');
            }
            if !key.is_empty() && key.bytes().all(unquoted) {
                output.push_str(key);
            } else {
                quote(&mut output, key);
            }
            output.push(':');
            output.push_str(value);
            output.push_str(&self.source[self.closing..]);
        }
        output
    }

    /// Replace or add a string using SNBT quoting. The compound is unchanged.
    pub fn with_string(&self, key: &str, value: &str) -> String {
        let mut quoted = String::new();
        quote(&mut quoted, value);
        self.replace(key, &quoted)
    }

    fn field(&self, key: &str) -> Option<&Field<'a>> {
        self.fields.iter().rev().find(|field| field.name == key)
    }
}

pub(super) fn quote(output: &mut String, value: &str) {
    output.push('"');
    for c in value.chars() {
        if matches!(c, '\\' | '"') {
            output.push('\\');
        }
        output.push(c);
    }
    output.push('"');
}
