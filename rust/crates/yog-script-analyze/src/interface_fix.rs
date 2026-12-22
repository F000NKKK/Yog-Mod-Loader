//! Generate missing methods for a proven authored interface contract.

use crate::ast::{Decl, DeclKind, Modifier};
use crate::token::{Punct, Span, Tok};
use crate::{Env, SemanticToken, Type, check_with_semantics};
use yog_analysis::Report;
use yog_data::{Diagnostic, LineCol};
use yog_ids::script_problem;

/// A verified insertion into the selected class, not an edit to the interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceFix {
    pub title: String,
    pub at: u32,
    pub insertion: String,
}

fn class_contract(class: &Decl) -> Option<(&crate::ast::TypeHeader, &[Decl])> {
    let DeclKind::Type { header, body, .. } = &class.kind else {
        return None;
    };
    if !class.attributes.is_empty()
        || class
            .modifiers
            .iter()
            .any(|m| !matches!(m, Modifier::Public | Modifier::Internal | Modifier::Sealed))
        || !header.generics.is_empty()
        || !header.constraints.is_empty()
        || !header.has.is_empty()
        || header.ctor.is_some()
    {
        return None;
    }
    Some((header, body))
}

fn interface_contract(interface: &Decl) -> Option<&[Decl]> {
    let DeclKind::Type { header, body, .. } = &interface.kind else {
        return None;
    };
    if !interface.attributes.is_empty()
        || interface
            .modifiers
            .iter()
            .any(|m| !matches!(m, Modifier::Public | Modifier::Internal))
        || !header.generics.is_empty()
        || !header.bases.is_empty()
        || !header.constraints.is_empty()
        || !header.has.is_empty()
    {
        return None;
    }
    Some(body)
}

/// Only direct, non-generic authored method contracts with exact primitive
/// signatures. The existing compiler must confirm the complete insertion.
#[must_use]
pub fn generate_interface(
    name: &str,
    text: &str,
    diagnostic: Span,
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
    let class = find_nominal(&checked.file.decls, diagnostic, "class")?;
    let (header, body) = class_contract(class)?;
    let target = interface_target(name, text, header, env)?;
    let (decls, source) = match target.source {
        None => (checked.file.decls.as_slice(), text),
        Some(i) => (*env.others.get(i)?, *siblings.get(i)?),
    };
    let interface = find_nominal(decls, target.span, "interface")?;
    let contract = interface_contract(interface)?;
    crate::hierarchy_outline("contract.ys", source, target.span, &target.spelling)?;
    if !checked.problems.iter().any(Diagnostic::is_error)
        || checked
            .problems
            .iter()
            .filter(|p| p.is_error())
            .any(|p| !matches_inherit(p, text, diagnostic))
    {
        return None;
    }
    let methods = missing_methods(body, contract)?;
    if methods.is_empty() {
        return None;
    }
    let (at, insertion) = class_insertion(name, text, class, &methods)?;
    verify_insertion(name, text, env, at, &insertion)?;
    Some(InterfaceFix {
        title: format!("Implement {} ({})", target.spelling, methods.len()),
        at,
        insertion,
    })
}

fn verify_insertion(
    name: &str,
    text: &str,
    env: Env<'_>,
    at: u32,
    insertion: &str,
) -> Option<()> {
    let mut changed = text.to_owned();
    changed.insert_str(at as usize, insertion);
    let _: u32 = changed.len().try_into().ok()?;
    let (_, before) = check_with_semantics(name, text, env);
    let (problems, after) = check_with_semantics(name, &changed, env);
    if problems.iter().any(Diagnostic::is_error)
        || !same_inserted_bindings(&before, &after, at, u32::try_from(insertion.len()).ok()?)
    {
        return None;
    }
    Some(())
}

fn interface_target(
    name: &str,
    text: &str,
    header: &crate::ast::TypeHeader,
    env: Env<'_>,
) -> Option<crate::TypeDefinition> {
    let [base] = header.bases.as_slice() else {
        return None;
    };
    let crate::ast::TypeKind::Path { path, args } = &base.kind else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let written = path.last()?;
    crate::type_definition(name, text, written.span.start as usize, env)
}

