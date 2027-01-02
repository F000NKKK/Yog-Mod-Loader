use std::{
    collections::BTreeMap,
    hash::{Hash, Hasher},
};

/// Exact value kinds common to Minecraft data adapters and Yog Data.
/// The assigned discriminants preserve the established game-data schema.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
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
/// Equality compares exact stored values, including floating-point bit patterns.
/// This is distinct from arithmetic floating-point comparison.
#[derive(Clone, Debug)]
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

    /// Merge two compound roots, recursively combining compound children.
    ///
    /// All other values, including arrays and typed lists, are replaced
    /// whole. Fields absent from the patch remain untouched. Returns None
    /// if either root is not a compound. Both trees are consumed so existing
    /// values and buffers can be moved rather than cloned.
    #[must_use]
    pub fn merged(self, patch: Self) -> Option<Self> {
        let (Self::Compound(mut base), Self::Compound(patch)) = (self, patch) else {
            return None;
        };
        merge_fields(&mut base, patch);
        Some(Self::Compound(base))
    }

    /// Read the exact numeric kind; no coercion or truncation.
    #[must_use]
    pub fn try_byte(&self) -> Option<i8> {
        match self {
            Self::Byte(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn try_short(&self) -> Option<i16> {
        match self {
            Self::Short(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn try_int(&self) -> Option<i32> {
        match self {
            Self::Int(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn try_long(&self) -> Option<i64> {
        match self {
            Self::Long(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn try_float(&self) -> Option<f32> {
        match self {
            Self::Float(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn try_double(&self) -> Option<f64> {
        match self {
            Self::Double(value) => Some(*value),
            _ => None,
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

/// Recursively merge compound children; all other kinds replace the old value.
fn merge_fields(base: &mut DataCompound, patch: DataCompound) {
    use std::collections::btree_map::Entry;
    for (key, value) in patch {
        match (base.entry(key), value) {
            (Entry::Occupied(mut entry), DataValue::Compound(fields)) => {
                if let DataValue::Compound(current) = entry.get_mut() {
                    merge_fields(current, fields);
                } else {
                    entry.insert(DataValue::Compound(fields));
                }
            }
            (Entry::Occupied(mut entry), value) => {
                entry.insert(value);
            }
            (Entry::Vacant(entry), value) => {
                entry.insert(value);
            }
        }
    }
}

impl PartialEq for DataValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Byte(a), Self::Byte(b)) => a == b,
            (Self::Short(a), Self::Short(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Long(a), Self::Long(b)) => a == b,
            (Self::Float(a), Self::Float(b)) => a.to_bits() == b.to_bits(),
            (Self::Double(a), Self::Double(b)) => a.to_bits() == b.to_bits(),
            (Self::ByteArray(a), Self::ByteArray(b)) => a == b,
            (Self::String(a), Self::String(b)) => a == b,
            (Self::List(a), Self::List(b)) => a == b,
            (Self::Compound(a), Self::Compound(b)) => a == b,
            (Self::IntArray(a), Self::IntArray(b)) => a == b,
            (Self::LongArray(a), Self::LongArray(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for DataValue {}

impl Hash for DataValue {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.kind().hash(state);
        match self {
            Self::Byte(value) => value.hash(state),
            Self::Short(value) => value.hash(state),
            Self::Int(value) => value.hash(state),
            Self::Long(value) => value.hash(state),
            Self::Float(value) => value.to_bits().hash(state),
            Self::Double(value) => value.to_bits().hash(state),
            Self::ByteArray(value) => value.hash(state),
            Self::String(value) => value.hash(state),
            Self::List(value) => value.hash(state),
            Self::Compound(value) => value.hash(state),
            Self::IntArray(value) => value.hash(state),
            Self::LongArray(value) => value.hash(state),
        }
    }
}

/// A homogeneous data list. An empty list retains its declared element type.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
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
