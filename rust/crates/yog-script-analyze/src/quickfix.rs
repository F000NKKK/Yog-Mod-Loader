//! Conservative compiler-checked quick fixes for authored Yog Script.

use std::collections::BTreeMap;

use crate::ast::{Decl, DeclKind, Modifier, Name};
use crate::token::{Punct, Span, StrPart, Tok, Token};
use crate::{Env, SemanticKind, SemanticToken, check_with_semantics};
use yog_analysis::Report;
use yog_data::{Diagnostic, LineCol};
use yog_ids::script_problem;

/// A verified insertion into the current source, not a change to another file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportFix {
    pub title: String,
    pub insertion: String,
}

/// Eager, same-document text edits for a verified type import completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportCompletion {
    pub range: Span,
    pub spelling: String,
    pub kind: SemanticKind,
    pub fix: ImportFix,
}

/// Expand the incomplete name in scratch, then require exactly the same
/// compiler proof as the unknown-type quick fix. No edits to sibling files.
#[must_use]
pub fn complete_imports(
    name: &str,
    text: &str,
    offset: usize,
    env: Env<'_>,
    siblings: &[&str],
) -> Vec<ImportCompletion> {
    if crate::is_nanites(name) || env.macros.is_some() || env.others.len() != siblings.len() {
        return Vec::new();
    }
    let Some((range, prefix)) = crate::completion::import_site(text, offset) else {
        return Vec::new();
    };
    if unresolved_identifier(name, text, range).is_none() {
        return Vec::new();
    }
    let (problems, _) = check_with_semantics(name, text, env);
    if !problems
        .iter()
        .any(|problem| matches_unknown_type(problem, text, range))
    {
        return Vec::new();
    }
    let mut names = BTreeMap::new();
    for (decls, source) in env.others.iter().zip(siblings) {
        import_names(source, decls, &prefix, &mut names);
    }
    // Each admitted row requires two full compiler checks. Bound the work
    // for a single interactive request, with deterministic prefix ordering.
    names
        .into_iter()
        .take(16)
        .filter_map(|(spelling, kind)| {
            let completed = format!(
                "{}{}{}",
                &text[..range.start as usize],
                spelling,
                &text[range.end as usize..]
            );
            let _: u32 = completed.len().try_into().ok()?;
            let full = Span::new(range.start as usize, range.start as usize + spelling.len());
            let fix = missing_import(name, &completed, full, env, siblings)?;
            Some(ImportCompletion {
                range,
                spelling,
                kind,
                fix,
            })
        })
        .collect()
}

fn import_names(
    text: &str,
    decls: &[Decl],
    prefix: &str,
    names: &mut BTreeMap<String, SemanticKind>,
) {
    for decl in decls {
        if let DeclKind::Namespace {
            body: Some(body), ..
        } = &decl.kind
        {
            import_names(text, body, prefix, names);
        } else if let Some(name) = candidate_name(decl)
            && name.text.starts_with(prefix)
            && !crate::spelling::is_keyword(&name.text)
            && authored_name(text, name) == Some(name.text.as_str())
        {
            let kind = if matches!(decl.kind, DeclKind::Enum { .. }) {
                SemanticKind::Enum
            } else {
                SemanticKind::Type
            };
            names.insert(name.text.clone(), kind);
        }
    }
}

/// Import a unique authored non-generic public type in another project source.
/// Ambiguous targets, other errors, macro-dependent sources, and changed
/// existing bindings produce no suggestion. The range is rechecked.
#[must_use]
pub fn missing_import(
    name: &str,
    text: &str,
    diagnostic: Span,
    env: Env<'_>,
    siblings: &[&str],
) -> Option<ImportFix> {
    if crate::is_nanites(name) || env.macros.is_some() || env.others.len() != siblings.len() {
        return None;
    }
    let spelling = unresolved_identifier(name, text, diagnostic)?;
    let (problems, before) = check_with_semantics(name, text, env);
    let mut errors = problems.iter().filter(|problem| problem.is_error());
    if !errors
        .next()
        .is_some_and(|error| matches_unknown_type(error, text, diagnostic))
        || errors.any(|error| !matches_unknown_type(error, text, diagnostic))
    {
        return None;
    }
    let target = unique_candidate(&spelling, env.others, siblings)?;
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let insertion = format!("using {};{newline}", target.namespace);
    let changed = format!("{insertion}{text}");
    let _: u32 = changed.len().try_into().ok()?;
    let shift = u32::try_from(insertion.len()).ok()?;
    let moved = shifted(diagnostic, shift);
    let (problems, after) = check_with_semantics(name, &changed, env);
    if problems.iter().any(Diagnostic::is_error)
        || !verified_target(&after, moved, &target, &spelling)
        || !same_bindings(&before, &after, diagnostic, shift)
    {
        return None;
    }
    Some(ImportFix {
        title: format!("Add using {}", target.namespace),
        insertion,
    })
}

