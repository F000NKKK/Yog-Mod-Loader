//! Native trait contracts use the analyzer's selected declaring slots.
//! A view borrows the same instance; no separate storage or identity is emitted.
use super::*;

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
    if *header != TypeHeader::default() || !declaration.attributes.is_empty()
        || body.iter().any(|d| !matches!(&d.kind, DeclKind::Method(m) if m.body.is_none()
            && m.generics.is_empty() && m.constraints.is_empty() && m.requires.is_none()
            && d.attributes.is_empty() && d.modifiers.iter().all(|m| matches!(m, Modifier::Public | Modifier::Readonly))))
    {
        return Err("native interface currently requires a non-generic method-only contract".into());
    }
    Ok((&name.text, body))
}

fn slot_name(slot: &yog_script_analyze::InterfaceMethodSlot) -> String {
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
    let mut emitter = ClassSource::new(checked, name);
    records.bind(&mut emitter.scope);
    emitter.scope.classes = Some(classes);
    emitter.scope.public_constants = Some(public_constants);
    emitter.scope.sdk_dependency = Some(&classes.uses_sdk);
    let mut code = format!("#[allow(non_snake_case)]\npub trait Ys{name} {{\n");
    for (ordinal, (decl, method)) in methods(body).enumerate() {
        let slot = checked
            .types
            .interface_method(name, 0, ordinal)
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
    emitter: &ClassSource<'_>,
    header: &TypeHeader,
    body: &[Decl],
    classes: &PublicClassMembers<'_>,
) -> Result<String> {
    let mut code = String::new();
    let mut claimed = BTreeSet::new();
    for base in &header.bases {
        let yog_script_analyze::ast::TypeKind::Path { path, args } = &base.kind else {
            return Err("unsupported native interface base".into());
        };
        let [name] = path.as_slice() else {
            return Err("native interface base requires an unqualified local type".into());
        };
        if !args.is_empty() {
            return Err("native generic interface views are not supported yet".into());
        }
        let (checked, declaration) = classes
            .interfaces
            .get(name.text.as_str())
            .ok_or("native class base must be an authored interface")?;
        let (interface, contract) = check_contract(declaration)?;
        code.push_str(&format!("#[allow(non_snake_case, unused_mut, unused_parens, unused_labels)]\nimpl Ys{interface} for Ys{} {{\n", emitter.name));
        for (index, (contract_decl, _)) in methods(contract).enumerate() {
            let slot = checked
                .types
                .interface_method(interface, 0, index)
                .ok_or("missing checked native interface declaration")?;
            let (ordinal, (decl, method)) = methods(body)
                .enumerate()
                .find(|(ordinal, _)| {
                    emitter
                        .checked
                        .types
                        .interface_method(emitter.name, 0, *ordinal)
                        == Some(slot)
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