fn find_nominal<'a>(decls: &'a [Decl], span: Span, word: &str) -> Option<&'a Decl> {
    for decl in decls {
        match &decl.kind {
            DeclKind::Type { word: w, name, .. } if w.text == word && name.span == span => {
                return Some(decl);
            }
            DeclKind::Namespace {
                body: Some(body), ..
            } => {
                if let Some(found) = find_nominal(body, span, word) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

fn matches_inherit(error: &Diagnostic, text: &str, at: Span) -> bool {
    let start = LineCol::of(text, at.start as usize);
    let end = LineCol::of(text, at.end as usize);
    error
        .code
        .as_ref()
        .is_some_and(|c| c.as_str() == script_problem::INHERIT)
        && error.line == Some(start.line)
        && error.col == Some(start.col)
        && error.end_line == Some(end.line)
        && error.end_col == Some(end.col)
}

fn primitive(ty: &crate::ast::Type) -> Option<(&str, Type)> {
    let crate::ast::TypeKind::Path { path, args } = &ty.kind else {
        return None;
    };
    let [name] = path.as_slice() else { return None };
    if !args.is_empty()
        || !matches!(
            name.text.as_str(),
            "bool"
                | "char"
                | "string"
                | "i8"
                | "i16"
                | "i32"
                | "i64"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "f32"
                | "f64"
                | "decimal"
                | "void"
        )
    {
        return None;
    }
    Some((&name.text, crate::typeck::builtin_type(&name.text)?))
}
struct Stub {
    name: String,
    params: Vec<Type>,
    result: Type,
    code: String,
}
fn stub(method: &crate::ast::Method) -> Option<Stub> {
    if !method.generics.is_empty()
        || !method.constraints.is_empty()
        || method.requires.is_some()
        || method.explicit.is_some()
        || crate::rename_identifier(&method.name.text).as_deref() != Some(method.name.text.as_str())
    {
        return None;
    }
    let (result_word, result) = match &method.ret {
        Some(ty) => primitive(ty)?,
        None => ("void", Type::Void),
    };
    let mut params = Vec::new();
    let mut written = Vec::new();
    for param in &method.params {
        if param.extension
            || param.params
            || param.pass.is_some()
            || param.lifetime.is_some()
            || param.default.is_some()
            || crate::rename_identifier(&param.name.text).as_deref()
                != Some(param.name.text.as_str())
        {
            return None;
        }
        let (word, ty) = primitive(&param.ty)?;
        if ty == Type::Void {
            return None;
        }
        params.push(ty);
        written.push(format!("{word} {}", param.name.text));
    }
    Some(Stub {
        name: method.name.text.clone(),
        params,
        result,
        code: format!(
            "public {result_word} {}({}) => todo!();",
            method.name.text,
            written.join(", ")
        ),
    })
}
fn member_name(decl: &Decl) -> Option<&str> {
    match &decl.kind {
        DeclKind::Method(m) => Some(&m.name.text),
        DeclKind::Field(f) => Some(&f.name.text),
        DeclKind::Property { name, .. }
        | DeclKind::Event { name, .. }
        | DeclKind::Type { name, .. }
        | DeclKind::Enum { name, .. } => Some(&name.text),
        DeclKind::Ctor(c) => Some(&c.name.text),
        _ => None,
    }
}
fn object_collision(decls: &[Decl], wanted: &str) -> bool {
    decls.iter().any(|decl| match &decl.kind {
        DeclKind::Type { name, body, .. } if name.text == "Object" => body
            .iter()
            .any(|member| member_name(member) == Some(wanted)),
        DeclKind::Namespace {
            body: Some(body), ..
        } => object_collision(body, wanted),
        _ => false,
    })
}

fn exact_existing(class: &[Decl], wanted: &Stub) -> Option<bool> {
    let mut exact = false;
    for own in class
        .iter()
        .filter(|d| member_name(d) == Some(wanted.name.as_str()))
    {
        let DeclKind::Method(method) = &own.kind else {
            return None;
        };
        let given = stub(method)?;
        if given.params != wanted.params {
            continue;
        }
        if exact
            || given.result != wanted.result
            || !own.has(Modifier::Public)
            || own
                .modifiers
                .iter()
                .any(|m| !matches!(m, Modifier::Public | Modifier::Virtual))
            || method.body.is_none()
            || !own.attributes.is_empty()
        {
            return None;
        }
        exact = true;
    }
    Some(exact)
}

fn missing_methods(class: &[Decl], contract: &[Decl]) -> Option<Vec<String>> {
    let mut stubs: Vec<Stub> = Vec::new();
    let mut missing = Vec::new();
    // Unknown declaration kinds could introduce collisions; decline them.
    if class.iter().any(|d| member_name(d).is_none()) {
        return None;
    }
    for decl in contract {
        let DeclKind::Method(method) = &decl.kind else {
            return None;
        };
        if method.body.is_some()
            || !decl.attributes.is_empty()
            || decl
                .modifiers
                .iter()
                .any(|m| !matches!(m, Modifier::Public))
        {
            return None;
        }
        let wanted = stub(method)?;
        if object_collision(&crate::system::DECLS, &wanted.name)
            || stubs
                .iter()
                .any(|s| s.name == wanted.name && s.params == wanted.params)
        {
            return None;
        }
        if !exact_existing(class, &wanted)? {
            missing.push(wanted.code.clone());
        }
        stubs.push(wanted);
    }
    Some(missing)
}
fn class_insertion(
    name: &str,
    text: &str,
    class: &Decl,
    methods: &[String],
) -> Option<(u32, String)> {
    let mut report = Report::new(name, text);
    let tokens = crate::lexer::lex(text, &mut report);
    let closing = tokens
        .iter()
        .find(|t| t.span.end == class.span.end && matches!(t.tok, Tok::Punct(Punct::RBrace)))?;
    let close = closing.span.start as usize;
    let line = text[..close].rfind('\n').map_or(0, |i| i + 1);
    let prefix = &text[line..close];
    let own_line = prefix.chars().all(|c| matches!(c, ' ' | '\t'));
    let class_start = class.span.start as usize;
    let class_line = text[..class_start].rfind('\n').map_or(0, |i| i + 1);
    let fallback = text[class_line..class_start]
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .collect::<String>();
    let indent = if own_line { prefix } else { &fallback };
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut insertion = String::new();
    if !own_line {
        insertion.push_str(newline);
    }
    for method in methods {
        insertion.push_str(indent);
        insertion.push_str("    ");
        insertion.push_str(method);
        insertion.push_str(newline);
    }
    if !own_line {
        insertion.push_str(indent);
    }
    Some((
        u32::try_from(if own_line { line } else { close }).ok()?,
        insertion,
    ))
}
fn same_inserted_bindings(
    before: &[SemanticToken],
    after: &[SemanticToken],
    at: u32,
    width: u32,
) -> bool {
    let Some(end) = at.checked_add(width) else {
        return false;
    };
    let mapped = |span: Span| {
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
    };
    let mut after = after
        .iter()
        .filter(|token| token.span.end <= at || token.span.start >= end);
    before.iter().all(|old| {
        after.next().is_some_and(|new| {
            let definition = match old.definition {
                Some(span) => {
                    let Some(span) = mapped(span) else {
                        return false;
                    };
                    Some(span)
                }
                None => None,
            };
            mapped(old.span) == Some(new.span)
                && old.kind == new.kind
                && old.is_declaration == new.is_declaration
                && definition == new.definition
                && old.project_definition == new.project_definition
        })
    }) && after.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fix(source: &str, contract: &str, selected: &str) -> Option<InterfaceFix> {
        let declarations = crate::declarations("contract.ys", contract, Env::default());
        let others = [declarations.as_slice()];
        let siblings = [contract];
        let at = source.find(selected)?;
        generate_interface(
            "impl.ys",
            source,
            Span::new(at, at + selected.len()),
            Env {
                others: &others,
                ..Default::default()
            },
            &siblings,
        )
    }

    #[test]
    fn refuses_wrong_diagnostic_and_incomplete_or_unsupported_contract() {
        let source = "class Probe : Contract { }";
        assert!(fix(source, "interface Contract { i32 Read(); }", "Contract").is_none());
        assert!(
            fix(
                "class Probe : Contract {",
                "interface Contract { i32 Read(); }",
                "Probe"
            )
            .is_none()
        );
        assert!(
            fix(
                source,
                "interface Contract { i32 Count { get; set; } }",
                "Probe"
            )
            .is_none()
        );
        assert!(
            fix(
                "class Probe : Contract<i32> { }",
                "interface Contract<T> { T Read(); }",
                "Probe"
            )
            .is_none()
        );
        assert!(
            fix(
                source,
                "interface Parent { i32 Read(); } interface Contract : Parent {}",
                "Probe"
            )
            .is_none()
        );
    }
}