fn unresolved_identifier(name: &str, text: &str, at: Span) -> Option<String> {
    let source = text.get(at.start as usize..at.end as usize)?;
    let spelling = crate::rename_identifier(source)?;
    let mut report = Report::new(name, text);
    let tokens = crate::lexer::lex(text, &mut report);
    if report.out.iter().any(Diagnostic::is_error)
        || tokens.iter().any(has_macro_syntax)
        || tokens.windows(2).any(|pair| {
            matches!(pair[0].tok, Tok::Punct(Punct::LBracket))
                && matches!(pair[1].tok, Tok::Ident(_))
        })
    {
        return None;
    }
    tokens
        .iter()
        .any(|token| {
            token.span == at && matches!(&token.tok, Tok::Ident(name) if name == &spelling)
        })
        .then_some(spelling)
}

fn has_macro_syntax(token: &Token) -> bool {
    match &token.tok {
        // Do not shift even a line-sensitive macro.
        Tok::Punct(Punct::Bang | Punct::Hash) => true,
        Tok::Str(parts) => parts.iter().any(|part| match part {
            StrPart::Expr { tokens, .. } => tokens.iter().any(has_macro_syntax),
            StrPart::Text(_) => false,
        }),
        _ => false,
    }
}

fn matches_unknown_type(error: &Diagnostic, text: &str, at: Span) -> bool {
    let start = LineCol::of(text, at.start as usize);
    let end = LineCol::of(text, at.end as usize);
    error
        .code
        .as_ref()
        .is_some_and(|code| code.as_str() == script_problem::UNKNOWN_TYPE)
        && error.line == Some(start.line)
        && error.col == Some(start.col)
        && error.end_line == Some(end.line)
        && error.end_col == Some(end.col)
}

struct Candidate {
    source: usize,
    span: Span,
    namespace: String,
}

fn unique_candidate(spelling: &str, others: &[&[Decl]], siblings: &[&str]) -> Option<Candidate> {
    let mut candidates = Vec::new();
    for (index, (decls, text)) in others.iter().zip(siblings).enumerate() {
        collect_candidates(index, text, decls, &[], spelling, &mut candidates)?;
    }
    if candidates.len() == 1 {
        candidates.pop()
    } else {
        None
    }
}

fn collect_candidates<'a>(
    source: usize,
    text: &'a str,
    decls: &[Decl],
    enclosing: &[&'a str],
    spelling: &str,
    candidates: &mut Vec<Candidate>,
) -> Option<()> {
    let mut namespace = enclosing.to_vec();
    for decl in decls {
        if let DeclKind::Namespace { path, body } = &decl.kind {
            let path = path
                .iter()
                .map(|name| authored_name(text, name))
                .collect::<Option<Vec<_>>>()?;
            if let Some(body) = body {
                let inside = [namespace.clone(), path].concat();
                collect_candidates(source, text, body, &inside, spelling, candidates)?;
            } else {
                namespace = path;
            }
        } else if let Some(name) = candidate_name(decl)
            && name.text == spelling
            && !namespace.is_empty()
            && authored_name(text, name).is_some()
        {
            candidates.push(Candidate {
                source,
                span: name.span,
                namespace: namespace.join("."),
            });
        }
    }
    Some(())
}

