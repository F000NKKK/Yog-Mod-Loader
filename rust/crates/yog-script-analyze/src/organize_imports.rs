//! Remove only authored, file-local namespace imports that survive a
//! compiler proof without changing other declarations or semantic bindings.

use crate::ast::{Decl, DeclKind};
use crate::token::{Punct, Span, StrPart, Tok, Token};
use crate::{Checked, Env, check_source, check_with_semantics};
use yog_analysis::Report;
use yog_data::Diagnostic;

/// Disjoint UTF-8 ranges of unused, ordinary namespace imports. A failed
/// check, incomplete project context, global imports, aliases, static imports,
/// macros and commented/multiline directives are not guessed at.
#[must_use]
pub fn unused_usings(name: &str, text: &str, env: Env<'_>) -> Vec<Span> {
    unused_usings_with_attributes(name, text, env, &[])
}

/// The same compiler proof, with exact ordinary attribute name spans from a
/// build known not to load procedural macros. Unknown attributes stay opaque.
#[must_use]
pub fn unused_usings_with_attributes(
    name: &str,
    text: &str,
    env: Env<'_>,
    ordinary: &[Span],
) -> Vec<Span> {
    if crate::is_nanites(name) || env.macros.is_some() {
        return Vec::new();
    }
    let mut report = Report::new(name, text);
    let lexed = crate::lexer::lex(text, &mut report);
    if report.out.iter().any(Diagnostic::is_error)
        || unsafe_macro_syntax(&lexed, ordinary)
        || !lexed
            .iter()
            .any(|token| matches!(&token.tok, Tok::Keyword(word) if word.text == "using"))
    {
        return Vec::new();
    }
    let original = check_source(name, text, env, true);
    if !clean(&original) || !known_imports(&original.file.decls, env) {
        return Vec::new();
    }
    let (_, original_tokens) = check_with_semantics(name, text, env);
    let mut scratch = text.to_owned();
    let mut removed = Vec::new();
    for candidate in original
        .file
        .decls
        .iter()
        .filter_map(|decl| directive(decl, text))
    {
        let start = candidate.start as usize;
        let end = candidate.end as usize;
        scratch.replace_range(start..end, &" ".repeat(end - start));
        removed.push(candidate);
        if !preserves(name, &scratch, env, &original, &original_tokens, &removed) {
            removed.pop();
            scratch.replace_range(start..end, &text[start..end]);
        }
    }
    removed
}

fn clean(checked: &Checked) -> bool {
    checked.types.collects_semantics() && !checked.problems.iter().any(Diagnostic::is_error)
}

// The checker does not necessarily diagnose a never-used unknown namespace.
// Require every ordinary import in this file to be represented by a declared
// project/system namespace, including a namespace's parent segments.
fn known_imports(decls: &[Decl], env: Env<'_>) -> bool {
    let mut namespaces = Vec::new();
    declared_namespaces(decls, &[], &mut namespaces);
    declared_namespaces(&crate::system::DECLS, &[], &mut namespaces);
    for other in env.others {
        declared_namespaces(other, &[], &mut namespaces);
    }
    imports_known(decls, &namespaces)
}

fn declared_namespaces(decls: &[Decl], enclosing: &[String], out: &mut Vec<Vec<String>>) {
    for decl in decls {
        if let DeclKind::Namespace { path, body } = &decl.kind {
            let full: Vec<_> = enclosing
                .iter()
                .cloned()
                .chain(path.iter().map(|name| name.text.clone()))
                .collect();
            out.push(full.clone());
            if let Some(body) = body {
                declared_namespaces(body, &full, out);
            }
        }
    }
}

fn imports_known(decls: &[Decl], namespaces: &[Vec<String>]) -> bool {
    decls.iter().all(|decl| match &decl.kind {
        DeclKind::Using {
            path,
            statics: false,
            ..
        } => {
            let parts: Vec<_> = path.iter().map(|name| name.text.clone()).collect();
            namespaces.iter().any(|ns| ns.starts_with(&parts))
        }
        DeclKind::Namespace {
            body: Some(body), ..
        } => imports_known(body, namespaces),
        _ => true,
    })
}

fn directive(decl: &Decl, text: &str) -> Option<Span> {
    if !matches!(
        decl.kind,
        DeclKind::Using {
            global: false,
            statics: false,
            ..
        }
    ) || !decl.attributes.is_empty()
        || !decl.doc.is_empty()
        || !decl.modifiers.is_empty()
    {
        return None;
    }
    let source = text.get(decl.span.start as usize..decl.span.end as usize)?;
    // No internal comments or line endings may be lost, and whitespace masking
    // must keep both UTF-8 byte and UTF-16 offsets stable.
    (source.is_ascii()
        && source.starts_with("using")
        && source.ends_with(';')
        && !source.contains(['/', '\r', '\n']))
    .then_some(decl.span)
}

