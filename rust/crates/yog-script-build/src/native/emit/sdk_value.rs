//! Copyable, checked SDK value objects use the original Rust carrier.
use yog_script_analyze::{
    Type, Types,
    ast::{self, Expr, ExprKind},
    yog,
};

use super::{Result, Scope, expression};

pub(in crate::native) fn layout(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::Yog(name) if name == "BlockPos" => Some("::yog_api::BlockPos"),
        Type::Yog(name) if name == "Point" => Some("::yog_api::Point"),
        _ => None,
    }
}

pub(in crate::native) fn declared(ty: &ast::Type, types: &Types) -> Option<&'static str> {
    layout(&Type::Yog(types.written_yog(ty)?.to_owned()))
}

// Rust Point has only PartialEq (IEEE comparison), while a Java record's
// float equality canonicalizes NaNs and distinguishes signed zero. Do not
// claim a cross-backend Eq or Hash contract just because the carrier is Copy.
pub(in crate::native) fn record_equality(ty: &ast::Type, types: &Types) -> bool {
    types
        .written_yog(ty)
        .is_some_and(|name| equatable(&Type::Yog(name.to_owned())))
}

pub(in crate::native) fn equatable(ty: &Type) -> bool {
    matches!(ty, Type::Yog(name) if name == "BlockPos")
}

fn coordinates(ty: &Type) -> Option<(&str, Type)> {
    match ty {
        Type::Yog(name) if name == "BlockPos" => Some((name, Type::I32)),
        Type::Yog(name) if name == "Point" => Some((name, Type::F64)),
        _ => None,
    }
}

pub(super) fn read(e: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    match &e.kind {
        ExprKind::New {
            args: Some(args),
            init,
            items,
            ..
        } if types.of(e).and_then(layout).is_some() => Some((|| {
            let (name, coordinate_type) = coordinates(types.of(e).ok_or("unchecked SDK value")?)
                .ok_or("unsupported SDK coordinates")?;
            if args.len() != 3
                || !init.is_empty()
                || !items.is_empty()
                || args.iter().any(|arg| {
                    arg.name.is_some()
                        || arg.pass.is_some()
                        || types.of(&arg.value) != Some(&coordinate_type)
                        || types.conversion(&arg.value).is_some()
                        || types.recast(&arg.value).is_some()
                })
            {
                return Err(format!("native {name} requires three exact coordinates"));
            }
            scope.require_sdk_dependency()?;
            let values = args
                .iter()
                .map(|arg| expression(&arg.value, types, scope))
                .collect::<Result<Vec<_>>>()?;
            Ok(if name == "BlockPos" {
                format!("::yog_api::BlockPos::new({})", values.join(", "))
            } else {
                format!(
                    "::yog_api::Point {{ x: {}, y: {}, z: {} }}",
                    values[0], values[1], values[2]
                )
            })
        })()),
        ExprKind::Member {
            expr,
            name,
            safe: false,
            // A narrowed decoded Option still owns its reply. Let sdk_record
            // project directly from that owner instead of moving it as a value.
        } if types.of(expr).and_then(layout).is_some()
            && super::nullable::binding(expr, types, scope).is_none() =>
        {
            Some((|| {
                let (carrier, coordinate_type) =
                    coordinates(types.of(expr).ok_or("unchecked SDK value")?)
                        .ok_or("unsupported SDK coordinates")?;
                let (field, _, field_type) = yog::native_record_field(carrier, &name.text)
                    .ok_or("unknown native SDK coordinate field")?;
                if types.of(e) != Some(&field_type)
                    || field_type != coordinate_type
                    || types.conversion(e).is_some()
                    || types.recast(e).is_some()
                {
                    return Err(
                        "native SDK field requires its exact checked coordinate type".into(),
                    );
                }
                scope.require_sdk_dependency()?;
                Ok(format!("({}).{field}", expression(expr, types, scope)?))
            })())
        }
        _ => None,
    }
}
