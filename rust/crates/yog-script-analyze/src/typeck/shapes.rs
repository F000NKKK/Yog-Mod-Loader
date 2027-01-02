//! Yog's shapes (yog-data's description of a value) as Yog Script's types.

use yog_data::Shape;

use super::model::Type;
use yog_script_ids::system::{DICTIONARY, LIST};

impl Type {
    /// Raw request bytes use the language's unsigned byte array, rather
    /// than a framed List of numbers. Other request shapes keep their usual type.
    pub(crate) fn of_request_shape(shape: &Shape) -> Type {
        match shape {
            Shape::Bytes => Type::Array(Box::new(Type::U8), 1),
            _ => Self::of_shape(shape),
        }
    }

    /// The type a value of `shape` has in a `.ys`.
    pub(crate) fn of_shape(shape: &Shape) -> Type {
        match shape {
            Shape::Bool => Type::Bool,
            Shape::Int { min, max } => {
                if *min >= i64::from(i32::MIN) && *max <= i64::from(i32::MAX) {
                    Type::I32
                } else {
                    Type::I64
                }
            }
            Shape::Float { bits } if *bits <= u32::BITS => Type::F32,
            Shape::Float { .. } => Type::F64,
            Shape::Str | Shape::Atom => Type::String,
            Shape::Named(n) if n.name() == yog_ids::typed::TEXT => {
                Type::own(yog_script_ids::system::TEXT_TYPE.to_string())
            }
            Shape::Ref { kinds: [tag], .. } if *tag == yog_ids::typed::TAG => {
                Type::Tag(String::new())
            }
            Shape::Ref { kinds: [kind], .. } => Type::Content((*kind).to_string()),
            Shape::List(inner) => Type::Own(LIST.into(), vec![Type::of_shape(&inner())]),
            Shape::Map(inner) => Type::Own(
                DICTIONARY.into(),
                vec![Type::String, Type::of_shape(&inner())],
            ),
            Shape::Optional(inner) => Type::of_shape(&inner()).nullable(),
            Shape::Struct(s) => Type::Yog(s.name.to_string()),
            Shape::Enum(e) => Type::Yog(e.name.to_string()),
            _ => Type::Unknown,
        }
    }
}
