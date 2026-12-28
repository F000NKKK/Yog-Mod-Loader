//! Owned nullable sealed-class arrays. Each occupied slot owns exactly
//! one object; indexing only borrows it for an immediate checked operation.
//! Small fixed-size fields use inline pointer slots, avoiding a second map
//! or allocation while retaining lazy construction of individual objects.

use super::{Result, Scope, callbacks, expression, ident, local_scalar, ty};
use yog_script_analyze::{
    Type, Types,
    ast::{self, BinOp, Expr, ExprKind, TypeKind},
};

pub(in crate::native) fn field_storage(
    field: &ast::Field,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<(String, String)>> {
    let TypeKind::Array { item, rank: 1 } = &field.ty.kind else {
        return None;
    };
    let TypeKind::Nullable(item) = &item.kind else {
        return None;
    };
    let class = scope.sealed_class_decl(item)?;
    Some((|| {
        let value = field
            .value
            .as_ref()
            .ok_or("native nullable class slots require a fresh fixed-length initializer")?;
        let ExprKind::NewArray {
            rank: 1,
            sizes,
            init: None,
            ..
        } = &value.kind
        else {
            return Err("native nullable class slots require a fresh array".into());
        };
        let [size] = sizes.as_slice() else {
            return Err("native nullable class slots require one length".into());
        };
        let ExprKind::Int(length) = size.kind else {
            return Err("native nullable class slots require a constant nonnegative length".into());
        };
        if !(0..=i64::from(i32::MAX)).contains(&length)
            || ty(types, size)? != &Type::I32
            || !matches!(ty(types,value)?, Type::Array(item,1) if matches!(item.as_ref(), Type::Nullable(inner) if scope.class_name(inner) == Some(class)))
        {
            return Err(
                "native nullable class slots require exact sealed element and length".into(),
            );
        }
        let element = format!("Option<Box<Ys{class}>>");
        // This is a layout optimization, not a language limit: larger
        // arrays are heap-backed, with the same checked indexed semantics.
        if length <= 32 {
            Ok((
                format!("[{element}; {length}]"),
                "std::array::from_fn(|_| None)".into(),
            ))
        } else {
            Ok((
                format!("Vec<{element}>"),
                format!("std::iter::repeat_with(|| None).take({length}usize).collect()"),
            ))
        }
    })())
}

struct Place<'e, 't> {
    field: &'e str,
    index: &'e Expr,
    class: &'t str,
}

fn place<'e, 't>(e: &'e Expr, types: &'t Types, scope: &Scope<'_>) -> Option<Place<'e, 't>> {
    let ExprKind::Index {
        expr,
        args,
        safe: false,
    } = &e.kind
    else {
        return None;
    };
    let [index] = args.as_slice() else {
        return None;
    };
    let field = scope.instance_field(expr, types)?;
    let Type::Array(item, 1) = types.of(expr)? else {
        return None;
    };
    let Type::Nullable(inner) = item.as_ref() else {
        return None;
    };
    let class = scope.class_name(inner)?;
    if types.of(e)? != item.as_ref() || types.of(index)? != &Type::I32 {
        return None;
    }
    Some(Place {
        field,
        index,
        class,
    })
}

impl Place<'_, '_> {
    fn render(&self, types: &Types, scope: &Scope<'_>) -> Result<String> {
        Ok(format!(
            "self.{}[({}) as usize]",
            ident("f", self.field)?,
            expression(self.index, types, scope)?
        ))
    }

    fn mutable(&self, scope: &Scope<'_>) -> bool {
        !scope.readonly_receiver && !scope.readonly_fields.contains(self.field)
    }
}

/// Nullable class slots are only projected to null tests or checked member
/// access. No value expression can copy or escape an owned object.
pub(super) fn lookup(e: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    if let Some(slot) = place(e, types, scope) {
        return Some(slot.render(types, scope));
    }
    let ExprKind::Member {
        expr,
        name,
        safe: true,
    } = &e.kind
    else {
        return None;
    };
    let slot = place(expr, types, scope)?;
    Some((|| {
        let Type::Nullable(result) = ty(types, e)? else {
            return Err("native nullable slot property requires an optional scalar result".into());
        };
        local_scalar(result)?;
        if !scope.classes.is_some_and(|classes| {
            classes
                .properties
                .get(slot.class)
                .is_some_and(|properties| properties.contains(name.text.as_str()))
        }) {
            return Err("native nullable slot getter must be a public checked property".into());
        }
        Ok(format!(
            "({}).as_ref().map(|slot| slot.{}())",
            slot.render(types, scope)?,
            ident("ys", &name.text)?
        ))
    })())
}

pub(super) fn assign(
    e: &Expr,
    op: Option<&BinOp>,
    value: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let slot = place(e, types, scope)?;
    Some((|| {
        if op.is_some() || !slot.mutable(scope) {
            return Err("native nullable class slot is not mutable".into());
        }
        let value = if matches!(value.kind, ExprKind::Null) {
            "None".to_owned()
        } else {
            let source = match &value.kind {
                ExprKind::New {..} => value,
                ExprKind::Move(source) if scope.owned_local(source,types) => source.as_ref(),
                _ => return Err("native nullable class slot requires null, fresh construction or owned local move".into()),
            };
            if scope.class_name(ty(types, source)?) != Some(slot.class) {
                return Err("native nullable slot requires its exact sealed class".into());
            }
            format!("Some(Box::new({}))", expression(source, types, scope)?)
        };
        Ok(format!(
            "{{ let index = ({}) as usize; let slot_value = {value}; self.{}[index] = slot_value; }}\n",
            expression(slot.index, types, scope)?,
            ident("f", slot.field)?
        ))
    })())
}

/// Arguments are nonescaping scalars and forwarded callbacks. A local
/// scalar expression cannot observe or replace the live slot borrow.
fn local_value(e: &Expr, types: &Types) -> bool {
    match &e.kind {
        ExprKind::Ident(_) => types.is_local(e),
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Unit { .. } => true,
        ExprKind::Cast { expr, .. } | ExprKind::Unary { expr, .. } => local_value(expr, types),
        ExprKind::Binary { left, right, .. } => {
            local_value(left, types) && local_value(right, types)
        }
        _ => false,
    }
}

pub(super) fn call(
    e: &Expr,
    callee: &Expr,
    args: &[ast::Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let ExprKind::Member {
        expr,
        name,
        safe: true,
    } = &callee.kind
    else {
        return None;
    };
    let slot = place(expr, types, scope)?;
    Some((|| {
        let method = types
            .method(e)
            .ok_or("native nullable slot call must resolve a method")?;
        if method.owner.as_deref() != Some(slot.class)
            || method.ret != Type::Void
            || method.generics != 0
            || method.overload != 0
            || method.rest_from.is_some()
            || method.extension
            || method.taken.len() != args.len()
        {
            return Err(
                "native nullable slot calls require an exact synchronous void method".into(),
            );
        }
        let classes = scope
            .classes
            .ok_or("native nullable slot call requires project scope")?;
        let readonly = classes
            .readonly_methods
            .get(slot.class)
            .is_some_and(|methods| methods.contains(name.text.as_str()));
        if !readonly
            && (!slot.mutable(scope)
                || !classes
                    .mutating_methods
                    .get(slot.class)
                    .is_some_and(|methods| methods.contains(name.text.as_str())))
        {
            return Err("native nullable slot method is not accessible or mutable".into());
        }
        let forwarded = callbacks::check_forwarded_arguments(args, types, scope)?;
        let arguments = args
            .iter()
            .enumerate()
            .map(|(index, arg)| {
                if let Some(forward) = callbacks::forward(arg, index, Some(method), types, scope) {
                    return forward;
                }
                if arg.name.is_some()
                    || arg.pass.is_some()
                    || types.of(&arg.value) != method.taken.get(index)
                    || !local_value(&arg.value, types)
                    || local_scalar(ty(types, &arg.value)?).is_err()
                {
                    return Err(
                        "native nullable slot requires nonescaping exact scalar arguments".into(),
                    );
                }
                expression(&arg.value, types, scope)
            })
            .collect::<Result<Vec<_>>>()?;
        let reference = if readonly { "as_ref" } else { "as_mut" };
        let symbol = if forwarded {
            ident("__yog_callback", &name.text)?
        } else {
            ident("ys", &name.text)?
        };
        Ok(format!(
            "{{ if let Some(slot) = ({}).{reference}() {{ slot.{symbol}({}); }} }}",
            slot.render(types, scope)?,
            arguments.join(", ")
        ))
    })())
}
