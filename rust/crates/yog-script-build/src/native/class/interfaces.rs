//! Native trait contracts use the analyzer's selected declaring slots.
//! A view borrows the same instance; no separate storage or identity is emitted.
use super::*;
use std::fmt::Write;

fn methods(body: &[Decl]) -> impl Iterator<Item = (&Decl, &Method)> {
    body.iter().filter_map(|decl| match &decl.kind {
        DeclKind::Method(method) => Some((decl, method)),
        _ => None,
    })
}

fn check_contract(declaration: &Decl) -> Result<(&str, &[Decl])> {
    let DeclKind::Type {
        name, header, body, ..
    } = &declaration.kind
    else {
        return Err("expected native interface".into());
    };
    if (TypeHeader { generics: Vec::new(), bases: Vec::new(), ..header.clone() }) != TypeHeader::default()
        || header.generics.iter().any(|g| g.lifetime || g.variance.is_some())
        || !declaration.attributes.is_empty()
        || body.iter().any(|d| !matches!(&d.kind, DeclKind::Method(m) if m.body.is_none()
            && m.generics.is_empty() && m.constraints.is_empty() && m.requires.is_none()
            && d.attributes.is_empty() && d.modifiers.iter().all(|m| matches!(m, Modifier::Public | Modifier::Readonly))))
    {
        return Err("native interface currently requires an invariant method-only contract".into());
    }
    Ok((&name.text, body))
}

fn generic_parameters(declaration: &Decl) -> Vec<&str> {
    let DeclKind::Type { header, .. } = &declaration.kind else {
        return Vec::new();
    };
    header
        .generics
        .iter()
        .map(|g| g.name.text.as_str())
        .collect()
}

pub(in crate::native) fn slot_name(slot: &yog_script_analyze::InterfaceMethodSlot) -> String {
    format!("__yog_interface_{}", slot.symbol_suffix())
}

/// MethodUse.overload is relative to methods of the same name; translate
/// that checked selection to the interface's declaration ordinal.
pub(in crate::native) fn declaration_ordinal(
    declaration: &Decl,
    name: &str,
    overload: usize,
) -> Result<usize> {
    let (_, body) = check_contract(declaration)?;
    methods(body)
        .enumerate()
        .filter(|(_, (_, method))| method.name.text == name)
        .nth(overload)
        .map(|(ordinal, _)| ordinal)
        .ok_or("missing selected native interface overload".into())
}

pub(in crate::native) fn call_slot(
    declaration: &Decl,
    slot: &yog_script_analyze::InterfaceMethodSlot,
) -> Result<(String, bool)> {
    let (_, body) = check_contract(declaration)?;
    let (decl, _) = methods(body)
        .nth(slot.declaration_index)
        .ok_or("missing native interface method")?;
    Ok((slot_name(slot), decl.has(Modifier::Readonly)))
}

