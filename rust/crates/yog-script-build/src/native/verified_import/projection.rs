//! Borrowed paths through a verified Rust record owner. A collection or record is
//! only a place in its immutable owner; it never becomes a movable YS value.
use super::{Result, Scope, emit, record, scalar_type};
use yog_codegen_ys::interop::{
    CollectionLayout, EnumBinding, RecordBinding, RustLayout, RustScalar, RustTupleElement,
};
use yog_data::schema::ShapeNode;
use yog_script_analyze::{
    CollectionKind, Type, Types,
    ast::{Expr, ExprKind, Type as AstType, TypeKind},
};
use yog_script_ids::members;

pub(in crate::native) fn read(
    e: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    project(e, types, scope).map(|p| p.and_then(Projection::terminal))
}

/// Lend any exact immutable record place, including a narrowed decoded
/// record or a nested record in a list. Only checked lexical places qualify.
pub(super) fn borrow_record(
    e: &Expr,
    expected: &RecordBinding,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    Some(project(e, types, scope)?.and_then(|projection| {
        if !matches!(projection.kind, Kind::Record(actual) if actual == expected) {
            return Err("verified record request requires its exact record layout".into());
        }
        Ok(projection.place)
    }))
}

/// A decoded collection can be lent directly to another exact provider contract.
/// The owned reply storage remains alive for the synchronous request.
pub(super) fn borrow_collection(
    e: &Expr,
    collection: CollectionLayout,
    element: &RustLayout,
    shape: &ShapeNode,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    Some(project(e, types, scope)?.and_then(|projection| {
        if !projection
            .kind
            .collection_matches(collection, element, shape)
        {
            return Err("verified collection requires its exact decoded element layout".into());
        }
        let storage = match collection {
            CollectionLayout::List => format!(
                "({}).{}()",
                projection.place,
                if projection.borrowed_text {
                    "as_ref"
                } else {
                    "as_slice"
                }
            ),
            CollectionLayout::Map => {
                format!("::std::borrow::Borrow::borrow(&({}))", projection.place)
            }
        };
        Ok(format!("::std::borrow::Cow::Borrowed({storage})"))
    }))
}

/// A nullable decoded collection retains the original Option and lends its
/// storage only when present. Null and an empty collection stay distinct.
pub(super) fn borrow_optional_collection(
    e: &Expr,
    collection: CollectionLayout,
    element: &RustLayout,
    shape: &ShapeNode,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let ExprKind::Ident(owner) = &e.kind else {
        return None;
    };
    let (binding, item) = scope.nullable_values.get(owner)?;
    if types.local_binding(e) != Some(*binding)
        || !matches!(types.of(e), Some(Type::Nullable(inner)) if inner.as_ref() == item)
    {
        return None;
    }
    let (_, kind) = root_compounds(scope).find(|(_, kind)| kind.checked(item, scope))?;
    Some((|| {
        if !kind.collection_matches(collection, element, shape) {
            return Err(
                "verified nullable collection requires its exact decoded element layout".into(),
            );
        }
        let place = emit::ident("v", owner)?;
        let (name, storage) = match collection {
            CollectionLayout::List => ("list", "list.as_slice()"),
            CollectionLayout::Map => ("map", "map"),
        };
        Ok(format!(
            // Verified nullable compound locals are Option<&T> from Result.Unwrap(),
            // not owned Option<T>. Copy the lexical loan, rather than borrowing it again.
            "({place}).map(|{name}| ::std::borrow::Cow::Borrowed({storage}))"
        ))
    })())
}

