//! The native provider's typed wire contract. Argument names and order match
//! the JVM compiler's generated request record, even for one argument.

use std::fmt;
use yog_script_analyze::ast::{Method, Type, TypeKind};

use super::Result;

/// The scalar subset shared by native lowering and service serialization.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scalar {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    Bool,
}

impl Scalar {
    // These are the original reflective JVM service carriers. Wider
    // service signatures require an explicit codec on the JVM.
    fn legacy(self) -> bool {
        matches!(self, Self::I32 | Self::I64 | Self::F64 | Self::Bool)
    }

    pub(super) fn parse(ty: &Type) -> Result<Self> {
        let TypeKind::Path { path, args } = &ty.kind else {
            return Err("unsupported native type".into());
        };
        if path.len() != 1 || !args.is_empty() {
            return Err("unsupported native type".into());
        }
        match path[0].text.as_str() {
            "i8" => Ok(Self::I8),
            "i16" => Ok(Self::I16),
            "u8" => Ok(Self::U8),
            "u16" => Ok(Self::U16),
            "u32" => Ok(Self::U32),
            "u64" => Ok(Self::U64),
            "f32" => Ok(Self::F32),
            "i32" => Ok(Self::I32),
            "i64" => Ok(Self::I64),
            "f64" => Ok(Self::F64),
            "bool" => Ok(Self::Bool),
            name => Err(format!("unsupported native type: {name}")),
        }
    }
}

impl fmt::Display for Scalar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::F32 => "f32",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::F64 => "f64",
            Self::Bool => "bool",
        })
    }
}

/// One type that may cross a native service boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WireType {
    Scalar(Scalar),
    Array(Scalar),
}

impl WireType {
    pub(super) fn parse(ty: &Type) -> Result<Self> {
        match &ty.kind {
            TypeKind::Array { item, rank: 1 } => {
                if matches!(item.kind, TypeKind::Array { .. }) {
                    return Err("nested native arrays are not supported".into());
                }
                let scalar = Scalar::parse(item)?;
                if !scalar.legacy() {
                    return Err("native service array requires an exact shared wire codec".into());
                }
                Ok(Self::Array(scalar))
            }
            _ => Ok(Self::Scalar(Scalar::parse(ty)?)),
        }
    }
}

impl fmt::Display for WireType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scalar(ty) => fmt::Display::fmt(ty, f),
            Self::Array(ty) => write!(f, "Vec<{ty}>"),
        }
    }
}

/// One named field of the JVM-compatible request record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderParameter {
    pub name: String,
    pub ty: WireType,
}

/// A validated `[Provide]` method's public native symbol and wire types.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Provider {
    pub symbol: String,
    pub parameters: Vec<ProviderParameter>,
    pub reply: WireType,
}

impl Provider {
    pub(super) fn read(symbol: String, method: &Method) -> Result<Self> {
        let reply = method
            .ret
            .as_ref()
            .ok_or("native provider needs a result")?;
        let parameters = method
            .params
            .iter()
            .map(|parameter| {
                Ok(ProviderParameter {
                    name: parameter.name.text.clone(),
                    ty: WireType::parse(&parameter.ty)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let reply = WireType::parse(reply)?;
        let types = parameters.iter().map(|p| p.ty).chain([reply]);
        if types.clone().any(|t| matches!(t, WireType::Array(_)))
            && types
                .clone()
                .any(|t| matches!(t, WireType::Scalar(s) if !s.legacy()))
        {
            return Err(
                "mixed-width native service arrays require an exact shared wire codec".into(),
            );
        }
        Ok(Self {
            symbol,
            parameters,
            reply,
        })
    }
}
