use super::{Parser, SnbtError, SnbtErrorKind, modern};
use crate::nbt::{NbtCompound, NbtList, NbtReadLimits, NbtTag, NbtValue};

/// Parse a classic Java Edition SNBT value into the same typed payload used
/// by the binary codec. Modern syntax extensions are not enabled here.
pub fn read_value(source: &str, limits: NbtReadLimits) -> Result<NbtValue, SnbtError> {
    read(source, limits, false)
}

/// Read Minecraft 1.21.5 numeric literals, arrays, heterogeneous lists and
/// ordinary/numeric string escapes. The result is the binary wire model,
/// including Minecraft's empty-key compound wrappers for mixed lists.
/// Named Unicode escapes and SNBT operations are not yet supported.
pub fn read_modern_value(source: &str, limits: NbtReadLimits) -> Result<NbtValue, SnbtError> {
    read(source, limits, true)
}

fn read(source: &str, limits: NbtReadLimits, use_modern: bool) -> Result<NbtValue, SnbtError> {
    let mut parser = Parser::new(source);
    parser.modern = use_modern;
    if source.len() > limits.max_bytes {
        return Err(parser.fail(SnbtErrorKind::ByteLimit));
    }
    let mut remaining = limits.max_values;
    let value = parser.typed_value(1, &mut remaining)?;
    parser.finish()?;
    if use_modern && !valid_wire_depth(&value, 1) {
        return Err(parser.fail(SnbtErrorKind::DepthLimit));
    }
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
            _ => {
                let atom = self
                    .atom()
                    .ok_or_else(|| self.fail(SnbtErrorKind::ExpectedValue))?;
                if self.modern {
                    modern::atom(atom, None).ok_or_else(|| self.fail(SnbtErrorKind::InvalidNumber))
                } else {
                    Ok(atom_value(atom))
                }
            }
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
            if self.modern && key.is_empty() {
                return Err(self.fail(SnbtErrorKind::EmptyKey));
            }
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
            let value = if let Some(tag) = array_tag.filter(|_| self.modern) {
                self.nesting(depth + 1)?;
                *remaining = remaining
                    .checked_sub(1)
                    .ok_or_else(|| self.fail(SnbtErrorKind::ValueLimit))?;
                let atom = self
                    .atom()
                    .ok_or_else(|| self.fail(SnbtErrorKind::ExpectedValue))?;
                modern::atom(atom, Some(tag))
                    .ok_or_else(|| self.fail(SnbtErrorKind::InvalidNumber))?
            } else {
                self.typed_value(depth + 1, remaining)?
            };
            let expected = *element_tag.get_or_insert(value.tag());
            if value.tag() != expected && (!self.modern || array_tag.is_some()) {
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
            None => {
                let tag = element_tag.unwrap_or(NbtTag::End);
                // Mixed lists serialize as a compound list. Only non-compound
                // elements need a wrapper; Minecraft reserves the empty key.
                if self.modern && values.iter().any(|v| v.tag() != tag) {
                    for value in &mut values {
                        if !matches!(value, NbtValue::Compound(_)) {
                            *remaining = remaining
                                .checked_sub(1)
                                .ok_or_else(|| self.fail(SnbtErrorKind::ValueLimit))?;
                            let owned =
                                std::mem::replace(value, NbtValue::Compound(NbtCompound::new()));
                            *value =
                                NbtValue::Compound(NbtCompound::from([(String::new(), owned)]));
                        }
                    }
                    return NbtList::new(NbtTag::Compound, values)
                        .map(NbtValue::List)
                        .ok_or_else(|| self.fail(SnbtErrorKind::MixedListTypes));
                }
                NbtList::new(tag, values)
                    .map(NbtValue::List)
                    .ok_or_else(|| self.fail(SnbtErrorKind::MixedListTypes))
            }
        }
    }
}

// Wrappers add physical nesting not present in the input; check the wire
// representation separately before handing it to a host adapter.
fn valid_wire_depth(value: &NbtValue, depth: usize) -> bool {
    if depth > super::MAX_DEPTH {
        return false;
    }
    match value {
        NbtValue::Compound(fields) => fields.values().all(|v| valid_wire_depth(v, depth + 1)),
        NbtValue::List(list) => list.values().iter().all(|v| valid_wire_depth(v, depth + 1)),
        _ => true,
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
