//! Lexical projections from a decoded SDK record. The original bus owns its
//! reply; fields are borrowed or copied at their checked types, not re-queried.
use yog_data::{Shape, schema::StructShape};
use yog_script_analyze::{
    Type, Types,
    ast::{self, Expr, ExprKind, TypeKind},
    yog,
};

use super::{Result, Scope, ident, nullable, sdk_service};
use yog_script_analyze::CollectionKind;

/// The supported flat record fields are precisely those whose native scalar
/// or UTF-8 representation is known, including existing Copy SDK values.
/// No field is converted through an intermediate untyped record.
pub(super) fn supported(shape: &StructShape) -> bool {
    shape.fields.iter().all(|field| match (field.shape)() {
        Shape::Bool | Shape::Str | Shape::Atom | Shape::Float { bits: 32 | 64 } => true,
        Shape::Int { min, max } => matches!(
            (min, max),
            (-128, 127)
                | (0, 255)
                | (-32768, 32767)
                | (0, 65535)
                | (-2147483648, 2147483647)
                | (0, 4294967295)
                | (i64::MIN, i64::MAX)
        ),
        Shape::Struct(s) => matches!(s.name, "BlockPos" | "Point"),
        _ => false,
    })
}

/// Lists retain the exact SDK vector. Only elements with an identical native
/// value layout (or a borrowed UTF-8/record view) can enter the generic loop.
pub(super) fn supported_list_item(shape: &Shape) -> bool {
    match shape {
        Shape::Str | Shape::Bool | Shape::Float { bits: 32 | 64 } => true,
        Shape::Int { min, max } => matches!(
            (*min, *max),
            (-2147483648, 2147483647) | (i64::MIN, i64::MAX)
        ),
        Shape::Struct(record) => supported(record),
        _ => false,
    }
}

fn list_element(item: &Type) -> bool {
    matches!(
        item,
        Type::String | Type::Bool | Type::I32 | Type::I64 | Type::F32 | Type::F64
    ) || shape(item).is_some()
}

pub(super) fn shape(item: &Type) -> Option<StructShape> {
    let Type::Yog(name) = item else { return None };
    yog::native_record_shape(name).filter(supported)
}

/// The only storage introduced is one immutable, directly decoded Option.
/// Aliases and arbitrary nullable record values must not move this owner.
pub(super) fn local(
    item: &Type,
    declared: Option<&ast::Type>,
    value: &Expr,
    mutable: bool,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let record = shape(item)?;
    Some((|| {
        if mutable {
            return Err("native SDK record locals are immutable".into());
        }
        if let Some(declared) = declared {
            let TypeKind::Nullable(written) = &declared.kind else {
                return Err(
                    "native SDK record local requires an exact nullable declaration".into(),
                );
            };
            if !matches!(&written.kind, TypeKind::Path { path, args } if path.len()==1 && args.is_empty() && path[0].text==record.name)
            {
                return Err(
                    "native SDK record local requires an exact nullable declaration".into(),
                );
            }
        }
        let ExprKind::Call { callee, args } = &value.kind else {
            return Err("native SDK record local requires a direct decoded reply".into());
        };
        sdk_service::call(value, callee, args, types, scope)
            .ok_or_else(|| "native SDK record local requires a direct decoded reply".to_owned())?
    })())
}

/// A decoded list owns the actual SDK vector. Inferred and explicitly
/// declared locals use the same checked collection and record definition.
pub(super) fn list_local(
    declared: Option<&ast::Type>,
    value: &Expr,
    mutable: bool,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let (CollectionKind::List, item) = scope.collections.checked(types.of(value)?)? else {
        return None;
    };
    if !list_element(item) {
        return None;
    }
    let ExprKind::Call { callee, args } = &value.kind else {
        return None;
    };
    let call = sdk_service::call(value, callee, args, types, scope)?;
    Some((|| {
        if mutable {
            return Err("native SDK decoded list needs an immutable owner".into());
        }
        if let Some(declared) = declared {
            let Some((CollectionKind::List, written)) = scope.collections.written(declared) else {
                return Err("native SDK decoded list requires an exact collection".into());
            };
            let exact = if let Some(record) = shape(item) {
                types.written_yog(written) == Some(record.name)
            } else if item == &Type::String {
                super::text::written_string(written)
            } else {
                super::local_scalar(item).is_ok_and(|layout| {
                    scope
                        .decl_type(written)
                        .is_ok_and(|written| written == layout)
                })
            };
            if !exact {
                return Err("native SDK decoded list element type mismatch".into());
            }
        }
        call
    })())
}