/// The verified decoded storage corresponding to one checked path.
#[derive(Clone, Copy)]
enum Kind<'a> {
    Record(&'a RecordBinding),
    Enum(&'a EnumBinding),
    Scalar(RustScalar),
    Sequence {
        element: &'a RustLayout,
        shape: Option<&'a ShapeNode>,
        bytes: bool,
    },
    Map {
        element: &'a RustLayout,
        shape: &'a ShapeNode,
    },
    Tuple(&'a [RustTupleElement]),
    Nullable {
        item: &'a RustLayout,
        shape: &'a ShapeNode,
    },
    Count,
}

impl<'a> Kind<'a> {
    fn collection_matches(
        self,
        collection: CollectionLayout,
        element: &RustLayout,
        shape: &ShapeNode,
    ) -> bool {
        match (collection, self) {
            (
                CollectionLayout::List,
                Self::Sequence {
                    element: actual,
                    shape: Some(actual_shape),
                    bytes: false,
                },
            )
            | (
                CollectionLayout::Map,
                Self::Map {
                    element: actual,
                    shape: actual_shape,
                },
            ) => actual == element && actual_shape == shape,
            _ => false,
        }
    }

    fn layout(
        layout: &'a RustLayout,
        shape: Option<&'a ShapeNode>,
        scope: &Scope<'a>,
    ) -> Result<Self> {
        match layout {
            RustLayout::Scalar { scalar } => Ok(Self::Scalar(*scalar)),
            RustLayout::UnitEnum { name, .. } | RustLayout::TaggedEnum { name, .. } => {
                let binding = scope
                    .classes
                    .and_then(|classes| {
                        classes
                            .verified_imports
                            .iter()
                            .flat_map(|plan| &plan.generated.binding.enums)
                            .find(|e| &e.wire_name == name)
                    })
                    .ok_or("missing verified Rust enum")?;
                Ok(Self::Enum(binding))
            }
            RustLayout::Record { name, .. } => {
                let binding = scope
                    .classes
                    .and_then(|classes| {
                        classes
                            .verified_imports
                            .iter()
                            .flat_map(|plan| &plan.generated.binding.records)
                            .find(|record| &record.wire_name == name)
                    })
                    .ok_or("missing verified nested Rust record")?;
                Ok(Self::Record(binding))
            }
            RustLayout::List { of } => match shape {
                Some(ShapeNode::List { of: element_shape }) => Ok(Self::Sequence {
                    element: of,
                    shape: Some(element_shape),
                    bytes: false,
                }),
                Some(ShapeNode::Bytes)
                    if matches!(
                        of.as_ref(),
                        RustLayout::Scalar {
                            scalar: RustScalar::U8
                        }
                    ) =>
                {
                    Ok(Self::Sequence {
                        element: of,
                        shape: None,
                        bytes: true,
                    })
                }
                _ => Err("unverified native collection wire shape".into()),
            },
            RustLayout::Map { of } => match shape {
                Some(ShapeNode::Map { of: item }) => Ok(Self::Map {
                    element: of,
                    shape: item,
                }),
                _ => Err("unverified native dictionary wire shape".into()),
            },
            RustLayout::Tuple { items } => {
                if matches!(shape, Some(ShapeNode::List { of }) if matches!(of.as_ref(), ShapeNode::Any))
                {
                    Ok(Self::Tuple(items))
                } else {
                    Err("unverified native tuple wire shape".into())
                }
            }
            RustLayout::Optional { of } => match shape {
                Some(ShapeNode::Optional { of: item_shape }) => Ok(Self::Nullable {
                    item: of,
                    shape: item_shape,
                }),
                _ => Err("unverified native nullable wire shape".into()),
            },
        }
    }

    fn written(self, value: &AstType, scope: &Scope<'a>) -> bool {
        match self {
            Self::Enum(enumeration) => {
                matches!(&value.kind, TypeKind::Path{path,args} if path.len()==1 && args.is_empty() && path[0].text==enumeration.name)
            }
            Self::Record(record) => {
                matches!(&value.kind, TypeKind::Path{path,args} if path.len()==1 && args.is_empty() && path[0].text==record.name)
            }
            Self::Scalar(scalar) => {
                matches!(&value.kind, TypeKind::Path{path,args} if path.len()==1 && args.is_empty() && scalar_type(scalar).is_some_and(|ty| yog_script_analyze::builtin_type(&path[0].text).or_else(|| yog_script_analyze::system_type(&path[0].text)) == Some(ty)))
            }
            Self::Sequence {
                element,
                shape,
                bytes,
            } => {
                let item = if bytes {
                    match &value.kind {
                        TypeKind::Array { item, rank: 1 } => Some(item.as_ref()),
                        _ => None,
                    }
                } else {
                    match scope.collections.written(value) {
                        Some((CollectionKind::List, item)) => Some(item),
                        _ => None,
                    }
                };
                match (item, Self::layout(element, shape, scope)) {
                    (Some(item), Ok(kind)) => kind.written(item, scope),
                    _ => false,
                }
            }
            Self::Map { element, shape } => scope
                .collections
                .written_dictionary(value)
                .is_some_and(|(key, item)| {
                    emit::text::written_string(key)
                        && Self::layout(element, Some(shape), scope)
                            .is_ok_and(|kind| kind.written(item, scope))
                }),
            Self::Tuple(items) => matches!(&value.kind, TypeKind::Tuple(types)
                if types.len() == items.len() && items.iter().zip(types).all(|(item, (ty, _))|
                    Self::layout(&item.layout, Some(&item.shape.root), scope)
                        .is_ok_and(|kind| kind.written(ty, scope)))),
            Self::Nullable { item, shape } => matches!(&value.kind, TypeKind::Nullable(ty)
                if Self::layout(item, Some(shape), scope).is_ok_and(|kind| kind.written(ty, scope))),
            Self::Count => false,
        }
    }

    fn checked(self, value: &Type, scope: &Scope<'a>) -> bool {
        match self {
            Self::Enum(enumeration) => {
                matches!(value, Type::Own(name,args) if name==&enumeration.name && args.is_empty())
            }
            Self::Record(record) => {
                matches!(value, Type::Own(name,args) if name==&record.name && args.is_empty())
            }
            Self::Scalar(scalar) => scalar_type(scalar).as_ref() == Some(value),
            Self::Count => value == &Type::I32,
            Self::Nullable { item, shape } => matches!(value, Type::Nullable(ty)
                if Self::layout(item, Some(shape), scope).is_ok_and(|kind| kind.checked(ty, scope))),
            Self::Map { element, shape } => {
                scope
                    .collections
                    .dictionary(value)
                    .is_some_and(|(key, item)| {
                        key == &Type::String
                            && Self::layout(element, Some(shape), scope)
                                .is_ok_and(|kind| kind.checked(item, scope))
                    })
            }
            Self::Tuple(items) => matches!(value, Type::Tuple(types, _)
                if types.len() == items.len() && items.iter().zip(types).all(|(item, ty)|
                    Self::layout(&item.layout, Some(&item.shape.root), scope)
                        .is_ok_and(|kind| kind.checked(ty, scope)))),
            Self::Sequence {
                element,
                shape,
                bytes,
            } => {
                let item = if bytes {
                    match value {
                        Type::Array(item, 1) => Some(item.as_ref()),
                        _ => None,
                    }
                } else {
                    match scope.collections.checked(value) {
                        Some((CollectionKind::List, item)) => Some(item),
                        _ => None,
                    }
                };
                match (item, Self::layout(element, shape, scope)) {
                    (Some(item), Ok(kind)) => kind.checked(item, scope),
                    _ => false,
                }
            }
        }
    }
}

/// Every admitted root compound comes from the same checked metadata used by its
/// adapter. Match the exact checked compound kind and nested element types.
fn root_compounds<'a, 's>(
    scope: &'s Scope<'a>,
) -> impl Iterator<Item = (&'a str, Kind<'a>)> + use<'a, 's> {
    scope
        .classes
        .into_iter()
        .flat_map(|classes| classes.verified_imports)
        .filter_map(move |plan| {
            let binding = &plan.generated.binding;
            let (layout, shape) = match (&binding.success_layout, &plan.success_shape) {
                (RustLayout::Optional { of }, ShapeNode::Optional { of: shape }) => {
                    (of.as_ref(), shape.as_ref())
                }
                (layout, shape) => (layout, shape),
            };
            if !matches!(
                layout,
                RustLayout::UnitEnum { .. }
                    | RustLayout::TaggedEnum { .. }
                    | RustLayout::Record { .. }
            ) && !matches!(
                (layout, shape),
                (
                    RustLayout::List { .. } | RustLayout::Tuple { .. },
                    ShapeNode::List { .. }
                ) | (RustLayout::Map { .. }, ShapeNode::Map { .. })
            ) {
                return None;
            }
            Some((
                binding.success.trim_end_matches('?'),
                Kind::layout(layout, Some(shape), scope).ok()?,
            ))
        })
}

pub(in crate::native) fn root_compound<'a>(value: &Type, scope: &Scope<'a>) -> Option<&'a str> {
    root_compounds(scope).find_map(|(name, kind)| kind.checked(value, scope).then_some(name))
}

