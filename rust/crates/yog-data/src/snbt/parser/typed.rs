use super::{Parser, SnbtError, SnbtErrorKind};
use crate::nbt::{NbtCompound, NbtList, NbtReadLimits, NbtTag, NbtValue};

/// Parse a classic Java Edition SNBT value into the same typed payload used
/// by the binary codec. Modern syntax extensions are not enabled here.
pub fn read_value(source: &str, limits: NbtReadLimits) -> Result<NbtValue, SnbtError> {
    let mut parser = Parser::new(source);
    if source.len() > limits.max_bytes {
        return Err(parser.fail(SnbtErrorKind::ByteLimit));
    }
    let mut remaining = limits.max_values;
    let value = parser.typed_value(1, &mut remaining)?;
    parser.finish()?;
    Ok(value)
}

impl Parser<'_> {
    fn typed_value(&mut self, depth: usize, remaining: &mut usize) -> Result<NbtValue, SnbtError> {
        self.nesting(depth)?;
        *remaining = remaining
            .checked_sub(1)
            .ok_or_else(|| self.fail(SnbtErrorKind::ValueLimit))?;
        self.whitespace();
        match self.peek() {
            Some(b'{') => self.typed_compound(depth, remaining),
            Some(b'[') => self.typed_list(depth, remaining),
            Some(b'"' | b'\'') => Ok(NbtValue::String(self.quoted()?.into_owned())),
            _ => self
                .atom()
                .map(atom_value)
                .ok_or_else(|| self.fail(SnbtErrorKind::ExpectedValue)),
        }
    }

    fn typed_compound(
        &mut self,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<NbtValue, SnbtError> {
        self.offset += 1;
        self.whitespace();
        let mut fields = NbtCompound::new();
        while !self.take(b'}') {
            let key = self.key()?.into_owned();
            self.whitespace();
            self.expect(b':', SnbtErrorKind::ExpectedColon)?;
            fields.insert(key, self.typed_value(depth + 1, remaining)?);
            self.whitespace();
            if self.take(b'}') {
                break;
            }
            self.expect(b',', SnbtErrorKind::ExpectedSeparator)?;
            self.whitespace();
        }
        Ok(NbtValue::Compound(fields))
    }

    fn typed_list(&mut self, depth: usize, remaining: &mut usize) -> Result<NbtValue, SnbtError> {
        self.offset += 1;
        self.whitespace();
        let array_tag = match &self.input.as_bytes()[self.offset..] {
            [b'B', b';', ..] => Some(NbtTag::Byte),
            [b'I', b';', ..] => Some(NbtTag::Int),
            [b'L', b';', ..] => Some(NbtTag::Long),
            _ => None,
        };
        if array_tag.is_some() {
            self.offset += 2;
            self.whitespace();
        }
        let mut values = Vec::new();
        let mut element_tag = array_tag;
        while !self.take(b']') {
            let value = self.typed_value(depth + 1, remaining)?;
            let expected = *element_tag.get_or_insert(value.tag());
            if value.tag() != expected {
                return Err(self.fail(SnbtErrorKind::MixedListTypes));
            }
            values.push(value);
            self.whitespace();
            if self.take(b']') {
                break;
            }
            self.expect(b',', SnbtErrorKind::ExpectedSeparator)?;
            self.whitespace();
        }
        match array_tag {
            Some(tag) => {
                typed_array(tag, values).ok_or_else(|| self.fail(SnbtErrorKind::MixedListTypes))
            }
            None => NbtList::new(element_tag.unwrap_or(NbtTag::End), values)
                .map(NbtValue::List)
                .ok_or_else(|| self.fail(SnbtErrorKind::MixedListTypes)),
        }
    }
}

fn typed_array(tag: NbtTag, values: Vec<NbtValue>) -> Option<NbtValue> {
    match tag {
        NbtTag::Byte => values
            .into_iter()
            .map(|value| match value {
                NbtValue::Byte(n) => Some(n),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(NbtValue::ByteArray),
        NbtTag::Int => values
            .into_iter()
            .map(|value| match value {
                NbtValue::Int(n) => Some(n),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(NbtValue::IntArray),
        NbtTag::Long => values
            .into_iter()
            .map(|value| match value {
                NbtValue::Long(n) => Some(n),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(NbtValue::LongArray),
        _ => None,
    }
}

fn atom_value(atom: &str) -> NbtValue {
    if atom.eq_ignore_ascii_case("true") {
        return NbtValue::Byte(1);
    }
    if atom.eq_ignore_ascii_case("false") {
        return NbtValue::Byte(0);
    }
    let (number, suffix) = atom.split_at(atom.len() - 1);
    let typed = match suffix.as_bytes()[0].to_ascii_lowercase() {
        b'b' if integer(number) => number.parse().ok().map(NbtValue::Byte),
        b's' if integer(number) => number.parse().ok().map(NbtValue::Short),
        b'l' if integer(number) => number.parse().ok().map(NbtValue::Long),
        b'f' if decimal(number) => number.parse().ok().map(NbtValue::Float),
        b'd' if decimal(number) => number.parse().ok().map(NbtValue::Double),
        _ if integer(atom) => atom.parse().ok().map(NbtValue::Int),
        _ if decimal(atom) && atom.contains(['.', 'e', 'E']) => {
            atom.parse().ok().map(NbtValue::Double)
        }
        _ => None,
    };
    typed.unwrap_or_else(|| NbtValue::String(atom.to_owned()))
}

fn integer(value: &str) -> bool {
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    !digits.is_empty()
        && (digits.len() == 1 || !digits.starts_with('0'))
        && digits.bytes().all(|b| b.is_ascii_digit())
}

fn decimal(value: &str) -> bool {
    let mantissa = value.split(['e', 'E']).next().unwrap_or_default();
    mantissa.bytes().any(|b| b.is_ascii_digit())
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
}
