//! Typed Rust exports use the existing packed Yog bus, not the framed service
//! provider ABI. Native imports admit checked scalars and restricted wire records.
use yog_script_analyze::{
    MethodUse, Types,
    ast::{Decl, ExprKind, Method, Modifier, StrSeg, Type, TypeKind},
};

use super::{Result, emit};

mod record;
pub(super) mod result;
use record::wire_name;
pub(super) use record::{record_argument, record_name, record_source};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Transport {
    Required,
    Optional,
}

pub(super) fn declared(declaration: &Decl) -> bool {
    declaration.has(Modifier::Extern)
        && declaration.attributes.iter().any(|attr| {
            attr.path.last().is_some_and(|name| {
                matches!(
                    name.text.as_str(),
                    yog_script_ids::system::IMPORT | yog_script_ids::system::TRY_IMPORT
                )
            })
        })
}

pub(super) fn is_call(method: &MethodUse, scope: &emit::Scope<'_>) -> bool {
    method.owner.as_deref().is_some_and(|owner| {
        scope.classes.is_some_and(|classes| {
            classes
                .rust_imports
                .get(owner)
                .is_some_and(|members| members.contains(method.name.as_str()))
        })
    })
}

fn address(declaration: &Decl) -> Result<(&str, Transport)> {
    let [attr] = declaration.attributes.as_slice() else {
        return Err(
            "native Rust import requires exactly one [Import] or [TryImport] attribute".into(),
        );
    };
    if !declared(declaration) {
        return Err("native extern supports only [Import] or [TryImport]".into());
    }
    let [arg] = attr.args.as_slice() else {
        return Err("native Rust import requires one literal address".into());
    };
    if arg.name.is_some() || arg.pass.is_some() {
        return Err("native Rust import requires one literal address".into());
    }
    let ExprKind::Str(parts) = &arg.value.kind else {
        return Err("native Rust import requires one literal address".into());
    };
    let [StrSeg::Text(address)] = parts.as_slice() else {
        return Err("native Rust import requires one literal address".into());
    };
    let Some((mod_id, symbol)) = address.split_once(yog_ids::sep::NAMESPACE) else {
        return Err("native Rust import address requires mod_id:symbol".into());
    };
    if !yog_ids::valid_namespace(mod_id)
        || symbol.is_empty()
        || !symbol
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err("native Rust import address requires mod_id:symbol".into());
    }
    let transport = if attr
        .path
        .last()
        .is_some_and(|name| name.text == yog_script_ids::system::TRY_IMPORT)
    {
        Transport::Optional
    } else {
        Transport::Required
    };
    Ok((address, transport))
}

/// An import's authored widths are the wire widths. Do not silently use a
/// larger numeric storage type or coerce a compound type into a scalar.
pub(super) fn scalar(ty: &Type, parameter: bool) -> Result<&'static str> {
    if parameter && emit::text::written_string(ty) {
        return Ok("String");
    }
    let TypeKind::Path { path, args } = &ty.kind else {
        return Err("unsupported native Rust import type".into());
    };
    let [name] = path.as_slice() else {
        return Err("unsupported native Rust import type".into());
    };
    if !args.is_empty() {
        return Err("unsupported native Rust import type".into());
    }
    let ty = yog_script_analyze::builtin_type(&name.text)
        .ok_or("unsupported native Rust import type")?;
    emit::local_scalar(&ty).map_err(|_| "unsupported native Rust import type".into())
}

fn validate_signature(declaration: &Decl, method: &Method) -> Result<()> {
    if !declaration.has(Modifier::Static)
        || declaration.modifiers.iter().any(|m| {
            !matches!(
                m,
                Modifier::Public | Modifier::Private | Modifier::Static | Modifier::Extern
            )
        })
        || method.explicit.is_some()
        || !method.generics.is_empty()
        || !method.constraints.is_empty()
        || method.requires.is_some()
        || method.body.is_some()
        || method.params.iter().any(|p| {
            p.extension
                || p.params
                || p.pass.is_some()
                || p.lifetime.is_some()
                || p.default.is_some()
        })
    {
        return Err("native Rust import requires a static extern method".into());
    }
    Ok(())
}