pub(in crate::native) fn written_root_compound<'a>(
    value: &AstType,
    scope: &Scope<'a>,
) -> Option<&'a str> {
    root_compounds(scope).find_map(|(name, kind)| kind.written(value, scope).then_some(name))
}

struct Projection<'a> {
    place: String,
    kind: Kind<'a>,
    borrowed_text: bool,
}

impl Projection<'_> {
    fn terminal(self) -> Result<String> {
        match self.kind {
            Kind::Scalar(RustScalar::String) if self.borrowed_text => Ok(format!(
                "::std::convert::AsRef::<str>::as_ref(&({}))",
                self.place
            )),
            Kind::Scalar(RustScalar::String) => Ok(format!("({}).as_str()", self.place)),
            Kind::Enum(enumeration) if enumeration.tag.is_some() => Err(
                "owned tagged enum requires an explicit move or a checked borrowed pattern".into(),
            ),
            Kind::Scalar(_) | Kind::Enum(_) | Kind::Count => Ok(self.place),
            Kind::Nullable {
                item:
                    RustLayout::Scalar {
                        scalar: RustScalar::String,
                    },
                ..
            } => Ok(format!("({}).as_deref()", self.place)),
            Kind::Nullable {
                item: RustLayout::Scalar { scalar },
                ..
            } if scalar_type(*scalar).is_some() => Ok(self.place),
            Kind::Record(_)
            | Kind::Sequence { .. }
            | Kind::Map { .. }
            | Kind::Tuple(_)
            | Kind::Nullable { .. } => {
                Err("verified Rust compound cannot escape its lexical projections".into())
            }
        }
    }
}