pub(in crate::native) fn source<'a>(
    checked: &'a Checked,
    declaration: &'a Decl,
    records: &Records<'a>,
    public_constants: &'a PublicConstants<'a>,
    classes: &'a PublicClassMembers<'a>,
) -> Result<RustSource> {
    let (name, body) = check_contract(declaration)?;
    let generics = generic_parameters(declaration);
    let mut emitter = ClassSource::new(checked, name, records);
    emitter
        .scope
        .type_parameters
        .extend(generics.iter().copied());
    records.bind(&mut emitter.scope);
    emitter.scope.classes = Some(classes);
    emitter.scope.public_constants = Some(public_constants);
    emitter.scope.sdk_dependency = Some(&classes.uses_sdk);
    let generic_layout = if generics.is_empty() {
        String::new()
    } else {
        format!(
            "<{}>",
            generics
                .iter()
                .map(|name| format!("Yg{name}"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let bases = match &declaration.kind {
        DeclKind::Type { header, .. } if !header.bases.is_empty() => {
            let arguments = generics
                .iter()
                .map(|name| yog_script_analyze::Type::Param((*name).to_owned()))
                .collect::<Vec<_>>();
            checked
                .types
                .specialized_interface_instances(name, &arguments)
                .ok_or("missing checked inherited native interface lineage")?
        }
        _ => Vec::new(),
    };
    let mut supertraits = Vec::new();
    for base in &bases {
        let yog_script_analyze::Type::Own(qualified, args) = base else {
            return Err("native supertrait must be a checked nominal interface".into());
        };
        let simple = qualified
            .rsplit('.')
            .next()
            .ok_or("missing supertrait name")?;
        let (checked, inherited) = classes
            .interfaces
            .get(simple)
            .ok_or("native supertrait must be an authored interface")?;
        if super::super::interface_declaration_name(checked, inherited).as_deref()
            != Some(qualified)
        {
            return Err(
                "native supertrait identity does not match the canonical authored declaration"
                    .into(),
            );
        }
        let (inherited_name, _) = check_contract(inherited)?;
        supertraits.push(
            emitter
                .scope
                .interface_layout(inherited_name, args, false)?,
        );
    }
    let supertraits = if supertraits.is_empty() {
        String::new()
    } else {
        format!(": {}", supertraits.join(" + "))
    };
    let mut code =
        format!("#[allow(non_snake_case)]\npub trait Ys{name}{generic_layout}{supertraits} {{\n");
    if let Some(owner) = classes.owner_interfaces.and_then(|owners| owners.get(name)) {
        let accessor = crate::native::object_bindings::owner_accessor(owner);
        let _ = writeln!(
            code,
            "    #[doc(hidden)] fn {accessor}(&self) -> Option<&::yog_api::ObjectInstance> {{ None }}"
        );
    }
    for (ordinal, (decl, method)) in methods(body).enumerate() {
        let slot = checked
            .types
            .interface_method(name, generics.len(), ordinal)
            .ok_or("missing checked native interface declaration slot")?;
        let (result, scope, params) = emitter.sync_signature(decl, method)?;
        if !scope.callbacks.is_empty() {
            return Err("native interface callback parameters are not yet object-safe".into());
        }
        let params: Vec<_> = params
            .iter()
            .map(|p| p.strip_prefix("mut ").unwrap_or(p))
            .collect();
        let symbol = slot_name(slot);
        code.push_str(&format!(
            "fn {symbol}({}) -> {result};\n",
            params.join(", ")
        ));
        // A familiar Rust spelling is available only for a unique short
        // method name; dispatch still enters the fully-qualified slot.
        if methods(body)
            .filter(|(_, other)| other.name.text == method.name.text)
            .count()
            == 1
        {
            let alias = emit::ident("ys", &method.name.text)?;
            let args = method
                .params
                .iter()
                .map(|p| emit::ident("v", &p.name.text))
                .collect::<Result<Vec<_>>>()?;
            code.push_str(&format!(
                "#[inline]\nfn {alias}({}) -> {result} {{ self.{symbol}({}) }}\n",
                params.join(", "),
                args.join(", ")
            ));
        }
    }
    code.push_str("}\n");
    Ok(RustSource::new(code, BTreeMap::new()))
}

pub(super) fn implementations(
    emitter: &ClassSource<'_, '_>,
    header: &TypeHeader,
    body: &[Decl],
    classes: &PublicClassMembers<'_>,
) -> Result<String> {
    let mut code = String::new();
    let mut claimed = BTreeSet::new();
    // Reject class inheritance, but let the checker supply the exact closed
    // interface lineage, not a second type parser or a name-only map.
    for base in &header.bases {
        let (qualified, args) = emitter
            .checked
            .types
            .written_interface(base)
            .ok_or("native class base must be an authored interface")?;
        let simple = qualified
            .rsplit('.')
            .next()
            .ok_or("missing interface name")?;
        let (checked, declaration) = classes
            .interfaces
            .get(simple)
            .ok_or("native class base must be an authored interface")?;
        if super::super::interface_declaration_name(checked, declaration).as_deref()
            != Some(qualified)
            || generic_parameters(declaration).len() != args.len()
        {
            return Err(
                "native interface base does not match the canonical authored declaration".into(),
            );
        }
    }
    let instances = if header.bases.is_empty() {
        &[][..]
    } else {
        emitter
            .checked
            .types
            .interface_instances(emitter.name, 0)
            .ok_or("missing checked native interface lineage")?
    };
    for instance in instances {
        let yog_script_analyze::Type::Own(qualified, args) = instance else {
            return Err("native interface instance must be a checked nominal type".into());
        };
        let simple = qualified
            .rsplit('.')
            .next()
            .ok_or("missing interface name")?;
        let (checked, declaration) = classes
            .interfaces
            .get(simple)
            .ok_or("native class base must be an authored interface")?;
        if super::super::interface_declaration_name(checked, declaration).as_deref()
            != Some(qualified)
        {
            return Err(
                "native implementation does not match the canonical authored declaration".into(),
            );
        }
        let (interface, contract) = check_contract(declaration)?;
        let layout = emitter.scope.interface_layout(interface, args, false)?;
        code.push_str(&format!("#[allow(non_snake_case, unused_mut, unused_parens, unused_labels)]\nimpl {layout} for Ys{} {{\n", emitter.name));
        for (index, (contract_decl, _)) in methods(contract).enumerate() {
            let slot = checked
                .types
                .interface_method(interface, args.len(), index)
                .ok_or("missing checked native interface declaration")?;
            let closed = slot
                .specialize_owner(args)
                .ok_or("cannot close native interface implementation slot")?;
            let (ordinal, (decl, method)) = methods(body)
                .enumerate()
                .find(|(ordinal, _)| {
                    emitter
                        .checked
                        .types
                        .interface_method(emitter.name, 0, *ordinal)
                        == Some(&closed)
                })
                .ok_or("missing checked native interface implementation")?;
            if !claimed.insert(ordinal) {
                return Err("native interface implementation has duplicate checked slot".into());
            }
            if contract_decl.has(Modifier::Readonly) != decl.has(Modifier::Readonly)
                || decl.has(Modifier::Async)
                || decl.has(Modifier::Extern)
            {
                return Err(
                    "native interface implementation requires matching synchronous receiver".into(),
                );
            }
            let name = slot_name(slot);
            if method.explicit.is_some() {
                code.push_str(&emitter.sync_method(decl, method, Some(&name))?);
            } else {
                let (result, scope, params) = emitter.sync_signature(decl, method)?;
                if !scope.callbacks.is_empty() {
                    return Err(
                        "native interface callback parameters are not yet object-safe".into(),
                    );
                }
                let args = method
                    .params
                    .iter()
                    .map(|p| emit::ident("v", &p.name.text))
                    .collect::<Result<Vec<_>>>()?;
                code.push_str(&format!(
                    "#[inline]\nfn {name}({}) -> {result} {{ self.{}({}) }}\n",
                    params.join(", "),
                    emit::ident("ys", &method.name.text)?,
                    args.join(", ")
                ));
            }
        }
        code.push_str("}\n");
    }
    for (index, (_, method)) in methods(body).enumerate() {
        if method.explicit.is_some() && !claimed.contains(&index) {
            return Err("native explicit interface method has no emitted checked slot".into());
        }
    }
    Ok(code)
}
