//! Exact tagged enum case layouts, checked against the compiled Schema.

use std::collections::BTreeSet;

use yog_data::{Schema, Shape, ShapeDoc, schema::Field};

use super::{LayoutContext, RustFieldLayout, RustLayout, RustTupleElement};

/// Rust enum case shape, distinct from its on-wire flattened field keys.
#[derive(Debug, Clone, PartialEq, Schema)]
#[data(tag = "kind")]
pub enum RustVariantLayout {
    Unit,
    Named {
        fields: Vec<RustFieldLayout>,
    },
    Wrapped {
        layout: Box<RustLayout>,
        shape: ShapeDoc,
    },
}

#[derive(Debug, Clone, PartialEq, Schema)]
pub struct RustTaggedVariant {
    pub rust_name: String,
    pub wire_name: String,
    pub payload: RustVariantLayout,
}

/// Macro input. Rust trait selection supplies exact payload layouts; the
/// descriptor obtains every encoded key and required flag from Schema.
#[doc(hidden)]
pub enum VariantPayload {
    Unit,
    Named(Vec<(&'static str, Option<RustLayout>)>),
    Wrapped(Option<RustTupleElement>),
}

impl VariantPayload {
    fn complete(&self) -> bool {
        match self {
            Self::Unit => true,
            Self::Named(fields) => fields.iter().all(|(_, field)| field.is_some()),
            Self::Wrapped(value) => value.is_some(),
        }
    }

    fn checked(self, fields: &[Field]) -> Option<RustVariantLayout> {
        match self {
            Self::Unit if fields.is_empty() => Some(RustVariantLayout::Unit),
            Self::Named(declared) => Some(RustVariantLayout::Named {
                fields: super::checked_fields(declared, fields)?,
            }),
            Self::Wrapped(value) => {
                let RustTupleElement { layout, shape } = value?;
                let valid = match &layout {
                    RustLayout::Record {
                        fields: expected, ..
                    } => {
                        expected.len() == fields.len()
                            && expected
                                .iter()
                                .zip(fields)
                                .all(|(a, b)| a.wire_name == b.name && a.required == b.required)
                    }
                    _ => {
                        fields.len() == 1
                            && fields[0].name == yog_data::schema::WRAPPED
                            && (fields[0].shape)().describe() == shape
                    }
                };
                valid.then_some(RustVariantLayout::Wrapped {
                    layout: Box::new(layout),
                    shape,
                })
            }
            _ => None,
        }
    }
}

impl LayoutContext {
    #[doc(hidden)]
    pub fn tagged_enum<T: Schema>(
        &mut self,
        variants: impl FnOnce(&mut Self) -> Vec<(&'static str, VariantPayload)>,
    ) -> Option<RustLayout> {
        let identity = std::any::type_name::<T>();
        if !self.active.insert(identity) {
            return None;
        }
        let declared = variants(self);
        self.active.remove(identity);
        if declared.iter().any(|(_, payload)| !payload.complete()) {
            return None;
        }
        let Shape::Enum(shape) = T::shape() else {
            return None;
        };
        let tag = shape.tag?;
        if declared.is_empty() || declared.len() != shape.variants.len() {
            return None;
        }
        let mut keys = BTreeSet::new();
        let variants = declared
            .into_iter()
            .zip(&shape.variants)
            .map(|((name, payload), wire)| {
                if !keys.insert(wire.name) || wire.fields.iter().any(|field| field.name == tag) {
                    return None;
                }
                Some(RustTaggedVariant {
                    rust_name: name.to_owned(),
                    wire_name: wire.name.to_owned(),
                    payload: payload.checked(&wire.fields)?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(RustLayout::TaggedEnum {
            name: shape.name.to_owned(),
            tag: tag.to_owned(),
            variants,
        })
    }
}