pub(super) fn render(
    declaration: &Decl,
    method: &Method,
    visibility: &str,
    scope: &emit::Scope<'_>,
    types: &Types,
) -> Result<String> {
    validate_signature(declaration, method)?;
    let (address, transport) = address(declaration)?;
    let params = method
        .params
        .iter()
        .map(|p| {
            Ok((
                emit::ident("v", &p.name.text)?,
                parameter_type(&p.ty, scope)?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let reply = method.ret.as_ref().and_then(|ty| match transport {
        Transport::Required => result::written(ty, types),
        Transport::Optional => result::written_optional(ty, types),
    });
    let result = if let Some(reply) = &reply {
        if transport == Transport::Optional {
            format!("::std::option::Option<{}>", reply.rust_type()?)
        } else {
            reply.rust_type()?
        }
    } else if transport == Transport::Optional {
        return Err("unsupported native Rust optional Result reply".into());
    } else {
        method
            .ret
            .as_ref()
            .map(|t| scalar(t, false))
            .transpose()?
            .unwrap_or("()")
            .to_owned()
    };
    let parameters = params
        .iter()
        .map(|(name, ty)| {
            let ty = if ty == "String" { "&str" } else { ty.as_str() };
            format!("{name}: {ty}")
        })
        .collect::<Vec<_>>()
        .join(", ");
    let mut code = format!(
        "{visibility}fn {}({parameters}) -> {result} {{\n",
        emit::ident("ys", &method.name.text)?
    );
    let request = render_request(&mut code, &params);
    if let Some(reply) = reply {
        let (mod_id, symbol) = yog_ids::split(address);
        let required = if transport == Transport::Required {
            format!(
                ".expect({:?})",
                format!("Native export {address} unavailable or invalid")
            )
        } else {
            String::new()
        };
        code.push_str(&format!(
            "::yog_api::call_export_result::<_, {}, String>({mod_id:?}, {symbol:?}, &{request}){required}\n",
            reply.payload_type()?
        ));
    } else {
        render_call(&mut code, address, &result, &request);
    }
    code.push_str("}\n");
    Ok(code)
}

fn render_request(code: &mut String, params: &[(String, String)]) -> String {
    let values = params
        .iter()
        .map(|(name, ty)| {
            if ty == "String" {
                format!("{name}.to_owned()")
            } else {
                name.clone()
            }
        })
        .collect::<Vec<_>>();
    // Native #[yog_export] has a direct singleton argument, otherwise a
    // positional record, including zero fields. The local Rust member names
    // are not metadata published on the bus; the packed order is authoritative.
    if let [value] = values.as_slice() {
        value.clone()
    } else {
        let fields = params
            .iter()
            .enumerate()
            .map(|(index, (_, ty))| format!("arg{index}: {ty}"))
            .collect::<Vec<_>>()
            .join(", ");
        let init = values
            .iter()
            .enumerate()
            .map(|(index, value)| format!("arg{index}: {value}"))
            .collect::<Vec<_>>()
            .join(", ");
        code.push_str(&format!(
            "#[derive(::yog_api::yog_data::Schema)]\n#[data(crate = \"::yog_api::yog_data\")]\nstruct Request {{ {fields} }}\n"
        ));
        format!("Request {{ {init} }}")
    }
}

fn render_call(code: &mut String, address: &str, result: &str, request: &str) {
    let (mod_id, symbol) = yog_ids::split(address);
    // Unit's generic Rust Schema reads any tagged value; require an actual
    // Null so a mismatched reply cannot be mistaken for success.
    let wire_reply = if result == "()" {
        "::yog_api::yog_data::Value"
    } else {
        result
    };
    let call = format!(
        "::yog_api::call_export::<_, {wire_reply}>({mod_id:?}, {symbol:?}, &{request}).expect({:?})",
        format!("Native export {address} unavailable or invalid")
    );
    if result == "()" {
        code.push_str(&format!(
            "assert!(matches!({call}, ::yog_api::yog_data::Value::Null), {:?});\n",
            format!("Native export {address} returned a non-unit reply")
        ));
    } else {
        code.push_str(&format!("{call}\n"));
    }
}

fn parameter_type(ty: &Type, scope: &emit::Scope<'_>) -> Result<String> {
    if let Some(name) = record_name(ty)
        && scope.wire_record_shapes.contains_key(name)
    {
        return wire_name(name);
    }
    scalar(ty, true).map(str::to_owned)
}
