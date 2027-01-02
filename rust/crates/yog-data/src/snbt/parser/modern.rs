//! Numeric literals in the Java Edition 1.21.5 grammar. The result is a
//! signed NBT tag even if the spelling requests an unsigned input range.

use crate::nbt::{NbtTag, NbtValue};

pub(super) fn atom(atom: &str, array: Option<NbtTag>) -> Option<NbtValue> {
    if array.is_none() {
        if atom.eq_ignore_ascii_case("true") {
            return Some(NbtValue::Byte(1));
        }
        if atom.eq_ignore_ascii_case("false") {
            return Some(NbtValue::Byte(0));
        }
        if atom
            .as_bytes()
            .first()
            .is_some_and(|b| !b.is_ascii_digit() && !matches!(b, b'+' | b'-' | b'.'))
        {
            return Some(NbtValue::String(atom.to_owned()));
        }
    }
    let text = atom.to_ascii_lowercase();
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(&text);
    let radix = if unsigned.starts_with("0x") {
        16
    } else if unsigned.starts_with("0b") && unsigned.len() > 2 {
        2
    } else {
        10
    };
    if radix == 10 && array.is_none() && (text.contains(['.', 'e']) || text.ends_with(['f', 'd'])) {
        return float(&text);
    }
    let number = integer(&text, radix, array)?;
    match array {
        None => Some(number),
        Some(tag) => widen(number, tag),
    }
}

fn float(text: &str) -> Option<NbtValue> {
    let (body, single) = match text.as_bytes().last()? {
        b'f' => (&text[..text.len() - 1], true),
        b'd' => (&text[..text.len() - 1], false),
        _ => (text, false),
    };
    let digits = remove_separators(body, 10)?;
    if single {
        let n: f32 = digits.parse().ok()?;
        n.is_finite().then_some(NbtValue::Float(n))
    } else {
        let n: f64 = digits.parse().ok()?;
        n.is_finite().then_some(NbtValue::Double(n))
    }
}

fn integer(text: &str, radix: u32, array: Option<NbtTag>) -> Option<NbtValue> {
    let negative = text.starts_with('-');
    let body = text.strip_prefix(['+', '-']).unwrap_or(text);
    let body = if radix == 10 { body } else { &body[2..] };
    let (body, tag, signedness) = suffix(body, radix, array.unwrap_or(NbtTag::Int))?;
    let signed = signedness.unwrap_or(radix == 10);
    if negative && !signed {
        return None;
    }
    let digits = remove_separators(body, radix)?;
    if digits.is_empty()
        || !digits.chars().all(|c| c.is_digit(radix))
        || (radix == 10 && digits.len() > 1 && digits.starts_with('0'))
    {
        return None;
    }
    let magnitude = u64::from_str_radix(&digits, radix).ok()?;
    let bits = match tag {
        NbtTag::Byte => 8,
        NbtTag::Short => 16,
        NbtTag::Int => 32,
        NbtTag::Long => 64,
        _ => return None,
    };
    let max = if signed {
        (1u64 << (bits - 1)) - u64::from(!negative)
    } else {
        u64::MAX >> (64 - bits)
    };
    if magnitude > max {
        return None;
    }
    let raw = if negative {
        magnitude.wrapping_neg()
    } else {
        magnitude
    };
    // These are deliberate two's-complement conversions after range checks.
    let bytes = raw.to_be_bytes();
    Some(match tag {
        NbtTag::Byte => NbtValue::Byte(i8::from_be_bytes([bytes[7]])),
        NbtTag::Short => NbtValue::Short(i16::from_be_bytes([bytes[6], bytes[7]])),
        NbtTag::Int => NbtValue::Int(i32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]])),
        NbtTag::Long => NbtValue::Long(i64::from_be_bytes(bytes)),
        _ => return None,
    })
}

