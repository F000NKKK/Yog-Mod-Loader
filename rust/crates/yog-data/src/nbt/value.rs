use std::collections::BTreeMap;

/// The Java Edition NBT wire tag IDs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum NbtTag {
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

impl NbtTag {
    pub(super) fn from_id(id: u8) -> Option<Self> {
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
    pub(super) fn minimum_width(self) -> usize {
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
pub type NbtCompound = BTreeMap<String, NbtValue>;

/// One typed NBT payload. TAG_End is a terminator, not a value.
#[derive(Clone, Debug, PartialEq)]
pub enum NbtValue {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    List(NbtList),
    Compound(NbtCompound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl NbtValue {
    /// This value's exact binary tag, including the distinction between arrays and lists.
    #[must_use]
    pub fn tag(&self) -> NbtTag {
        match self {
            Self::Byte(_) => NbtTag::Byte,
            Self::Short(_) => NbtTag::Short,
            Self::Int(_) => NbtTag::Int,
            Self::Long(_) => NbtTag::Long,
            Self::Float(_) => NbtTag::Float,
            Self::Double(_) => NbtTag::Double,
            Self::ByteArray(_) => NbtTag::ByteArray,
            Self::String(_) => NbtTag::String,
            Self::List(_) => NbtTag::List,
            Self::Compound(_) => NbtTag::Compound,
            Self::IntArray(_) => NbtTag::IntArray,
            Self::LongArray(_) => NbtTag::LongArray,
        }
    }
}

/// A homogeneous NBT list. An empty list retains its declared wire element type.
#[derive(Clone, Debug, PartialEq)]
pub struct NbtList {
    tag: NbtTag,
    values: Vec<NbtValue>,
}

impl NbtList {
    /// Construct a homogeneous list; heterogeneous values are refused.
    #[must_use]
    pub fn new(tag: NbtTag, values: Vec<NbtValue>) -> Option<Self> {
        if values.iter().all(|value| value.tag() == tag) {
            Some(Self { tag, values })
        } else {
            None
        }
    }

    /// Its declared element type.
    #[must_use]
    pub fn element_tag(&self) -> NbtTag {
        self.tag
    }

    /// The stored values, borrowed without copying.
    #[must_use]
    pub fn values(&self) -> &[NbtValue] {
        &self.values
    }

    /// Take ownership of the list's values.
    #[must_use]
    pub fn into_values(self) -> Vec<NbtValue> {
        self.values
    }
}
