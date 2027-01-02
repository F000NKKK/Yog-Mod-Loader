use std::{borrow::Cow, fmt};
use yog_sync::Arc;

use super::{EventId, LogLevel};

/// Detached scalar state. Primitive values retain their type and full
/// precision; static text does not need an allocation.
#[derive(Debug, Clone, PartialEq)]
pub enum LogValue {
    Null,
    Bool(bool),
    I8(i8),
    I16(i16),
    I32(i32),
    I64(i64),
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
    F32(f32),
    F64(f64),
    Text(Cow<'static, str>),
}

impl fmt::Display for LogValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool(value) => value.fmt(f),
            Self::I8(value) => value.fmt(f),
            Self::I16(value) => value.fmt(f),
            Self::I32(value) => value.fmt(f),
            Self::I64(value) => value.fmt(f),
            Self::U8(value) => value.fmt(f),
            Self::U16(value) => value.fmt(f),
            Self::U32(value) => value.fmt(f),
            Self::U64(value) => value.fmt(f),
            Self::F32(value) => value.fmt(f),
            Self::F64(value) => value.fmt(f),
            Self::Text(value) => f.write_str(value),
        }
    }
}

// Conversion preserves the primitive's width and never boxes or widens it.
macro_rules! primitive_log_values {
    ($($primitive:ty => $variant:ident),* $(,)?) => {
        $(impl From<$primitive> for LogValue {
            fn from(value: $primitive) -> Self {
                Self::$variant(value)
            }
        })*
    };
}

primitive_log_values!(
    bool => Bool,
    i8 => I8,
    i16 => I16,
    i32 => I32,
    i64 => I64,
    u8 => U8,
    u16 => U16,
    u32 => U32,
    u64 => U64,
    f32 => F32,
    f64 => F64,
);

/// One named value, retaining original order and spelling.
#[derive(Debug, Clone, PartialEq)]
pub struct LogField {
    pub name: Cow<'static, str>,
    pub value: LogValue,
}

/// Captured only after admission. The original template may be static or
/// owned; values are detached from mutable producer state.
#[derive(Debug, Clone, PartialEq)]
pub struct StructuredLogPayload {
    pub event_id: EventId,
    pub message: String,
    pub error: Option<String>,
    pub template: Option<Cow<'static, str>>,
    pub fields: Vec<LogField>,
}

/// The portable full-level record. Old LogEvent struct literals and the
/// three-level host ABI remain unchanged. A bound category shares its name
/// between records instead of cloning the string for each event.
#[derive(Debug, Clone, PartialEq)]
pub struct StructuredLogEvent {
    pub level: LogLevel,
    pub category: Arc<str>,
    pub event_id: EventId,
    pub message: String,
    pub error: Option<String>,
    pub template: Option<Cow<'static, str>>,
    pub fields: Vec<LogField>,
}

impl StructuredLogEvent {
    /// Preserve duplicate fields in the record. A name lookup selects the
    /// last value, matching configuration's last-wins convention.
    #[must_use]
    pub fn field(&self, name: &str) -> Option<&LogValue> {
        self.fields
            .iter()
            .rev()
            .find(|field| field.name == name)
            .map(|field| &field.value)
    }
}
