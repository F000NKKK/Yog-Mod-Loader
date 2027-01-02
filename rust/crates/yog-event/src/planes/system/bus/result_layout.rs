//! Exact Rust payload types, complementary to the wire schema.
//!
//! A Shape describes allowed wire values, not the original language's
//! storage type. In particular u64 and usize may have the same Shape.
//! Only known Rust types and exported named records supply this metadata.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    hash::BuildHasher,
    marker::PhantomData,
};

use yog_data::{Schema, Shape, ShapeDoc};

mod tagged;
pub use tagged::{RustTaggedVariant, RustVariantLayout, VariantPayload};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Schema)]
pub enum RustScalar {
    Unit,
    Bool,
    I8,
    I16,
    I32,
    I64,
    Isize,
    U8,
    U16,
    U32,
    U64,
    Usize,
    F32,
    F64,
    String,
}

/// A named field's source name, wire key and exact authored type.
/// Requiredness is obtained from the compiled Schema, not Rust spelling.
#[derive(Debug, Clone, PartialEq, Schema)]
pub struct RustFieldLayout {
    pub rust_name: String,
    pub wire_name: String,
    pub required: bool,
    pub layout: RustLayout,
}

/// The outer tuple schema is List(Any); each positional element has its
/// own compiled schema and exact Rust storage type, including named records.
#[derive(Debug, Clone, PartialEq, Schema)]
pub struct RustTupleElement {
    pub layout: RustLayout,
    pub shape: ShapeDoc,
}

/// A unit enum case retains source and wire names; ordered cases also preserve packed frames.
#[derive(Debug, Clone, PartialEq, Eq, Schema)]
pub struct RustEnumVariant {
    pub rust_name: String,
    pub wire_name: String,
}

/// Exact, finite, supported Rust types. This does not describe the wire
/// encoding (e.g. a vector of bytes can use a special representation).
#[derive(Debug, Clone, PartialEq, Schema)]
#[data(tag = "kind")]
pub enum RustLayout {
    Scalar {
        scalar: RustScalar,
    },
    Optional {
        of: Box<RustLayout>,
    },
    List {
        of: Box<RustLayout>,
    },
    Tuple {
        items: Vec<RustTupleElement>,
    },
    Record {
        name: String,
        fields: Vec<RustFieldLayout>,
    },
    UnitEnum {
        name: String,
        variants: Vec<RustEnumVariant>,
    },
    /// A dictionary with exact string keys and recursively described values.
    Map {
        of: Box<RustLayout>,
    },
    /// A tagged enum with exact payload and wire names for each case.
    TaggedEnum {
        name: String,
        tag: String,
        variants: Vec<RustTaggedVariant>,
    },
}

/// Kept separate from ResultImportContract and the live bus descriptor.
#[derive(Debug, Clone, PartialEq, Schema)]
pub struct ResultImportLayout {
    pub address: String,
    pub success: RustLayout,
    pub error: RustLayout,
}

/// Exact declared parameter type; the enclosing import contract still owns
/// the packed request schema and distinguishes lone from multi-argument calls.
#[derive(Debug, Clone, PartialEq, Schema)]
pub struct RustParameterLayout {
    pub name: String,
    pub layout: RustLayout,
}

#[derive(Debug, Clone, PartialEq, Schema)]
pub struct ImportRequestLayout {
    pub address: String,
    pub parameters: Vec<RustParameterLayout>,
}

