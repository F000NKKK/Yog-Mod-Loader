use super::{MAX_DEPTH, NbtError, NbtErrorKind};
use crate::nbt::{NbtCompound, NbtList, NbtTag, NbtValue, text};

/// Encode an uncompressed Java Edition named file root compound.
pub fn write_named(name: &str, compound: &NbtCompound) -> Result<Vec<u8>, NbtError> {
    let mut writer = Writer::new();
    writer.string(name)?;
    writer.compound(compound, 1)?;
    Ok(writer.bytes)
}

/// Encode an anonymous root compound for modern Java Edition network use.
pub fn write_network(compound: &NbtCompound) -> Result<Vec<u8>, NbtError> {
    let mut writer = Writer::new();
    writer.compound(compound, 1)?;
    Ok(writer.bytes)
}

struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    fn new() -> Self {
        Self {
            bytes: vec![NbtTag::Compound as u8],
        }
    }

    fn fail(&self, kind: NbtErrorKind) -> NbtError {
        NbtError {
            offset: self.bytes.len(),
            kind,
        }
    }

    fn depth(&self, depth: usize) -> Result<(), NbtError> {
        if depth > MAX_DEPTH {
            Err(self.fail(NbtErrorKind::DepthLimit))
        } else {
            Ok(())
        }
    }

    fn string(&mut self, value: &str) -> Result<(), NbtError> {
        let bytes = text::encode(value).ok_or_else(|| self.fail(NbtErrorKind::InvalidString))?;
        let len = u16::try_from(bytes.len()).map_err(|_| self.fail(NbtErrorKind::InvalidLength))?;
        self.bytes.extend_from_slice(&len.to_be_bytes());
        self.bytes.extend_from_slice(&bytes);
        Ok(())
    }

    fn length(&mut self, len: usize) -> Result<(), NbtError> {
        let len = i32::try_from(len).map_err(|_| self.fail(NbtErrorKind::InvalidLength))?;
        self.bytes.extend_from_slice(&len.to_be_bytes());
        Ok(())
    }

    fn compound(&mut self, compound: &NbtCompound, depth: usize) -> Result<(), NbtError> {
        self.depth(depth)?;
        for (name, value) in compound {
            self.bytes.push(value.tag() as u8);
            self.string(name)?;
            self.value(value, depth + 1)?;
        }
        self.bytes.push(NbtTag::End as u8);
        Ok(())
    }

    fn list(&mut self, list: &NbtList, depth: usize) -> Result<(), NbtError> {
        self.depth(depth)?;
        self.bytes.push(list.element_tag() as u8);
        self.length(list.values().len())?;
        for value in list.values() {
            self.value(value, depth + 1)?;
        }
        Ok(())
    }

    fn array<T, const N: usize>(
        &mut self,
        values: &[T],
        encode: impl Fn(T) -> [u8; N],
    ) -> Result<(), NbtError>
    where
        T: Copy,
    {
        self.length(values.len())?;
        for value in values {
            self.bytes.extend_from_slice(&encode(*value));
        }
        Ok(())
    }

    fn value(&mut self, value: &NbtValue, depth: usize) -> Result<(), NbtError> {
        match value {
            NbtValue::Byte(v) => self.bytes.extend_from_slice(&v.to_be_bytes()),
            NbtValue::Short(v) => self.bytes.extend_from_slice(&v.to_be_bytes()),
            NbtValue::Int(v) => self.bytes.extend_from_slice(&v.to_be_bytes()),
            NbtValue::Long(v) => self.bytes.extend_from_slice(&v.to_be_bytes()),
            NbtValue::Float(v) => self.bytes.extend_from_slice(&v.to_be_bytes()),
            NbtValue::Double(v) => self.bytes.extend_from_slice(&v.to_be_bytes()),
            NbtValue::ByteArray(v) => self.array(v, i8::to_be_bytes)?,
            NbtValue::String(v) => self.string(v)?,
            NbtValue::List(v) => self.list(v, depth)?,
            NbtValue::Compound(v) => self.compound(v, depth)?,
            NbtValue::IntArray(v) => self.array(v, i32::to_be_bytes)?,
            NbtValue::LongArray(v) => self.array(v, i64::to_be_bytes)?,
        }
        Ok(())
    }
}
