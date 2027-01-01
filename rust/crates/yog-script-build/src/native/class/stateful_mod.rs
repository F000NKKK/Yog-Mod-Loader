//! A mod instance belongs to its registration, never to a global static.
//! Use the same checked owned field layout and instance method lowering as
//! native classes. The constructor's subscriptions are generated separately.
use std::collections::{BTreeMap, BTreeSet};

use yog_script_analyze::{
    Checked, Types,
    ast::{Decl, DeclKind, Method, MethodBody, Modifier},
    yog::NativeEvent,
};

use super::{ClassSource, PublicClassMembers, PublicConstants, Records, Result, RustSource, emit};
use crate::native::{Provider, address, event};

pub(in crate::native) fn source<'a>(
    checked: &'a Checked,
    name: &'a str,
    body: &'a [Decl],
    records: &Records<'a>,
    public_constants: &'a PublicConstants<'a>,
    classes: &'a PublicClassMembers<'a>,
) -> Result<RustSource> {
    let state_type = emit::ident("__YogModState", name)?;
    let events = event::Events::read(body, checked, name, Some(&state_type))?;
    let mut emitter = ClassSource::new(checked, name, records);
    records.bind(&mut emitter.scope);
    emitter.scope.public_constants = Some(public_constants);
    emitter.scope.classes = Some(classes);
    emitter.scope.sdk_dependency = Some(&classes.uses_sdk);
    emitter.collect(body)?;
    let mut code = format!(
        "#[allow(non_snake_case, non_camel_case_types)]\nstruct {state_type} {{\n{}}}\n#[allow(non_snake_case, non_upper_case_globals, unused_mut, unused_parens, unused_labels)]\nimpl {state_type} {{\n{}\nfn new() -> Self {{ {} }}\n",
        emitter.fields.layout,
        emitter.constants,
        emitter.fields.struct_literal()?,
    );
    let mut names = BTreeSet::new();
    let mut providers = BTreeMap::new();
    for member in body {
        match &member.kind {
            DeclKind::Field(_) | DeclKind::Ctor(_) => {}
            DeclKind::Method(method) => {
                if !names.insert(method.name.text.as_str()) {
                    return Err("native stateful mod does not yet support overloads".into());
                }
                if member.has(Modifier::Async) {
                    return Err("native stateful mod methods must be synchronous".into());
                }
                if let Some(payload) = events.handler(&method.name.text) {
                    if !member.attributes.is_empty() {
                        return Err("native event handler cannot also be a provider".into());
                    }
                    code.push_str(&event_method(&emitter, member, method, payload)?);
                } else if let Some(address) = address(member)? {
                    if !member.has(Modifier::Static) {
                        return Err(
                            "native instance providers need explicit shared-state service support"
                                .into(),
                        );
                    }
                    let symbol = format!("{state_type}::{}", emit::ident("ys", &method.name.text)?);
                    if providers
                        .insert(address, Provider::read(symbol, method)?)
                        .is_some()
                    {
                        return Err("duplicate native export address".into());
                    }
                    let mut method_decl = member.clone();
                    method_decl.attributes.clear();
                    code.push_str(&emitter.sync_method(&method_decl, method, None)?);
                } else {
                    code.push_str(&emitter.sync_method(member, method, None)?);
                }
            }
            DeclKind::Property { name, .. } => {
                if !names.insert(name.text.as_str()) {
                    return Err("duplicate native mod property".into());
                }
                code.push_str(&emitter.property(member)?);
            }
            _ => return Err("unsupported native stateful mod member".into()),
        }
    }
    code.push_str("}\n");
    let subscriptions = events.finish();
    if !subscriptions
        .iter()
        .any(|subscription| subscription.state.is_some())
    {
        return Err("native mod instance needs an instance SDK event subscription".into());
    }
    let mut output = RustSource::new(code, providers);
    output.subscriptions = subscriptions;
    Ok(output)
}

fn event_method(
    emitter: &ClassSource<'_, '_>,
    decl: &Decl,
    method: &Method,
    event: &NativeEvent,
) -> Result<String> {
    // The catalog already proves the exact one-argument void signature.
    // Reuse the normal signature restrictions on passes and modifiers.
    if decl.modifiers.iter().any(|m| {
        !matches!(
            m,
            Modifier::Public | Modifier::Private | Modifier::Static | Modifier::Readonly
        )
    }) || method.explicit.is_some()
        || !method.generics.is_empty()
        || !method.constraints.is_empty()
        || method.requires.is_some()
        || method.params.iter().any(|p| {
            p.extension
                || p.params
                || p.pass.is_some()
                || p.lifetime.is_some()
                || p.default.is_some()
        })
    {
        return Err("unsupported native event handler signature".into());
    }
    let body = method
        .body
        .as_ref()
        .ok_or("native event handler needs a body")?;
    let mut scope = emitter.scope.clone();
    scope.instance_receiver = !decl.has(Modifier::Static);
    scope.readonly_receiver = decl.has(Modifier::Readonly);
    scope.native_event_parameter = Some((Types::binding_id(&method.params[0].name), event));
    let mut params = event::projected_parameters(event)?;
    if scope.instance_receiver {
        params.insert(
            0,
            if scope.readonly_receiver {
                "&self"
            } else {
                "&mut self"
            }
            .into(),
        );
    }
    let mut body_emitter = emit::Body::new(&emitter.checked.types, &scope, "()");
    match body {
        MethodBody::Block(block) => body_emitter.block(block)?,
        MethodBody::Expr(expr) => body_emitter.return_expr(expr)?,
    }
    Ok(format!(
        "fn {}({}) {{\n{}}}\n",
        emit::ident("ys", &method.name.text)?,
        params.join(", "),
        body_emitter.code
    ))
}