fn suffix(body: &str, radix: u32, default: NbtTag) -> Option<(&str, NbtTag, Option<bool>)> {
    let last = *body.as_bytes().last()?;
    let explicit = match last {
        b'b' if radix != 16 || body.ends_with("ub") || body.ends_with("sb") => NbtTag::Byte,
        b's' => NbtTag::Short,
        b'i' => NbtTag::Int,
        b'l' => NbtTag::Long,
        _ => return Some((body, default, None)),
    };
    let digits = &body[..body.len() - 1];
    if let Some(digits) = digits.strip_suffix('u') {
        Some((digits, explicit, Some(false)))
    } else if let Some(digits) = digits.strip_suffix('s') {
        Some((digits, explicit, Some(true)))
    } else {
        Some((digits, explicit, None))
    }
}

// One or more underscores are permitted only between radix digits.
fn remove_separators(text: &str, radix: u32) -> Option<String> {
    let digit = |b: u8| char::from(b).is_digit(radix);
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'_' {
            let start = at;
            while bytes.get(at) == Some(&b'_') {
                at += 1;
            }
            if start == 0 || !digit(bytes[start - 1]) || !bytes.get(at).is_some_and(|b| digit(*b)) {
                return None;
            }
        } else {
            output.push(char::from(bytes[at]));
            at += 1;
        }
    }
    Some(output)
}

fn widen(value: NbtValue, tag: NbtTag) -> Option<NbtValue> {
    match (value, tag) {
        (v, t) if v.tag() == t => Some(v),
        (NbtValue::Byte(n), NbtTag::Int) => Some(NbtValue::Int(i32::from(n))),
        (NbtValue::Short(n), NbtTag::Int) => Some(NbtValue::Int(i32::from(n))),
        (NbtValue::Byte(n), NbtTag::Long) => Some(NbtValue::Long(i64::from(n))),
        (NbtValue::Short(n), NbtTag::Long) => Some(NbtValue::Long(i64::from(n))),
        (NbtValue::Int(n), NbtTag::Long) => Some(NbtValue::Long(i64::from(n))),
        _ => None,
    }
}

impl super::Parser<'_> {
    pub(super) fn modern_escape(&mut self, escaped: u8) -> Result<char, super::SnbtError> {
        use super::SnbtErrorKind::InvalidEscape;
        self.offset += 1;
        Ok(match escaped {
            b'\'' | b'"' | b'\\' => char::from(escaped),
            b'b' => '\u{0008}',
            b's' => ' ',
            b't' => '\t',
            b'n' => '\n',
            b'f' => '\u{000c}',
            b'r' => '\r',
            b'x' => char::from_u32(self.escape_hex(2)?).ok_or_else(|| self.fail(InvalidEscape))?,
            b'U' => char::from_u32(self.escape_hex(8)?).ok_or_else(|| self.fail(InvalidEscape))?,
            b'u' => {
                let mut code = self.escape_hex(4)?;
                if (0xd800..=0xdbff).contains(&code) {
                    if !self.take(b'\\') || !self.take(b'u') {
                        return Err(self.fail(InvalidEscape));
                    }
                    let low = self.escape_hex(4)?;
                    if !(0xdc00..=0xdfff).contains(&low) {
                        return Err(self.fail(InvalidEscape));
                    }
                    code = 0x10000 + ((code - 0xd800) << 10) + low - 0xdc00;
                }
                char::from_u32(code).ok_or_else(|| self.fail(InvalidEscape))?
            }
            // Named Unicode escapes depend on the target Java Unicode table.
            // Do not guess or silently preserve an unknown character name.
            _ => return Err(self.fail(InvalidEscape)),
        })
    }

    fn escape_hex(&mut self, len: usize) -> Result<u32, super::SnbtError> {
        use super::SnbtErrorKind::InvalidEscape;
        let mut code = 0;
        for _ in 0..len {
            let digit = self
                .peek()
                .and_then(|b| char::from(b).to_digit(16))
                .ok_or_else(|| self.fail(InvalidEscape))?;
            code = (code << 4) | digit;
            self.offset += 1;
        }
        Ok(code)
    }
}
