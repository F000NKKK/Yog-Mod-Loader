use super::{MAX_DEPTH, NbtError, NbtErrorKind, NbtReadLimits};
use crate::nbt::{NbtCompound, NbtList, NbtTag, NbtValue, text};

/// Read a complete named root compound, the form used in Java Edition NBT files.
/// The input must already have been decompressed.
pub fn read_named(bytes: &[u8], limits: NbtReadLimits) -> Result<(String, NbtCompound), NbtError> {
    let mut reader = Reader::new(bytes, limits)?;
    reader.root()?;
    let name = reader.string()?;
    let compound = reader.compound(1)?;
    reader.finish()?;
    Ok((name, compound))
}

/// Read a complete anonymous root compound, the modern Java Edition network form.
pub fn read_network(bytes: &[u8], limits: NbtReadLimits) -> Result<NbtCompound, NbtError> {
    let mut reader = Reader::new(bytes, limits)?;
    reader.root()?;
    let compound = reader.compound(1)?;
    reader.finish()?;
    Ok(compound)
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
    remaining_values: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8], limits: NbtReadLimits) -> Result<Self, NbtError> {
        if bytes.len() > limits.max_bytes {
            return Err(NbtError {
                offset: 0,
                kind: NbtErrorKind::ByteLimit,
            });
        }
        Ok(Self {
            bytes,
            offset: 0,
            remaining_values: limits.max_values,
        })
    }

    fn fail(&self, kind: NbtErrorKind) -> NbtError {
        NbtError {
            offset: self.offset,
            kind,
        }
    }

    fn finish(&self) -> Result<(), NbtError> {
        if self.offset == self.bytes.len() {
            Ok(())
        } else {
            Err(self.fail(NbtErrorKind::TrailingInput))
        }
    }

    fn root(&mut self) -> Result<(), NbtError> {
        if self.tag()? != NbtTag::Compound {
            return Err(self.fail(NbtErrorKind::ExpectedCompound));
        }
        self.consume_value()
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], NbtError> {
        let end = self
            .offset
            .checked_add(count)
            .ok_or_else(|| self.fail(NbtErrorKind::InvalidLength))?;
        let bytes = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(|| self.fail(NbtErrorKind::UnexpectedEnd))?;
        self.offset = end;
        Ok(bytes)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], NbtError> {
        self.take(N)?
            .try_into()
            .map_err(|_| self.fail(NbtErrorKind::UnexpectedEnd))
    }

    fn tag(&mut self) -> Result<NbtTag, NbtError> {
        let [id] = self.fixed()?;
        NbtTag::from_id(id).ok_or_else(|| self.fail(NbtErrorKind::InvalidTag))
    }

    fn string(&mut self) -> Result<String, NbtError> {
        let len = usize::from(u16::from_be_bytes(self.fixed()?));
        let offset = self.offset;
        text::decode(self.take(len)?).ok_or(NbtError {
            offset,
            kind: NbtErrorKind::InvalidString,
        })
    }

    fn length(&mut self, minimum_width: usize) -> Result<usize, NbtError> {
        let len = usize::try_from(i32::from_be_bytes(self.fixed()?))
            .map_err(|_| self.fail(NbtErrorKind::InvalidLength))?;
        if len
            .checked_mul(minimum_width)
            .is_none_or(|needed| needed > self.bytes.len() - self.offset)
        {
            return Err(self.fail(NbtErrorKind::UnexpectedEnd));
        }
        Ok(len)
    }

    fn consume_value(&mut self) -> Result<(), NbtError> {
        self.remaining_values = self
            .remaining_values
            .checked_sub(1)
            .ok_or_else(|| self.fail(NbtErrorKind::ValueLimit))?;
        Ok(())
    }

    fn depth(&self, depth: usize) -> Result<(), NbtError> {
        if depth > MAX_DEPTH {
            Err(self.fail(NbtErrorKind::DepthLimit))
        } else {
            Ok(())
        }
    }

    fn compound(&mut self, depth: usize) -> Result<NbtCompound, NbtError> {
        self.depth(depth)?;
        let mut fields = NbtCompound::new();
        loop {
            let tag = self.tag()?;
            if tag == NbtTag::End {
                return Ok(fields);
            }
            let name = self.string()?;
            let value = self.value(tag, depth + 1)?;
            fields.insert(name, value);
        }
    }

    fn list(&mut self, depth: usize) -> Result<NbtList, NbtError> {
        self.depth(depth)?;
        let tag = self.tag()?;
        let len = self.length(tag.minimum_width())?;
        if tag == NbtTag::End && len != 0 {
            return Err(self.fail(NbtErrorKind::InvalidList));
        }
        if len > self.remaining_values {
            return Err(self.fail(NbtErrorKind::ValueLimit));
        }
        // Do not reserve a potentially amplified allocation based solely on a wire count.
        let mut values = Vec::new();
        for _ in 0..len {
            values.push(self.value(tag, depth + 1)?);
        }
        NbtList::new(tag, values).ok_or_else(|| self.fail(NbtErrorKind::InvalidList))
    }

    fn array<T, const N: usize>(
        &mut self,
        decode: impl Fn([u8; N]) -> T,
    ) -> Result<Vec<T>, NbtError> {
        let len = self.length(N)?;
        (0..len).map(|_| self.fixed::<N>().map(&decode)).collect()
    }

    fn value(&mut self, tag: NbtTag, depth: usize) -> Result<NbtValue, NbtError> {
        self.consume_value()?;
        Ok(match tag {
            NbtTag::End => return Err(self.fail(NbtErrorKind::InvalidTag)),
            NbtTag::Byte => NbtValue::Byte(i8::from_be_bytes(self.fixed()?)),
            NbtTag::Short => NbtValue::Short(i16::from_be_bytes(self.fixed()?)),
            NbtTag::Int => NbtValue::Int(i32::from_be_bytes(self.fixed()?)),
            NbtTag::Long => NbtValue::Long(i64::from_be_bytes(self.fixed()?)),
            NbtTag::Float => NbtValue::Float(f32::from_be_bytes(self.fixed()?)),
            NbtTag::Double => NbtValue::Double(f64::from_be_bytes(self.fixed()?)),
            NbtTag::ByteArray => NbtValue::ByteArray(self.array(i8::from_be_bytes)?),
            NbtTag::String => NbtValue::String(self.string()?),
            NbtTag::List => NbtValue::List(self.list(depth)?),
            NbtTag::Compound => NbtValue::Compound(self.compound(depth)?),
            NbtTag::IntArray => NbtValue::IntArray(self.array(i32::from_be_bytes)?),
            NbtTag::LongArray => NbtValue::LongArray(self.array(i64::from_be_bytes)?),
        })
    }
}