/// A direct Count may consume a temporary decoded collection without
/// introducing a second storage owner or repeating the request.
pub(super) fn list_temporary(
    value: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    list_local(None, value, false, types, scope)
}

pub(super) fn list_binding(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    types
        .local_binding(value)
        .is_some_and(|id| scope.sdk_list_locals.contains(&id))
}

struct Projection {
    owner: String,
    optional: bool,
    field: String,
    shape: Shape,
}

fn projection(e: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<Projection>> {
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &e.kind
    else {
        return None;
    };
    let (owner, item, optional) = if let Some((owner, item)) = nullable::binding(expr, types, scope)
    {
        (owner, item, true)
    } else {
        let binding = types.local_binding(expr)?;
        if !scope.sdk_record_loans.contains(&binding) {
            return None;
        }
        let ExprKind::Ident(owner) = &expr.kind else {
            return None;
        };
        (owner.as_str(), types.of(expr)?, false)
    };
    let record = shape(item)?;
    Some((|| {
        if types.of(expr) != Some(item)
            || types.recast(expr).is_some()
            || types.conversion(expr).is_some()
        {
            return Err("native SDK record field requires a checked non-null owner".into());
        }
        let (field, field_shape, field_type) = yog::native_record_field(record.name, &name.text)
            .ok_or("unknown native SDK record field")?;
        if types.of(e) != Some(&field_type)
            || types.conversion(e).is_some()
            || types.recast(e).is_some()
        {
            return Err("native SDK record field requires its exact checked type".into());
        }
        Ok(Projection {
            owner: ident("v", owner)?,
            optional,
            field: field.to_owned(),
            shape: field_shape,
        })
    })())
}

pub(super) fn read(e: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    Some(projection(e, types, scope)?.and_then(|p| {
        let field = if p.optional {
            format!(
                "({}).as_ref().expect(\"checked non-null SDK record\").{}",
                p.owner, p.field
            )
        } else {
            format!("({}).{}", p.owner, p.field)
        };
        match p.shape {
            Shape::Str | Shape::Atom => Ok(format!("({field}).as_str()")),
            Shape::Bool | Shape::Float { .. } => Ok(field),
            Shape::Struct(s) if matches!(s.name, "BlockPos" | "Point") => Ok(field),
            Shape::Int { min, max } => match (min, max) {
                (i64::MIN, i64::MAX) | (-2147483648, 2147483647) => Ok(field),
                (0, 4294967295) => Ok(format!("i64::from({field})")),
                _ => Ok(format!("i32::from({field})")),
            },
            _ => Err("native SDK record field layout is not supported".into()),
        }
    }))
}

/// Moving a decoded owned String out of a proved owner at its return point
/// is safe. An Atom has shared/interned storage, so only an escaping owned
/// text result copies its bytes; ordinary projections still borrow them.
pub(super) fn owned_text_return(
    e: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    Some(projection(e, types, scope)?.and_then(|p| {
        if !p.optional {
            return Err("native borrowed SDK record text cannot escape its owner".into());
        }
        let field = format!(
            "({}).expect(\"checked non-null SDK record\").{}",
            p.owner, p.field
        );
        match p.shape {
            Shape::Str => Ok(format!("Some({field})")),
            Shape::Atom => Ok(format!("Some({field}.as_str().to_owned())")),
            _ => Err("native SDK record text return requires a string field".into()),
        }
    }))
}
