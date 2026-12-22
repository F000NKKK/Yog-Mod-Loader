//! Pull an exact authored property contract into its direct interface.
use crate::ast::{Decl, DeclKind, Modifier};
use crate::interface_fix::{
    InterfaceFix, class_contract, class_insertion, find_nominal, interface_contract,
    interface_target, member_name, object_collision, primitive, same_inserted_bindings,
};
use crate::semantic::written_name;
use crate::token::Span;
use crate::{Env, Type, TypeDefinition, check_with_semantics};

#[derive(PartialEq)]
struct Contract {
    name: String,
    ty: Type,
    code: String,
}

fn contract(decl: &Decl, interface: bool) -> Option<Contract> {
    let DeclKind::Property {
        ty,
        name,
        accessors,
        value,
        explicit,
    } = &decl.kind
    else {
        return None;
    };
    if !decl.attributes.is_empty()
        || explicit.is_some()
        || value.is_some()
        || (!interface && decl.modifiers.as_slice() != [Modifier::Public])
        || (interface && !decl.modifiers.is_empty())
        || crate::rename_identifier(&name.text).as_deref() != Some(name.text.as_str())
    {
        return None;
    }
    let (word, ty) = primitive(ty)?;
    if ty == Type::Void || accessors.is_empty() || accessors.len() > 2 {
        return None;
    }
    let mut getter = false;
    let mut setter = false;
    for accessor in accessors {
        if interface && accessor.body.is_some() {
            return None;
        }
        let flag = match accessor.name.text.as_str() {
            "get" => &mut getter,
            "set" => &mut setter,
            _ => return None,
        };
        if *flag {
            return None;
        }
        *flag = true;
    }
    if !getter {
        return None;
    }
    let code = if setter {
        format!("{word} {} {{ get; set; }}", name.text)
    } else {
        format!("{word} {} {{ get; }}", name.text)
    };
    Some(Contract {
        name: name.text.clone(),
        ty,
        code,
    })
}

fn selected<'a>(decls: &'a [Decl], text: &str, selection: Span) -> Option<(&'a Decl, &'a Decl)> {
    for decl in decls {
        let DeclKind::Type { word, body, .. } = &decl.kind else {
            continue;
        };
        if word.text != "class" {
            continue;
        }
        for member in body {
            let DeclKind::Property { name, .. } = &member.kind else {
                continue;
            };
            let hit = if selection.start == selection.end {
                (name.span.start..name.span.end).contains(&selection.start)
            } else {
                selection == name.span
            };
            if hit && written_name(text, name.span, &name.text) {
                return Some((decl, member));
            }
        }
    }
    None
}

fn has_contract(implementer: &Decl, wanted: &Contract) -> bool {
    let Some((header, body)) = class_contract(implementer) else {
        return false;
    };
    if header.bases.len() != 1 || body.iter().any(|d| member_name(d).is_none()) {
        return false;
    }
    let mut members = body
        .iter()
        .filter(|d| member_name(d) == Some(wanted.name.as_str()));
    members.next().and_then(|d| contract(d, false)).as_ref() == Some(wanted)
        && members.next().is_none()
}

fn has_descendant(decls: &[Decl], name: &str) -> bool {
    decls.iter().any(|d| {
        let direct = match &d.kind {
            DeclKind::Type { header, .. } => header.bases.iter().any(|base| {
                matches!(&base.kind, crate::ast::TypeKind::Path { path, .. }
                    if path.last().is_some_and(|part| part.text == name))
            }),
            _ => false,
        };
        direct || has_descendant(d.kind.members(), name)
    })
}

fn all_implementers(
    name: &str,
    text: &str,
    env: Env<'_>,
    decls: &[Decl],
    target: &TypeDefinition,
    wanted: &Contract,
) -> Option<()> {
    let hierarchy = crate::type_hierarchy(name, text, target.span.start as usize, env)?;
    if hierarchy.target.declaration != *target
        || hierarchy.target.arity != 0
        || !hierarchy.supertypes.is_empty()
        || hierarchy.subtypes.is_empty()
    {
        return None;
    }
    for subtype in hierarchy.subtypes {
        if subtype.arity != 0 {
            return None;
        }
        let source = match subtype.declaration.source {
            None => decls,
            Some(i) => *env.others.get(i)?,
        };
        let class = find_nominal(source, subtype.declaration.span, "class")?;
        if !has_contract(class, wanted)
            || has_descendant(decls, &subtype.declaration.spelling)
            || env
                .others
                .iter()
                .any(|file| has_descendant(file, &subtype.declaration.spelling))
        {
            return None;
        }
    }
    Some(())
}

