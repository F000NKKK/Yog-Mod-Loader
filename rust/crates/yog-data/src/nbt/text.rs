//! Modified UTF-8, the string encoding used by Java DataInput/DataOutput.

pub(super) fn decode(bytes: &[u8]) -> Option<String> {
    if !bytes.contains(&0)
        && let Ok(text) = std::str::from_utf8(bytes)
        && !text.chars().any(|c| u32::from(c) > 0xffff)
    {
        return Some(text.to_owned());
    }
    let mut units = Vec::with_capacity(bytes.len());
    let mut input = bytes.iter().copied();
    while let Some(first) = input.next() {
        let unit = match first {
            1..=0x7f => u16::from(first),
            0xc0..=0xdf => {
                let next = continuation(input.next()?)?;
                let unit = (u16::from(first & 0x1f) << 6) | next;
                if unit != 0 && unit < 0x80 {
                    return None;
                }
                unit
            }
            0xe0..=0xef => {
                let second = continuation(input.next()?)?;
                let third = continuation(input.next()?)?;
                let unit = (u16::from(first & 0x0f) << 12) | (second << 6) | third;
                if unit < 0x800 {
                    return None;
                }
                unit
            }
            _ => return None,
        };
        units.push(unit);
    }
    String::from_utf16(&units).ok()
}

fn continuation(byte: u8) -> Option<u16> {
    (byte & 0xc0 == 0x80).then_some(u16::from(byte & 0x3f))
}

pub(super) fn encode(value: &str) -> Option<Vec<u8>> {
    let len = value.encode_utf16().try_fold(0usize, |total, unit| {
        let width = match unit {
            1..=0x7f => 1,
            0..=0x7ff => 2,
            _ => 3,
        };
        total.checked_add(width)
    })?;
    u16::try_from(len).ok()?;
    let mut bytes = Vec::with_capacity(len);
    for unit in value.encode_utf16() {
        match unit {
            1..=0x7f => bytes.push(unit as u8),
            0..=0x7ff => {
                bytes.push(0xc0 | (unit >> 6) as u8);
                bytes.push(0x80 | (unit & 0x3f) as u8);
            }
            _ => {
                bytes.push(0xe0 | (unit >> 12) as u8);
                bytes.push(0x80 | ((unit >> 6) & 0x3f) as u8);
                bytes.push(0x80 | (unit & 0x3f) as u8);
            }
        }
    }
    Some(bytes)
}
