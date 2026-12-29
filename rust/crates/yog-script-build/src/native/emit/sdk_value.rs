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
        _ => None,
    }
}

pub(in crate::native) fn declared(ty: &ast::Type, types: &Types) -> Option<&'static str> {
    layout(&Type::Yog(types.written_yog(ty)?.to_owned()))
}

pub(super) fn read(e: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    match &e.kind {
        ExprKind::New {
            args: Some(args),
            init,
            items,
            ..
        } if types.of(e).and_then(layout).is_some() => Some((|| {
            if args.len() != 3
                || !init.is_empty()
                || !items.is_empty()
                || args.iter().any(|arg| {
                    arg.name.is_some()
                        || arg.pass.is_some()
                        || types.of(&arg.value) != Some(&Type::I32)
                        || types.conversion(&arg.value).is_some()
                        || types.recast(&arg.value).is_some()
                })
            {
                return Err("native BlockPos requires three exact i32 coordinates".into());
            }
            scope.require_sdk_dependency()?;
            let coordinates = args
                .iter()
                .map(|arg| expression(&arg.value, types, scope))
                .collect::<Result<Vec<_>>>()?
                .join(", ");
            Ok(format!("::yog_api::BlockPos::new({coordinates})"))
        })()),
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if types.of(expr).and_then(layout).is_some() => Some((|| {
            let (field, _, field_type) = yog::native_record_field("BlockPos", &name.text)
                .ok_or("unknown native BlockPos field")?;
            if types.of(e) != Some(&field_type)
                || field_type != Type::I32
                || types.conversion(e).is_some()
                || types.recast(e).is_some()
            {
                return Err("native BlockPos field requires its checked i32 type".into());
            }
            scope.require_sdk_dependency()?;
            Ok(format!("({}).{field}", expression(expr, types, scope)?))
        })()),
        _ => None,
    }
}