fn candidate_name(decl: &Decl) -> Option<&Name> {
    if !decl.has(Modifier::Public) {
        return None;
    }
    match &decl.kind {
        DeclKind::Type { name, header, .. } if header.generics.is_empty() => Some(name),
        DeclKind::Enum { name, generics, .. } if generics.is_empty() => Some(name),
        _ => None,
    }
}

fn authored_name<'a>(text: &'a str, name: &Name) -> Option<&'a str> {
    let written = text.get(name.span.start as usize..name.span.end as usize)?;
    (crate::rename_identifier(written).as_deref() == Some(name.text.as_str())).then_some(written)
}

fn shifted(span: Span, shift: u32) -> Span {
    Span {
        start: span.start + shift,
        end: span.end + shift,
    }
}

fn verified_target(
    tokens: &[SemanticToken],
    diagnostic: Span,
    target: &Candidate,
    spelling: &str,
) -> bool {
    tokens.iter().any(|token| {
        token.span == diagnostic
            && token.project_definition.as_ref().is_some_and(|definition| {
                definition.source == target.source
                    && definition.span == target.span
                    && definition.spelling == spelling
            })
    })
}

fn same_bindings(
    before: &[SemanticToken],
    after: &[SemanticToken],
    diagnostic: Span,
    shift: u32,
) -> bool {
    let mut after = after
        .iter()
        .filter(|token| token.span.start >= shift && token.span != shifted(diagnostic, shift));
    let agrees = before
        .iter()
        .filter(|token| token.span != diagnostic)
        .all(|old| {
            after.next().is_some_and(|new| {
                shifted(old.span, shift) == new.span
                    && old.kind == new.kind
                    && old.is_declaration == new.is_declaration
                    && old.definition.map(|span| shifted(span, shift)) == new.definition
                    && old.project_definition == new.project_definition
            })
        });
    agrees && after.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    const READER: &str = "namespace Storage; public class ImportProbe {}";

    fn propose(text: &str, siblings: &[&str]) -> Option<ImportFix> {
        let declarations: Vec<_> = siblings
            .iter()
            .map(|text| crate::declarations("other.ys", text, Env::default()))
            .collect();
        let others: Vec<_> = declarations.iter().map(Vec::as_slice).collect();
        let at = text.find("ImportProbe")?;
        missing_import(
            "probe.ys",
            text,
            Span::new(at, at + "ImportProbe".len()),
            Env {
                others: &others,
                ..Env::default()
            },
            siblings,
        )
    }

    #[test]
    fn imports_one_public_sibling_type_and_keeps_crlf() {
        let text = "// original\r\nvoid Use(ImportProbe value) { let x = move value; }";
        let fix = propose(text, &[READER]).unwrap_or_else(|| {
            let declarations = crate::declarations("other.ys", READER, Env::default());
            let others = [declarations.as_slice()];
            let env = Env {
                others: &others,
                ..Env::default()
            };
            let before = check_with_semantics("probe.ys", text, env);
            let changed = format!("using Storage;\r\n{text}");
            let after = check_with_semantics("probe.ys", &changed, env);
            panic!("before: {before:?}; after: {after:?}");
        });
        assert_eq!(fix.insertion, "using Storage;\r\n");
    }

    #[test]
    fn refuses_ambiguous_stale_or_non_type_diagnostics() {
        let text = "void Use(ImportProbe value) {}";
        assert!(
            propose(
                text,
                &[READER, "namespace Other; public class ImportProbe {}"]
            )
            .is_none()
        );
        assert!(propose("using Storage; void Use(ImportProbe value) {}", &[READER]).is_none());
        assert!(propose("void Use() { let x = ImportProbe; }", &[READER]).is_none());
        assert!(
            propose(
                "void Use(ImportProbe value) {}",
                &["namespace Other; class ImportProbe {}"]
            )
            .is_none()
        );
    }

    #[test]
    fn refuses_additional_errors_and_macro_dependent_sources() {
        assert!(propose("void Use(ImportProbe value, MissingOther x) {}", &[READER]).is_none());
        assert!(propose("void Use(ImportProbe value) { dbg!(1); }", &[READER]).is_none());
        assert!(propose("void Use(ImportProbe value) { let x = value; }", &[READER]).is_none());
    }
}
