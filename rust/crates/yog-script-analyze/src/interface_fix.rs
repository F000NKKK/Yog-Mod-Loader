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

pub(crate) fn class_contract(class: &Decl) -> Option<(&crate::ast::TypeHeader, &[Decl])> {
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

pub(crate) fn interface_contract(interface: &Decl) -> Option<&[Decl]> {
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

fn verify_insertion(name: &str, text: &str, env: Env<'_>, at: u32, insertion: &str) -> Option<()> {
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

pub(crate) fn interface_target(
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

pub(crate) fn find_nominal<'a>(decls: &'a [Decl], span: Span, word: &str) -> Option<&'a Decl> {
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

pub(crate) fn primitive(ty: &crate::ast::Type) -> Option<(&str, Type)> {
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
pub(crate) struct Stub {
    pub(crate) name: String,
    pub(crate) params: Vec<Type>,
    pub(crate) result: Type,
    code: String,
    pub(crate) signature: String,
}
pub(crate) fn stub(method: &crate::ast::Method) -> Option<Stub> {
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
    let signature = format!("{result_word} {}({})", method.name.text, written.join(", "));
    Some(Stub {
        name: method.name.text.clone(),
        params,
        result,
        code: format!("public {signature} => todo!();"),
        signature,
    })
}
pub(crate) fn member_name(decl: &Decl) -> Option<&str> {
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
pub(crate) fn object_collision(decls: &[Decl], wanted: &str) -> bool {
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
pub(crate) fn class_insertion(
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
pub(crate) fn same_inserted_bindings(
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

/// An authored insertion at a byte boundary in the original document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceInsertion {
    pub at: u32,
    pub text: String,
}

/// Extracts an interface and adds its class base atomically in one document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractInterface {
    pub title: String,
    pub edits: Vec<InterfaceInsertion>,
}

fn selected_class(decls: &[Decl], selection: Span) -> Option<&Decl> {
    for decl in decls {
        if selection.start < decl.span.start || selection.end > decl.span.end {
            continue;
        }
        match &decl.kind {
            DeclKind::Type { word, .. } if word.text == "class" => return Some(decl),
            DeclKind::Namespace {
                body: Some(body), ..
            } => {
                if let Some(found) = selected_class(body, selection) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

fn system_uses(decls: &[Decl], name: &str) -> bool {
    decls
        .iter()
        .any(|d| member_name(d) == Some(name) || system_uses(d.kind.members(), name))
}

struct ExtractedMethod {
    signature: String,
    name_span: Span,
    spelling: String,
}

fn extracted_methods(body: &[Decl]) -> Option<Vec<ExtractedMethod>> {
    let mut seen: Vec<Stub> = Vec::new();
    let mut methods = Vec::new();
    for decl in body {
        let DeclKind::Method(method) = &decl.kind else {
            continue;
        };
        if !decl.has(Modifier::Public) || decl.has(Modifier::Static) {
            continue;
        }
        if method.body.is_none()
            || !decl.attributes.is_empty()
            || decl
                .modifiers
                .iter()
                .any(|m| !matches!(m, Modifier::Public | Modifier::Virtual))
        {
            return None;
        }
        let item = stub(method)?;
        if object_collision(&crate::system::DECLS, &item.name)
            || seen
                .iter()
                .any(|s| s.name == item.name && s.params == item.params)
        {
            return None;
        }
        methods.push(ExtractedMethod {
            signature: item.signature.clone(),
            name_span: method.name.span,
            spelling: item.name.clone(),
        });
        seen.push(item);
    }
    (!methods.is_empty()).then_some(methods)
}

fn extracted_text(
    text: &str,
    class: &Decl,
    interface: &str,
    methods: &[ExtractedMethod],
) -> Option<String> {
    let tail = text.get(class.span.end as usize..)?.split('\n').next()?;
    if !tail.trim().is_empty() {
        return None;
    }
    let prefix = text.get(..class.span.start as usize)?.rsplit('\n').next()?;
    let indent: String = prefix
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .collect();
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let access = if class.has(Modifier::Public) {
        "public "
    } else if class.has(Modifier::Internal) {
        "internal "
    } else {
        ""
    };
    let mut out = format!("{nl}{nl}{indent}{access}interface {interface} {{{nl}");
    for method in methods {
        out.push_str(&format!("{indent}    {};{nl}", method.signature));
    }
    out.push_str(&indent);
    out.push('}');
    Some(out)
}

/// Remap an existing authored range past sorted insertions.
#[must_use]
pub fn remap_interface_span(span: Span, edits: &[InterfaceInsertion]) -> Option<Span> {
    let mut shift = 0u32;
    for edit in edits {
        if span.end <= edit.at {
            break;
        }
        if span.start < edit.at {
            return None;
        }
        shift = shift.checked_add(u32::try_from(edit.text.len()).ok()?)?;
    }
    Some(Span {
        start: span.start.checked_add(shift)?,
        end: span.end.checked_add(shift)?,
    })
}

fn inserted_ranges(edits: &[InterfaceInsertion]) -> Option<Vec<Span>> {
    let mut shift = 0u32;
    let mut ranges = Vec::new();
    for edit in edits {
        let start = edit.at.checked_add(shift)?;
        let width = u32::try_from(edit.text.len()).ok()?;
        ranges.push(Span {
            start,
            end: start.checked_add(width)?,
        });
        shift = shift.checked_add(width)?;
    }
    Some(ranges)
}

fn unchanged_after_insert(
    before: &[SemanticToken],
    after: &[SemanticToken],
    edits: &[InterfaceInsertion],
) -> bool {
    let Some(ranges) = inserted_ranges(edits) else {
        return false;
    };
    let mut after = after.iter().filter(|t| {
        !ranges
            .iter()
            .any(|r| r.start <= t.span.start && t.span.end <= r.end)
    });
    before.iter().all(|old| {
        after.next().is_some_and(|new| {
            let definition = match old.definition {
                Some(span) => {
                    let Some(span) = remap_interface_span(span, edits) else {
                        return false;
                    };
                    Some(span)
                }
                None => None,
            };
            remap_interface_span(old.span, edits) == Some(new.span)
                && old.kind == new.kind
                && old.is_declaration == new.is_declaration
                && definition == new.definition
                && old.project_definition == new.project_definition
        })
    }) && after.next().is_none()
}

fn extractable_class(name: &str, text: &str, env: Env<'_>, class: &Decl) -> Option<Span> {
    let DeclKind::Type {
        name: class_name, ..
    } = &class.kind
    else {
        return None;
    };
    let hierarchy = crate::type_hierarchy(name, text, class_name.span.start as usize, env)?;
    (hierarchy.target.declaration.span == class_name.span
        && hierarchy.target.declaration.source.is_none()
        && hierarchy.supertypes.is_empty()
        && hierarchy.subtypes.is_empty())
    .then_some(class_name.span)
}

fn fresh_interface(name: &str, text: &str, siblings: &[&str], class_name: Span) -> Option<String> {
    let class_name = text.get(class_name.start as usize..class_name.end as usize)?;
    let interface = format!("I{}", crate::rename_identifier(class_name)?);
    if crate::rename_identifier(&interface).as_deref() != Some(interface.as_str())
        || system_uses(&crate::system::DECLS, &interface)
        || !crate::authored_identifier_spans(name, text, &interface).is_empty()
        || siblings
            .iter()
            .any(|s| !crate::authored_identifier_spans("sibling.ys", s, &interface).is_empty())
    {
        return None;
    }
    Some(interface)
}

/// Extract a same-file interface from a directly authored class without
/// existing bases or descendants. Every contract and prior binding is checked.
#[must_use]
pub fn extract_interface(
    name: &str,
    text: &str,
    selection: Span,
    env: Env<'_>,
    siblings: &[&str],
) -> Option<ExtractInterface> {
    text.get(selection.start as usize..selection.end as usize)?;
    if env.others.len() != siblings.len()
        || env.macros.is_some()
        || !crate::method_family_source_safe(name, text)
        || siblings
            .iter()
            .any(|s| !crate::method_family_source_safe("sibling.ys", s))
    {
        return None;
    }
    let checked = crate::check_source(name, text, env, true);
    if checked.problems.iter().any(Diagnostic::is_error) {
        return None;
    }
    let class = selected_class(&checked.file.decls, selection)?;
    let (header, body) = class_contract(class)?;
    if !header.bases.is_empty() {
        return None;
    }
    let class_name = extractable_class(name, text, env, class)?;
    let interface = fresh_interface(name, text, siblings, class_name)?;
    let methods = extracted_methods(body)?;
    let edits = vec![
        InterfaceInsertion {
            at: class_name.end,
            text: format!(" : {interface}"),
        },
        InterfaceInsertion {
            at: class.span.end,
            text: extracted_text(text, class, &interface, &methods)?,
        },
    ];
    verify_extraction(name, text, env, &edits, &interface, &methods)?;
    Some(ExtractInterface {
        title: format!("Extract interface {interface} ({} methods)", methods.len()),
        edits,
    })
}

fn verify_extraction(
    name: &str,
    text: &str,
    env: Env<'_>,
    edits: &[InterfaceInsertion],
    interface: &str,
    methods: &[ExtractedMethod],
) -> Option<()> {
    let mut changed = text.to_owned();
    for edit in edits.iter().rev() {
        changed.insert_str(edit.at as usize, &edit.text);
    }
    let _: u32 = changed.len().try_into().ok()?;
    let (_, before) = check_with_semantics(name, text, env);
    let (problems, after) = check_with_semantics(name, &changed, env);
    if problems.iter().any(Diagnostic::is_error) || !unchanged_after_insert(&before, &after, edits)
    {
        return None;
    }
    verify_extracted_contract(name, &changed, env, edits, interface, methods)
}

fn verify_extracted_contract(
    name: &str,
    changed: &str,
    env: Env<'_>,
    edits: &[InterfaceInsertion],
    interface: &str,
    methods: &[ExtractedMethod],
) -> Option<()> {
    let [base, decl]: [Span; 2] = inserted_ranges(edits)?.try_into().ok()?;
    let target = crate::type_definition(name, changed, base.start as usize + " : ".len(), env)?;
    if target.source.is_some()
        || target.spelling != interface
        || target.span.start < decl.start
        || target.span.end > decl.end
    {
        return None;
    }
    let checked = crate::check_source(name, changed, env, true);
    let contract =
        interface_contract(find_nominal(&checked.file.decls, target.span, "interface")?)?;
    if contract.len() != methods.len() {
        return None;
    }
    for (decl, old) in contract.iter().zip(methods) {
        let DeclKind::Method(method) = &decl.kind else {
            return None;
        };
        if stub(method)?.signature != old.signature || method.body.is_some() {
            return None;
        }
        let expected = remap_interface_span(old.name_span, edits)?;
        let targets =
            crate::type_implementations(name, changed, method.name.span.start as usize, env);
        if targets.len() != 1
            || targets[0].source.is_some()
            || targets[0].span != expected
            || targets[0].spelling != old.spelling
        {
            return None;
        }
    }
    Some(())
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
    fn extracts_authored_instance_overloads() {
        let source = "public class ExtractProbe { public i32 Measure(i32 value) => value; public i32 Measure(string value) => 0; private i32 Hidden() => 5; public static i32 Utility() => 6; }\r\n";
        let at = source.find("ExtractProbe").unwrap();
        let fix = extract_interface("a.ys", source, Span::new(at, at), Env::default(), &[])
            .expect("checked interface extraction");
        assert_eq!(fix.edits.len(), 2);
        assert_eq!(fix.edits[0].text, " : IExtractProbe");
        assert_eq!(
            fix.edits[1].text,
            "\r\n\r\npublic interface IExtractProbe {\r\n    i32 Measure(i32 value);\r\n    i32 Measure(string value);\r\n}"
        );
        let mut changed = source.to_owned();
        for edit in fix.edits.iter().rev() {
            changed.insert_str(edit.at as usize, &edit.text);
        }
        assert!(
            !crate::check("a.ys", &changed)
                .problems
                .iter()
                .any(Diagnostic::is_error)
        );
        let body = source.find("Hidden").unwrap();
        assert_eq!(
            extract_interface("a.ys", source, Span::new(body, body), Env::default(), &[]),
            Some(fix)
        );
    }

    #[test]
    fn extraction_declines_unsafe_nominal_contracts() {
        for source in [
            "class Probe<T> { public i32 Measure() => 1; }",
            "class Probe { public T Measure<T>(T value) => value; }",
            "class Probe { public static i32 Measure() => 1; }",
            "class IProbe {}\nclass Probe { public i32 Measure() => 1; }",
            "class Probe { public i32 Measure() => 1; }\nclass Derived : Probe {}",
            "class Probe { public i32 Measure() => 1; } // trailing note",
            "interface Base {}\nclass Probe : Base { public i32 Measure() => 1; }",
        ] {
            let at = source.find("class Probe").unwrap() + "class ".len();
            assert!(
                extract_interface("a.ys", source, Span::new(at, at), Env::default(), &[]).is_none(),
                "{source}"
            );
        }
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
