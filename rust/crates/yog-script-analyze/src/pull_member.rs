//! Pull an authored instance method contract into its existing interface.
use crate::ast::{Decl, DeclKind, Method, Modifier};
use crate::interface_fix::{
    InterfaceFix, Stub, class_contract, class_insertion, find_nominal, interface_contract,
    interface_target, member_name, object_collision, same_inserted_bindings, stub,
};
use crate::semantic::written_name;
use crate::token::Span;
use crate::{Env, TypeDefinition, check_with_semantics};

fn method_contract(decl: &Decl) -> Option<(&Method, Stub)> {
    let DeclKind::Method(method) = &decl.kind else {
        return None;
    };
    if decl.modifiers.as_slice() != [Modifier::Public]
        || !decl.attributes.is_empty()
        || method.body.is_none()
    {
        return None;
    }
    Some((method, stub(method)?))
}

fn selected<'a>(decls: &'a [Decl], text: &str, selection: Span) -> Option<(&'a Decl, &'a Decl)> {
    let mut found = None;
    for decl in decls {
        let result = match &decl.kind {
            DeclKind::Type { word, body, .. } if word.text == "class" => {
                let mut methods = body.iter().filter(|d| {
                    let DeclKind::Method(m) = &d.kind else {
                        return false;
                    };
                    written_name(text, m.name.span, &m.name.text)
                        && if selection.start == selection.end {
                            (m.name.span.start..m.name.span.end).contains(&selection.start)
                        } else {
                            selection == m.name.span
                        }
                });
                let method = methods.next();
                if methods.next().is_some() {
                    return None;
                }
                method.map(|m| (decl, m))
            }
            DeclKind::Namespace {
                body: Some(body), ..
            } => selected(body, text, selection),
            _ => None,
        };
        if let Some(result) = result
            && found.replace(result).is_some()
        {
            return None;
        }
    }
    found
}

struct Expected {
    target: TypeDefinition,
    code: String,
    methods: Vec<TypeDefinition>,
}

fn direct_method(
    class: &Decl,
    goal: &Stub,
    source_text: &str,
    source: Option<usize>,
) -> Option<TypeDefinition> {
    let (header, body) = class_contract(class)?;
    if header.bases.len() != 1 || body.iter().any(|d| member_name(d).is_none()) {
        return None;
    }
    let mut members = body
        .iter()
        .filter(|d| member_name(d) == Some(goal.name.as_str()));
    let (method, given) = method_contract(members.next()?)?;
    if members.next().is_some()
        || given.params != goal.params
        || given.result != goal.result
        || !written_name(source_text, method.name.span, &method.name.text)
    {
        return None;
    }
    Some(TypeDefinition {
        source,
        span: method.name.span,
        spelling: method.name.text.clone(),
    })
}

fn conforming_methods(
    name: &str,
    text: &str,
    env: Env<'_>,
    siblings: &[&str],
    decls: &[Decl],
    target: &TypeDefinition,
    goal: &Stub,
) -> Option<Vec<TypeDefinition>> {
    let hierarchy = crate::type_hierarchy(name, text, target.span.start as usize, env)?;
    if hierarchy.target.declaration != *target
        || hierarchy.target.arity != 0
        || !hierarchy.supertypes.is_empty()
    {
        return None;
    }
    let mut methods = Vec::new();
    for subtype in hierarchy.subtypes {
        if subtype.arity != 0 {
            return None;
        }
        let origin = subtype.declaration.source;
        let (file, source_text) = match origin {
            None => (decls, text),
            Some(i) => (*env.others.get(i)?, *siblings.get(i)?),
        };
        let implementer = find_nominal(file, subtype.declaration.span, "class")?;
        methods.push(direct_method(implementer, goal, source_text, origin)?);
    }
    Some(methods)
}

fn expected_contract(
    name: &str,
    text: &str,
    selection: Span,
    env: Env<'_>,
    siblings: &[&str],
    decls: &[Decl],
) -> Option<Expected> {
    let (class, selected) = selected(decls, text, selection)?;
    let (method, goal) = method_contract(selected)?;
    let (header, _) = class_contract(class)?;
    let target = interface_target(name, text, header, env)?;
    if target.source.is_some() {
        return None;
    }
    let interface = find_nominal(decls, target.span, "interface")?;
    let contract = interface_contract(interface)?;
    if contract.iter().any(|d| {
        !matches!(&d.kind,DeclKind::Method(m) if m.body.is_none())
            || member_name(d) == Some(method.name.text.as_str())
    }) || object_collision(&crate::system::DECLS, &method.name.text)
    {
        return None;
    }
    let methods = conforming_methods(name, text, env, siblings, decls, &target, &goal)?;
    if !methods
        .iter()
        .any(|m| m.source.is_none() && m.span == method.name.span)
    {
        return None;
    }
    Some(Expected {
        target,
        code: format!("{};", goal.signature),
        methods,
    })
}

/// Extend a same-file interface with one authored public instance method.
/// Every discovered implementer must already have the exact contract; no bodies move.
#[must_use]
pub fn pull_member_up(
    name: &str,
    text: &str,
    selection: Span,
    env: Env<'_>,
    siblings: &[&str],
) -> Option<InterfaceFix> {
    if env.others.len() != siblings.len()
        || env.macros.is_some()
        || !crate::method_family_source_safe(name, text)
        || siblings
            .iter()
            .any(|text| !crate::method_family_source_safe("sibling.ys", text))
    {
        return None;
    }
    let checked = crate::check_source(name, text, env, true);
    if checked.problems.iter().any(yog_data::Diagnostic::is_error) {
        return None;
    }
    let Some(expected) =
        expected_contract(name, text, selection, env, siblings, &checked.file.decls)
    else {
        return crate::pull_property::pull_property(
            name,
            text,
            selection,
            env,
            &checked.file.decls,
        );
    };
    let interface = find_nominal(&checked.file.decls, expected.target.span, "interface")?;
    let (at, insertion) =
        class_insertion(name, text, interface, std::slice::from_ref(&expected.code))?;
    verify(name, text, env, &expected, at, &insertion)?;
    Some(InterfaceFix {
        title: format!("Pull member up to {}", expected.target.spelling),
        at,
        insertion,
    })
}

