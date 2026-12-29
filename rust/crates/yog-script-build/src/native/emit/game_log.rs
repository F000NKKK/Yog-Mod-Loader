//! Lower the existing Yog.GameLog contract to the SDK's own asynchronous
//! native logging route; a mod has no local log shim or second queue.
use super::{Result, Scope, expression};
use yog_script_analyze::{
    Type, Types,
    ast::{Arg, Expr, ExprKind},
};
use yog_script_ids::system::{ERROR, GAME_LOG, LOG_LEVEL};

pub(super) fn call(
    call: &Expr,
    callee: &Expr,
    args: &[Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &callee.kind
    else {
        return None;
    };
    if !types.native_static_receiver(expr, GAME_LOG) {
        return None;
    }
    Some((|| {
        let method = types
            .method(call)
            .ok_or("native GameLog requires a checked call")?;
        let level_type = Type::own(LOG_LEVEL);
        let params = match name.text.as_str() {
            "IsEnabled" => vec![level_type.clone(), Type::String],
            "Write" => vec![
                level_type.clone(),
                Type::String,
                Type::String,
                Type::own(ERROR).nullable(),
            ],
            _ => return Err("unsupported native GameLog method".into()),
        };
        let result = if name.text == "Write" {
            Type::Void
        } else {
            Type::Bool
        };
        if method.owner.as_deref() != Some(GAME_LOG)
            || method.owner_arity != 0
            || method.overload != 0
            || method.generics != 0
            || method.extension
            || method.rest_from.is_some()
            || method.params != params
            || method.ret != result
            || args.len() != params.len()
            || args.iter().any(|a| a.name.is_some() || a.pass.is_some())
        {
            return Err("native GameLog requires its exact checked SDK signature".into());
        }
        let ExprKind::Member {
            expr,
            name: level,
            safe: false,
        } = &args[0].value.kind
        else {
            return Err("native GameLog currently requires a constant LogLevel".into());
        };
        if !types.native_static_receiver(expr, LOG_LEVEL)
            || types.of(&args[0].value) != Some(&level_type)
        {
            return Err("native GameLog requires a bundled LogLevel".into());
        }
        let level = match level.text.as_str() {
            "Trace" | "Debug" | "Information" | "Warning" | "Error" | "Critical" | "None" => {
                level.text.as_str()
            }
            _ => return Err("unsupported native LogLevel".into()),
        };
        let category = expression(&args[1].value, types, scope)?;
        scope.require_sdk_dependency()?;
        let level = format!("::yog_api::logging::GameLogLevel::{level}");
        if result == Type::Bool {
            return Ok(format!(
                "::yog_api::logging::game_log_enabled({level}, {category})"
            ));
        }
        let message = expression(&args[2].value, types, scope)?;
        // Native errors otherwise have no owned object representation yet.
        // Do not discard an exception supplied by the authored mod.
        if !matches!(args[3].value.kind, ExprKind::Null) {
            return Err("native GameLog currently supports a null error only".into());
        }
        Ok(format!(
            "::yog_api::logging::game_log_write({level}, {category}, {message}, None)"
        ))
    })())
}
