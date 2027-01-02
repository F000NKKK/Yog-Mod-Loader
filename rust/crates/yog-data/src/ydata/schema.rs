use crate::{
    DataLimits, DataValue, Reader, Schema, Shape, Value, ValueRef, binary,
    frame::Unpacker,
    schema::{NamedType, read_named},
};

impl NamedType for DataValue {
    const NAME: &'static str = yog_ids::typed::DATA_VALUE;
    type Stored = Value;

    fn to_stored(&self) -> Value {
        super::write::wire_model(self)
    }

    fn from_stored(stored: Value) -> Option<Self> {
        super::read::model(stored, DataLimits::default()).ok()
    }
}

impl Schema for DataValue {
    fn shape() -> Shape {
        Shape::named::<Self>()
    }

    fn read(value: &ValueRef<'_>, reader: &mut Reader<'_>) -> Option<Self> {
        read_named(value, reader)
    }

    fn write(&self) -> Value {
        self.to_stored()
    }

    fn unpack(unpacker: &mut Unpacker<'_>) -> Option<Self> {
        // Tagged frames omit the document header. Restore it for the same
        // bounded codec used for files, and reject oversized input first.
        let body = unpacker.bytes()?;
        let limits = DataLimits::default();
        let size = body.len().checked_add(binary::MAGIC.len() + 1)?;
        if size > limits.max_bytes {
            return None;
        }
        let mut bytes = Vec::with_capacity(size);
        bytes.extend_from_slice(binary::MAGIC);
        bytes.push(binary::VERSION);
        bytes.extend_from_slice(body);
        super::decode(&bytes, limits).ok()
    }
}