fn shift(span: Span, at: u32, width: u32) -> Option<Span> {
    if span.end <= at {
        Some(span)
    } else if span.start >= at {
        Some(Span {
            start: span.start.checked_add(width)?,
            end: span.end.checked_add(width)?,
        })
    } else {
        None
    }
}

fn verify(
    name: &str,
    text: &str,
    env: Env<'_>,
    expected: &Expected,
    at: u32,
    insertion: &str,
) -> Option<()> {
    let width = u32::try_from(insertion.len()).ok()?;
    let mut changed = text.to_owned();
    changed.insert_str(at as usize, insertion);
    let _: u32 = changed.len().try_into().ok()?;
    let (_, before) = check_with_semantics(name, text, env);
    let (problems, after) = check_with_semantics(name, &changed, env);
    if problems.iter().any(yog_data::Diagnostic::is_error)
        || !same_inserted_bindings(&before, &after, at, width)
    {
        return None;
    }
    verify_family(name, &changed, env, expected, at, width)
}

fn verify_family(
    name: &str,
    changed: &str,
    env: Env<'_>,
    expected: &Expected,
    at: u32,
    width: u32,
) -> Option<()> {
    let parsed = crate::parse(name, changed);
    let interface = find_nominal(
        &parsed.file.decls,
        shift(expected.target.span, at, width)?,
        "interface",
    )?;
    let spelling = &expected.methods.first()?.spelling;
    let mut declarations =
        interface_contract(interface)?
            .iter()
            .filter_map(|decl| match &decl.kind {
                DeclKind::Method(m) if m.name.text.as_str() == spelling.as_str() => Some(m),
                _ => None,
            });
    let method = declarations.next()?;
    if declarations.next().is_some()
        || method.body.is_some()
        || method.name.span.start < at
        || method.name.span.end > at.checked_add(width)?
        || !written_name(changed, method.name.span, spelling)
    {
        return None;
    }
    let mut wanted = expected.methods.clone();
    for item in &mut wanted {
        if item.source.is_none() {
            item.span = shift(item.span, at, width)?;
        }
    }
    wanted.push(TypeDefinition {
        source: None,
        span: method.name.span,
        spelling: spelling.clone(),
    });
    let key = |target: &TypeDefinition| (target.source, target.span.start, target.span.end);
    wanted.sort_by_key(key);
    let mut family =
        crate::method_rename_family(name, changed, method.name.span.start as usize, env)?;
    family.sort_by_key(key);
    (wanted == family).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pull(text: &str, sibling: Option<&str>) -> Option<InterfaceFix> {
        let at = text.find("public i32 Read")? + "public i32 ".len();
        let span = Span::new(at, at + "Read".len());
        let decls = sibling.map(|source| crate::declarations("Closed.ys", source, Env::default()));
        let others: Vec<_> = decls.iter().map(Vec::as_slice).collect();
        let siblings: Vec<_> = sibling.into_iter().collect();
        pull_member_up(
            "Open.ys",
            text,
            span,
            Env {
                others: &others,
                ..Env::default()
            },
            &siblings,
        )
    }
    const SOURCE: &str = "interface Contract {}\nclass Reader : Contract { public i32 Read(i32 value) => value + 1; }\ni32 Use(Reader reader) => reader.Read(2);";
    #[test]
    fn pulls_contract_without_moving_body_and_preserves_matching_implementers() {
        let sibling = "class Second : Contract { public i32 Read(i32 value) => value * 2; }";
        let fix = pull(SOURCE, Some(sibling)).expect("checked contract in both classes");
        let mut changed = SOURCE.to_owned();
        changed.insert_str(fix.at as usize, &fix.insertion);
        assert_eq!(
            changed,
            "interface Contract {\n    i32 Read(i32 value);\n}\nclass Reader : Contract { public i32 Read(i32 value) => value + 1; }\ni32 Use(Reader reader) => reader.Read(2);"
        );
        assert_eq!(fix.title, "Pull member up to Contract");
    }
    #[test]
    fn rejects_missing_or_inexact_implementer_and_existing_overload() {
        for sibling in [
            "class Missing : Contract {}",
            "class Wrong : Contract { public i64 Read(i32 value) => 0; }",
            "class Hidden : Contract { private i32 Read(i32 value) => value; }",
            "interface Extended : Contract {}",
        ] {
            assert!(pull(SOURCE, Some(sibling)).is_none(), "{sibling}");
        }
        assert!(
            pull(
                &SOURCE.replace(
                    "interface Contract {}",
                    "interface Contract { i32 Read(string value); }"
                ),
                None
            )
            .is_none()
        );
        assert!(
            pull(
                &SOURCE.replace("class Reader : Contract", "class Reader"),
                None
            )
            .is_none()
        );
    }
    #[test]
    fn refuses_static_and_unselected_member() {
        let text = SOURCE.replace("public i32 Read", "public static i32 Read");
        let at = text.find("Read").expect("method name");
        assert!(
            pull_member_up("Open.ys", &text, Span::new(at, at + 4), Env::default(), &[]).is_none()
        );
        assert!(pull_member_up("Open.ys", SOURCE, Span::new(0, 0), Env::default(), &[]).is_none());
    }
}