impl ImportRequestLayout {
    /// Preserve declaration order, refusing any unsupported parameter.
    #[doc(hidden)]
    pub fn from_parameters(
        address: String,
        parameters: Vec<(&str, Option<RustLayout>)>,
    ) -> Option<Self> {
        let parameters = parameters
            .into_iter()
            .map(|(name, layout)| {
                Some(RustParameterLayout {
                    name: name.to_owned(),
                    layout: layout?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            address,
            parameters,
        })
    }
}

/// A per-description recursion guard. Unsupported cyclic records do not
/// produce plausible but incomplete metadata or infinitely recurse.
#[doc(hidden)]
#[derive(Default)]
pub struct LayoutContext {
    active: BTreeSet<&'static str>,
}

impl LayoutContext {
    /// The compiled schema, not a Rust discriminant, defines the wire case.
    #[doc(hidden)]
    pub fn unit_enum<T: Schema>(&mut self, names: &[&str]) -> Option<RustLayout> {
        let Shape::Enum(shape) = T::shape() else {
            return None;
        };
        if names.is_empty()
            || shape.tag.is_some()
            || names.len() != shape.variants.len()
            || shape
                .variants
                .iter()
                .any(|variant| !variant.fields.is_empty())
        {
            return None;
        }
        let mut keys = BTreeSet::new();
        let variants = names
            .iter()
            .zip(shape.variants.iter())
            .map(|(name, variant)| {
                keys.insert(variant.name).then(|| RustEnumVariant {
                    rust_name: (*name).to_owned(),
                    wire_name: variant.name.to_owned(),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(RustLayout::UnitEnum {
            name: shape.name.to_owned(),
            variants,
        })
    }

    #[doc(hidden)]
    pub fn record<T: Schema>(
        &mut self,
        fields: impl FnOnce(&mut Self) -> Vec<(&'static str, Option<RustLayout>)>,
    ) -> Option<RustLayout> {
        let identity = std::any::type_name::<T>();
        if !self.active.insert(identity) {
            return None;
        }
        let declared = fields(self);
        self.active.remove(identity);
        let Shape::Struct(shape) = T::shape() else {
            return None;
        };
        // Schema writes named fields in declaration order, omitting skipped
        // fields. Use its keys and required flags directly. Do not reproduce
        // its rename/default rules in the interop macro.
        let fields = checked_fields(declared, &shape.fields)?;
        Some(RustLayout::Record {
            name: shape.name.to_owned(),
            fields,
        })
    }
}

fn checked_fields(
    declared: Vec<(&str, Option<RustLayout>)>,
    fields: &[yog_data::schema::Field],
) -> Option<Vec<RustFieldLayout>> {
    if declared.len() != fields.len() {
        return None;
    }
    declared
        .into_iter()
        .zip(fields)
        .map(|((rust_name, layout), field)| {
            Some(RustFieldLayout {
                rust_name: rust_name.to_owned(),
                wire_name: field.name.to_owned(),
                required: field.required,
                layout: layout?,
            })
        })
        .collect()
}

/// Implemented by the exported-record macro and supported standard types.
#[doc(hidden)]
pub trait ExactRustLayout {
    fn layout(context: &mut LayoutContext) -> Option<RustLayout>;
}

macro_rules! scalars {
    ($($ty:ty => $kind:ident),* $(,)?) => {$(
        impl ExactRustLayout for $ty {
            fn layout(_: &mut LayoutContext) -> Option<RustLayout> {
                Some(RustLayout::Scalar { scalar: RustScalar::$kind })
            }
        }
    )*};
}
scalars! {
    () => Unit, bool => Bool,
    i8 => I8, i16 => I16, i32 => I32, i64 => I64, isize => Isize,
    u8 => U8, u16 => U16, u32 => U32, u64 => U64, usize => Usize,
    f32 => F32, f64 => F64, String => String,
}

impl<T: ExactRustLayout> ExactRustLayout for Option<T> {
    fn layout(context: &mut LayoutContext) -> Option<RustLayout> {
        Some(RustLayout::Optional {
            of: Box::new(T::layout(context)?),
        })
    }
}

impl<T: ExactRustLayout> ExactRustLayout for Vec<T> {
    fn layout(context: &mut LayoutContext) -> Option<RustLayout> {
        Some(RustLayout::List {
            of: Box::new(T::layout(context)?),
        })
    }
}

impl<T: ExactRustLayout> ExactRustLayout for BTreeMap<String, T> {
    fn layout(context: &mut LayoutContext) -> Option<RustLayout> {
        Some(RustLayout::Map {
            of: Box::new(T::layout(context)?),
        })
    }
}

impl<T: ExactRustLayout, S: BuildHasher + Default> ExactRustLayout for HashMap<String, T, S> {
    fn layout(context: &mut LayoutContext) -> Option<RustLayout> {
        Some(RustLayout::Map {
            of: Box::new(T::layout(context)?),
        })
    }
}

// The arities are the actual Schema implementations, not arbitrary
// heterogeneous lists. Resolve each layout before compiling its shape, so
// cyclic or unsupported element types remain declined by the recursion guard.
macro_rules! tuples {
    ($(($($ty:ident),+)),+ $(,)?) => {$(
        impl<$($ty: ExactRustLayout + Schema),+> ExactRustLayout for ($($ty,)+) {
            fn layout(context: &mut LayoutContext) -> Option<RustLayout> {
                Some(RustLayout::Tuple {
                    items: vec![$(RustTupleElement {
                        layout: $ty::layout(context)?,
                        shape: $ty::shape().describe(),
                    }),+],
                })
            }
        }
    )+};
}
tuples!((A, B), (A, B, C), (A, B, C, D));

/// Method resolution admits exact nominal types and aliases, with a
/// fallback for unsupported fields (without adding bounds to their owners).
#[doc(hidden)]
pub struct RustLayoutProbe<T>(PhantomData<fn() -> T>);

impl<T> Default for RustLayoutProbe<T> {
    fn default() -> Self {
        Self(PhantomData)
    }
}

#[doc(hidden)]
pub trait RustLayoutDescription {
    fn describe(self, context: &mut LayoutContext) -> Option<RustLayout>;
}

impl<T> RustLayoutDescription for &RustLayoutProbe<T> {
    fn describe(self, _: &mut LayoutContext) -> Option<RustLayout> {
        None
    }
}

impl<T: ExactRustLayout> RustLayoutDescription for RustLayoutProbe<T> {
    fn describe(self, context: &mut LayoutContext) -> Option<RustLayout> {
        T::layout(context)
    }
}

#[doc(hidden)]
pub trait ResultLayoutDescription {
    fn result_layout(self, address: impl FnOnce() -> String) -> Option<ResultImportLayout>;
}

impl<T> ResultLayoutDescription for &RustLayoutProbe<T> {
    fn result_layout(self, _: impl FnOnce() -> String) -> Option<ResultImportLayout> {
        None
    }
}

impl<T: ExactRustLayout, E: ExactRustLayout> ResultLayoutDescription
    for RustLayoutProbe<Result<T, E>>
{
    fn result_layout(self, address: impl FnOnce() -> String) -> Option<ResultImportLayout> {
        let mut context = LayoutContext::default();
        Some(ResultImportLayout {
            address: address(),
            success: T::layout(&mut context)?,
            error: E::layout(&mut context)?,
        })
    }
}
