//! Non-escaping positional wire records for Rust imports.
use yog_script_analyze::{
    Type as CheckedType, Types,
    ast::{Arg, ExprKind, Param, Type, TypeKind},
};

use super::{Result, emit, scalar};
use crate::native::RustSource;

/// Only exact simple names declared in this native project are eligible.
pub(in crate::native) fn record_name(ty: &Type) -> Option<&str> {
    let TypeKind::Path { path, args } = &ty.kind else {
        return None;
    };
    let [name] = path.as_slice() else { return None };
    args.is_empty().then_some(name.text.as_str())
}

pub(super) fn wire_name(name: &str) -> Result<String> {
    emit::ident("YogImportWire", name)?;
    Ok(format!("YogImportWire{name}"))
}

/// Separate wire representation: never register a text-containing record
/// as a Copy value record or allow it into native locals/collections.
pub(in crate::native) fn record_source(name: &str, parts: &[Param]) -> Result<RustSource> {
    let wire = wire_name(name)?;
    let fields = parts
        .iter()
        .enumerate()
        .map(|(i, part)| Ok(format!("arg{i}: {}", scalar(&part.ty, true)?)))
        .collect::<Result<Vec<_>>>()?
        .join(", ");
    Ok(RustSource::new(
        format!(
            "#[derive(::yog_api::yog_data::Schema)]\n#[data(crate = \"::yog_api::yog_data\")]\npub struct {wire} {{ {fields} }}\n"
        ),
        Default::default(),
    ))
}

/// Lower a fresh checked positional record only as an argument to a native
/// Rust import. All construction expressions run once, in authored order.
pub(in crate::native) fn record_argument(
    arg: &Arg,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Option<Result<String>> {
    let CheckedType::Own(name, generic) = types.of(&arg.value)? else {
        return None;
    };
    let parts = scope.wire_record_shapes.get(name.as_str())?;
    Some((|| {
        let ExprKind::New {
            ty: Some(declared),
            args: Some(args),
            init,
            items,
        } = &arg.value.kind
        else {
            return Err(
                "native Rust import record requires a direct positional construction".into(),
            );
        };
        if !generic.is_empty()
            || record_name(declared) != Some(name.as_str())
            || arg.name.is_some()
            || arg.pass.is_some()
            || !init.is_empty()
            || !items.is_empty()
            || types.constructor_rest(&arg.value).is_some()
            || args.len() != parts.len()
        {
            return Err("native Rust import record requires exact positional values".into());
        }
        let mut fields = Vec::new();
        for (index, (arg, part)) in args.iter().zip(*parts).enumerate() {
            let value = component(arg, part, types, scope)?;
            fields.push(format!("arg{index}: {value}"));
        }
        Ok(format!("{} {{ {} }}", wire_name(name)?, fields.join(", ")))
    })())
}

fn component(arg: &Arg, part: &Param, types: &Types, scope: &emit::Scope<'_>) -> Result<String> {
    let expected = scalar(&part.ty, true)?;
    let actual = types
        .of(&arg.value)
        .ok_or("unchecked native import record component")?;
    let exact = if expected == "String" {
        actual == &CheckedType::String
    } else {
        emit::local_scalar(actual).ok() == Some(expected)
    };
    if !exact
        || arg.name.is_some()
        || arg.pass.is_some()
        || types.conversion(&arg.value).is_some()
        || types.recast(&arg.value).is_some()
    {
        return Err("native Rust import record requires exact positional values".into());
    }
    let value = emit::expression(&arg.value, types, scope)?;
    Ok(if expected == "String" {
        format!("({value}).to_owned()")
    } else {
        value
    })
}