fn unsafe_macro_syntax(tokens: &[Token], ordinary: &[Span]) -> bool {
    tokens.iter().any(|token| match &token.tok {
        Tok::Keyword(word) => word.text == "macro",
        Tok::Punct(Punct::Hash | Punct::Dollar) => true,
        Tok::Str(parts) => parts.iter().any(|part| match part {
            StrPart::Expr { tokens, .. } => unsafe_macro_syntax(tokens, &[]),
            StrPart::Text(_) => false,
        }),
        _ => false,
    }) || tokens.windows(3).any(|window| {
        let [name, bang, open] = window else {
            return false;
        };
        matches!(name.tok, Tok::Ident(_))
            && bang.tok == Tok::Punct(Punct::Bang)
            && name.span.end == bang.span.start
            && bang.span.end == open.span.start
            && matches!(
                open.tok,
                Tok::Punct(Punct::LParen | Punct::LBrace | Punct::LBracket)
            )
    }) || tokens.windows(2).enumerate().any(|(index, pair)| {
        matches!(pair[0].tok, Tok::Punct(Punct::LBracket))
            && matches!(pair[1].tok, Tok::Ident(_))
            && !crate::format::resolved_attribute(&tokens[index + 1..], ordinary)
    })
}

fn inside(span: Span, removed: &[Span]) -> bool {
    removed
        .iter()
        .any(|candidate| candidate.start <= span.start && span.end <= candidate.end)
}

fn preserves(
    name: &str,
    scratch: &str,
    env: Env<'_>,
    original: &Checked,
    original_tokens: &[crate::SemanticToken],
    removed: &[Span],
) -> bool {
    let checked = check_source(name, scratch, env, true);
    if !clean(&checked)
        || !original
            .file
            .decls
            .iter()
            .filter(|decl| !inside(decl.span, removed))
            .eq(&checked.file.decls)
    {
        return false;
    }
    // Raw compiler marks supplement editor tokens, whose presentation may
    // suppress ambiguous binders. Exact origin and declaration span matter.
    if !same_marks(original, &checked, removed) {
        return false;
    }
    let (_, tokens) = check_with_semantics(name, scratch, env);
    original_tokens
        .iter()
        .filter(|token| !inside(token.span, removed))
        .eq(&tokens)
}

fn same_marks(old: &Checked, new: &Checked, removed: &[Span]) -> bool {
    let a = &old.types;
    let b = &new.types;
    old.symbols.defs == new.symbols.defs
        && old
            .symbols
            .refs
            .iter()
            .filter(|(span, _)| !inside(*span, removed))
            .eq(&new.symbols.refs)
        && a.semantic_marks()
            .iter()
            .filter(|(span, ..)| !inside(*span, removed))
            .eq(b.semantic_marks())
        && a.symbol_definitions()
            .iter()
            .filter(|(span, ..)| !inside(*span, removed))
            .eq(b.symbol_definitions())
        && a.applicable_calls()
            .iter()
            .filter(|(span, ..)| !inside(*span, removed))
            .eq(b.applicable_calls())
        && a.type_definitions()
            .iter()
            .filter(|mark| !inside(mark.span, removed))
            .eq(b.type_definitions())
        && a.parameter_hints() == b.parameter_hints()
        && a.inferred_bindings() == b.inferred_bindings()
        && a.attribute_details() == b.attribute_details()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_only_unused_namespace_and_keeps_comments() {
        let other = crate::declarations(
            "other.ys",
            "namespace Storage; public class Reader {}",
            Env::default(),
        );
        let others = [other.as_slice()];
        let text =
            "using System; // retain\r\nusing Storage;\r\nReader Read() { return new Reader(); }";
        let spans = unused_usings(
            "probe.ys",
            text,
            Env {
                others: &others,
                ..Env::default()
            },
        );
        let edits: Vec<_> = spans
            .iter()
            .map(|s| &text[s.start as usize..s.end as usize])
            .collect();
        assert_eq!(edits, ["using System;"]);
    }

    #[test]
    fn removes_only_one_of_two_jointly_required_imports() {
        let other = crate::declarations(
            "other.ys",
            "namespace Storage; public class Reader {}",
            Env::default(),
        );
        let others = [other.as_slice()];
        let text = "using Storage;\nusing Storage;\nReader Read() { return new Reader(); }";
        let spans = unused_usings(
            "probe.ys",
            text,
            Env {
                others: &others,
                ..Env::default()
            },
        );
        assert_eq!(spans, [Span::new(0, 14)]);
    }

    #[test]
    fn rejects_broken_global_static_alias_and_macro_sources() {
        for text in [
            "using System; Unknown Broken();",
            "using MissingNamespace; using System; class A {}",
            "using System; class Broken {",
            "global using System; class A {}",
            "using static System.Math; class A {}",
            "using Alias = i32; class A {}",
            "using System; string Name() => nameof!(A); class A {}",
            "using /* keep */ System; class A {}",
        ] {
            assert!(
                unused_usings("probe.ys", text, Env::default()).is_empty(),
                "{text}"
            );
        }
    }
}