pub(crate) fn pull_property(
    name: &str,
    text: &str,
    selection: Span,
    env: Env<'_>,
    decls: &[Decl],
) -> Option<InterfaceFix> {
    let (class, member) = selected(decls, text, selection)?;
    let wanted = contract(member, false)?;
    let (header, _) = class_contract(class)?;
    let target = interface_target(name, text, header, env)?;
    if target.source.is_some() || object_collision(&crate::system::DECLS, &wanted.name) {
        return None;
    }
    let interface = find_nominal(decls, target.span, "interface")?;
    let members = interface_contract(interface)?;
    if members
        .iter()
        .any(|d| member_name(d) == Some(wanted.name.as_str()))
    {
        return None;
    }
    all_implementers(name, text, env, decls, &target, &wanted)?;
    let (at, insertion) =
        class_insertion(name, text, interface, std::slice::from_ref(&wanted.code))?;
    verify(name, text, env, &target, &wanted, at, &insertion)?;
    Some(InterfaceFix {
        title: format!("Pull property up to {}", target.spelling),
        at,
        insertion,
    })
}

fn verify(
    name: &str,
    text: &str,
    env: Env<'_>,
    target: &TypeDefinition,
    wanted: &Contract,
    at: u32,
    insertion: &str,
) -> Option<()> {
    let mut changed = text.to_owned();
    changed.insert_str(at as usize, insertion);
    let width = u32::try_from(insertion.len()).ok()?;
    let (_, before) = check_with_semantics(name, text, env);
    let (problems, after) = check_with_semantics(name, &changed, env);
    if problems.iter().any(yog_data::Diagnostic::is_error)
        || !same_inserted_bindings(&before, &after, at, width)
    {
        return None;
    }
    let parsed = crate::parse(name, &changed);
    let interface = find_nominal(&parsed.file.decls, target.span, "interface")?;
    let found = interface_contract(interface)?
        .iter()
        .filter(|d| member_name(d) == Some(wanted.name.as_str()))
        .collect::<Vec<_>>();
    let [member] = found.as_slice() else {
        return None;
    };
    if member.span.start < at
        || member.span.end > at.checked_add(width)?
        || contract(member, true).as_ref() != Some(wanted)
    {
        return None;
    }
    // The compiler must still resolve every direct implementer with exactly
    // the same authored accessor and type contract after adding the slot.
    all_implementers(name, &changed, env, &parsed.file.decls, target, wanted)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SOURCE: &str =
        "interface Contract {}\nclass Reader : Contract { public i32 Count { get; set; } }";
    fn pull(source: &str, sibling: &str) -> Option<InterfaceFix> {
        let start = source.find("Count")?;
        let declarations = crate::declarations("Closed.ys", sibling, Env::default());
        let others = [declarations.as_slice()];
        crate::pull_member_up(
            "Open.ys",
            source,
            Span::new(start, start + "Count".len()),
            Env {
                others: &others,
                ..Env::default()
            },
            &[sibling],
        )
    }

    #[test]
    fn exact_property_contract_is_added_without_moving_accessors() {
        let fix = pull(
            SOURCE,
            "class Second : Contract { public i32 Count { get; set; } }",
        )
        .expect("exact property contract");
        let mut changed = SOURCE.to_owned();
        changed.insert_str(fix.at as usize, &fix.insertion);
        assert_eq!(
            changed,
            "interface Contract {\n    i32 Count { get; set; }\n}\nclass Reader : Contract { public i32 Count { get; set; } }"
        );
        assert_eq!(fix.title, "Pull property up to Contract");
    }

    #[test]
    fn refuses_different_accessor_or_type_and_missing_implementer() {
        for sibling in [
            "class Second : Contract { public i32 Count { get; } }",
            "class Second : Contract { public i64 Count { get; set; } }",
            "class Second : Contract {}",
            "class Second : Contract { public i32 Count { get; set; } } class Third : Second {}",
        ] {
            assert!(pull(SOURCE, sibling).is_none(), "{sibling}");
        }
    }
}
