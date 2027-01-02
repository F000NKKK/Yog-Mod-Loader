use std::collections::BTreeMap;

/// Exact value kinds common to Minecraft data adapters and Yog Data.
/// The assigned discriminants preserve the established game-data schema.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum DataKind {
    End = 0,
    Byte = 1,
    Short = 2,
    Int = 3,
    Long = 4,
    Float = 5,
    Double = 6,
    ByteArray = 7,
    String = 8,
    List = 9,
    Compound = 10,
    IntArray = 11,
    LongArray = 12,
}

impl DataKind {
    pub(crate) fn from_id(id: u8) -> Option<Self> {
        Some(match id {
            0 => Self::End,
            1 => Self::Byte,
            2 => Self::Short,
            3 => Self::Int,
            4 => Self::Long,
            5 => Self::Float,
            6 => Self::Double,
            7 => Self::ByteArray,
            8 => Self::String,
            9 => Self::List,
            10 => Self::Compound,
            11 => Self::IntArray,
            12 => Self::LongArray,
            _ => return None,
        })
    }

    /// The minimum payload width of one value of this type.
    pub(crate) fn minimum_width(self) -> usize {
        match self {
            Self::End => 0,
            Self::Byte | Self::Compound => 1,
            Self::Short | Self::String => 2,
            Self::Int | Self::Float | Self::ByteArray | Self::IntArray | Self::LongArray => 4,
            Self::Long | Self::Double => 8,
            Self::List => 5,
        }
    }
}

/// A compound's named fields. Duplicate wire names resolve to the last value.
pub type DataCompound = BTreeMap<String, DataValue>;

/// A lossless game-data value, independent of Minecraft storage encoding.
/// End marks an untyped empty list; it is not itself a value.
#[derive(Clone, Debug, PartialEq)]
pub enum DataValue {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    List(DataList),
    Compound(DataCompound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl DataValue {
    /// A named child, borrowed without cloning the value.
    #[must_use]
    pub fn field(&self, key: &str) -> Option<&Self> {
        self.as_compound()?.get(key)
    }

    /// The compound's fields, if this value is a compound.
    #[must_use]
    pub fn as_compound(&self) -> Option<&DataCompound> {
        match self {
            Self::Compound(fields) => Some(fields),
            _ => None,
        }
    }

    /// Take ownership of a compound's fields without copying.
    /// Returns the original value if it is not a compound.
    pub fn into_compound(self) -> Result<DataCompound, Self> {
        match self {
            Self::Compound(fields) => Ok(fields),
            other => Err(other),
        }
    }

    /// Access text without copying or coercing numeric types.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    /// This value's exact kind, including the distinction between arrays and lists.
    #[must_use]
    pub fn kind(&self) -> DataKind {
        match self {
            Self::Byte(_) => DataKind::Byte,
            Self::Short(_) => DataKind::Short,
            Self::Int(_) => DataKind::Int,
            Self::Long(_) => DataKind::Long,
            Self::Float(_) => DataKind::Float,
            Self::Double(_) => DataKind::Double,
            Self::ByteArray(_) => DataKind::ByteArray,
            Self::String(_) => DataKind::String,
            Self::List(_) => DataKind::List,
            Self::Compound(_) => DataKind::Compound,
            Self::IntArray(_) => DataKind::IntArray,
            Self::LongArray(_) => DataKind::LongArray,
        }
    }
    /// The external NBT tag for this value; identical to its canonical kind.
    #[must_use]
    pub fn tag(&self) -> DataKind {
        self.kind()
    }
}

/// A homogeneous data list. An empty list retains its declared element type.
#[derive(Clone, Debug, PartialEq)]
pub struct DataList {
    tag: DataKind,
    values: Vec<DataValue>,
}

impl DataList {
    /// Construct a homogeneous list; heterogeneous values are refused.
    #[must_use]
    pub fn new(tag: DataKind, values: Vec<DataValue>) -> Option<Self> {
        if values.iter().all(|value| value.kind() == tag) {
            Some(Self { tag, values })
        } else {
            None
        }
    }

    /// Its declared element type.
    #[must_use]
    pub fn element_tag(&self) -> DataKind {
        self.tag
    }

    /// The stored values, borrowed without copying.
    #[must_use]
    pub fn values(&self) -> &[DataValue] {
        &self.values
    }

    /// Take ownership of the list's values.
    #[must_use]
    pub fn into_values(self) -> Vec<DataValue> {
        self.values
    }
}