fn project<'a>(e: &Expr, types: &Types, scope: &Scope<'a>) -> Option<Result<Projection<'a>>> {
    match &e.kind {
        ExprKind::Ident(owner) => {
            if types
                .local_binding(e)
                .is_some_and(|id| scope.verified_compound_locals.contains(&id))
            {
                let value = types.of(e)?;
                let kind = if let Type::Own(name, args) = value
                    && args.is_empty()
                    && let Some(enumeration) = super::enumeration(name, scope)
                {
                    Kind::Enum(enumeration)
                } else {
                    root_compounds(scope)
                        .find(|(_, kind)| kind.checked(value, scope))?
                        .1
                };
                return Some(emit::ident("v", owner).and_then(|place| {
                    checked(
                        e,
                        Projection {
                            place,
                            kind,
                            borrowed_text: false,
                        },
                        types,
                        scope,
                    )
                }));
            }
            if types
                .local_binding(e)
                .is_some_and(|id| scope.verified_record_locals.contains(&id))
            {
                let Type::Own(name, args) = types.of(e)? else {
                    return None;
                };
                if !args.is_empty() {
                    return None;
                }
                let record = record(name, scope)?;
                return Some(emit::ident("v", owner).and_then(|place| {
                    checked(
                        e,
                        Projection {
                            place,
                            kind: Kind::Record(record),
                            borrowed_text: true,
                        },
                        types,
                        scope,
                    )
                }));
            }
            let (binding, item) = scope.nullable_values.get(owner)?;
            if types.local_binding(e) == Some(*binding)
                && let Some((_, kind)) =
                    root_compounds(scope).find(|(_, kind)| kind.checked(item, scope))
            {
                return Some(emit::ident("v", owner).and_then(|place| {
                    checked(
                        e,
                        Projection {
                            place: if matches!(kind, Kind::Enum(enumeration) if enumeration.tag.is_none()) {
                                format!("({place}).expect(\"checked non-null Rust enum\")")
                            } else {
                                format!("({place}).as_ref().expect(\"checked non-null Rust import compound\")")
                            },
                            kind,
                            borrowed_text: false,
                        },
                        types,
                        scope,
                    )
                }));
            }
            let Type::Own(name, args) = item else {
                return None;
            };
            if !args.is_empty() {
                return None;
            }
            let record = record(name, scope)?;
            if types.local_binding(e) != Some(*binding) {
                return None;
            }
            Some((|| {
                let place = format!(
                    "({}).as_ref().expect(\"checked non-null Rust import record\")",
                    emit::ident("v", owner)?
                );
                checked(
                    e,
                    Projection {
                        place,
                        kind: Kind::Record(record),
                        borrowed_text: false,
                    },
                    types,
                    scope,
                )
            })())
        }
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } => {
            let previous = match project(expr, types, scope)? {
                Ok(p) => p,
                Err(error) => return Some(Err(error)),
            };
            let (kind, place) = match previous.kind {
                Kind::Record(record) => {
                    let Some((index, field)) = record
                        .fields
                        .iter()
                        .enumerate()
                        .find(|(_, f)| f.name == name.text)
                    else {
                        return Some(Err("unknown verified Rust record property".into()));
                    };
                    let kind = match Kind::layout(&field.layout, Some(&field.shape), scope) {
                        Ok(k) => k,
                        Err(error) => return Some(Err(error)),
                    };
                    (kind, format!("({}).part_{index}", previous.place))
                }
                Kind::Tuple(items) => {
                    let Some(Type::Tuple(_, names)) = types.of(expr) else {
                        return Some(Err(
                            "verified tuple projection requires its checked tuple".into()
                        ));
                    };
                    let by_name = names
                        .iter()
                        .position(|label| label.as_deref() == Some(name.text.as_str()));
                    let by_number = name
                        .text
                        .strip_prefix(yog_script_ids::clr::TUPLE_ITEM)
                        .and_then(|n| n.parse::<usize>().ok())
                        .and_then(|n| n.checked_sub(1));
                    let Some((index, item)) = by_name
                        .or(by_number)
                        .and_then(|i| items.get(i).map(|item| (i, item)))
                    else {
                        return Some(Err("unknown verified native tuple item".into()));
                    };
                    let kind = match Kind::layout(&item.layout, Some(&item.shape.root), scope) {
                        Ok(kind) => kind,
                        Err(error) => return Some(Err(error)),
                    };
                    (kind, format!("({}).{index}", previous.place))
                }
                Kind::Sequence { bytes, .. }
                    if name.text
                        == if bytes {
                            members::LENGTH
                        } else {
                            members::COUNT
                        } =>
                {
                    (
                        Kind::Count,
                        format!(
                            "i32::try_from(({}).len()).expect(\"collection count exceeds i32\")",
                            previous.place
                        ),
                    )
                }
                Kind::Map { .. } if name.text == members::COUNT => (
                    Kind::Count,
                    format!(
                        "i32::try_from(({}).len()).expect(\"collection count exceeds i32\")",
                        previous.place
                    ),
                ),
                Kind::Sequence { .. } | Kind::Map { .. } => {
                    return Some(Err("unsupported verified native collection property".into()));
                }
                // Text and numeric operations use the existing typed emitters.
                Kind::Scalar(_) | Kind::Enum(_) | Kind::Count | Kind::Nullable { .. } => {
                    return None;
                }
            };
            Some(checked(
                e,
                Projection {
                    kind,
                    place,
                    borrowed_text: previous.borrowed_text,
                },
                types,
                scope,
            ))
        }
        ExprKind::Index {
            expr,
            args,
            safe: false,
        } => {
            let previous = match project(expr, types, scope)? {
                Ok(p) => p,
                Err(error) => return Some(Err(error)),
            };
            Some((|| {
                let [index] = args.as_slice() else {
                    return Err("verified native indexing requires one index".into());
                };
                let (element, shape, key) = match previous.kind {
                    Kind::Sequence { element, shape, .. } => (element, shape, Type::I32),
                    Kind::Map { element, shape } => (element, Some(shape), Type::String),
                    _ => return Err("verified native indexing requires a collection".into()),
                };
                if types.of(index) != Some(&key)
                    || types.conversion(index).is_some()
                    || types.recast(index).is_some()
                {
                    return Err("verified native index requires exact key type".into());
                }
                let index = emit::expression(index, types, scope)?;
                let place = if key == Type::String {
                    format!(
                        "({})[::std::convert::AsRef::<str>::as_ref(&({index}))]",
                        previous.place
                    )
                } else {
                    format!(
                        "({})[usize::try_from({index}).expect(\"negative collection index\")]",
                        previous.place
                    )
                };
                let kind = Kind::layout(element, shape, scope)?;
                checked(
                    e,
                    Projection {
                        kind,
                        place,
                        borrowed_text: false,
                    },
                    types,
                    scope,
                )
            })())
        }
        _ => None,
    }
}

fn checked<'a>(
    e: &Expr,
    projection: Projection<'a>,
    types: &Types,
    scope: &Scope<'a>,
) -> Result<Projection<'a>> {
    if types
        .of(e)
        .is_none_or(|ty| !projection.kind.checked(ty, scope))
        || types.conversion(e).is_some()
        || types.recast(e).is_some()
    {
        return Err("verified Rust projection requires its exact checked type".into());
    }
    Ok(projection)
}
