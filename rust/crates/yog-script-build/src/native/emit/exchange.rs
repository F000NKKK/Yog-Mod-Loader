//! Transfer the previous field owner without copying or exposing a borrowed place.
use super::{Result, Scope, expression};
use yog_script_analyze::{
    Types,
    ast::{Arg, Pass},
};

pub(super) fn replace(args: &[Arg], types: &Types, scope: &Scope<'_>) -> Result<String> {
    let [place, replacement] = args else {
        return Err("invalid checked ownership exchange".into());
    };
    let field = scope
        .instance_field(&place.value, types)
        .ok_or("native ownership exchange requires an instance field")?;
    if scope.readonly_receiver || scope.readonly_fields.contains(field) {
        return Err("native ownership exchange requires mutable storage".into());
    }
    if replacement.pass == Some(Pass::Move)
        && (!types.is_local(&replacement.value)
            || scope.borrowed_parameter(&replacement.value, types))
    {
        return Err("native ownership exchange requires an owned list local".into());
    }
    let place = expression(&place.value, types, scope)?;
    let replacement = expression(&replacement.value, types, scope)?;
    Ok(format!("std::mem::replace(&mut {place}, {replacement})"))
}
