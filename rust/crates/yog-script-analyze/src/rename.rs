//! Scope-preserving refactoring of authored lexical bindings.

use std::fmt;

use crate::resolve::Symbols;
use crate::token::{Span, StrPart, Tok, Token};
use crate::{Env, check_source};

/// A rename refusal; no partial change is returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameError {
    Unsupported,
    InvalidName,
    ChangesResolution,
}

impl fmt::Display for RenameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unsupported => "This symbol cannot safely be renamed.",
            Self::InvalidName => "The new name must be a valid Yog Script identifier or explicit lifetime for the selected symbol.",
            Self::ChangesResolution => "The new name changes the resolution of existing symbols.",
        })
    }
}

struct Prepared {
    id: usize,
    hit: Span,
    spans: Vec<Span>,
    symbols: Symbols,
    method_targets: Option<crate::semantic::SymbolDefinitions>,
}

/// Exact identifier at the caret, when supported by the lexical refactoring.
/// This deliberately excludes callable parameters (named arguments may live
/// in other files), members and expansion-only declarations.
#[must_use]
pub fn prepare_local_rename(name: &str, source: &str, offset: usize, env: Env<'_>) -> Option<Span> {
    prepare(name, source, offset, env)
        .map(|plan| plan.hit)
        .or_else(|| prepare_macro(name, source, offset, env).map(|plan| plan.hit))
}

/// The complete set of byte ranges to replace with `new_name`.
///
/// # Errors
/// Invalid identifiers, unsafe/unresolved targets or a change in the binding
/// graph are refused. The source is not modified.
pub fn rename_local(
    name: &str,
    source: &str,
    offset: usize,
    new_name: &str,
    env: Env<'_>,
) -> Result<Vec<Span>, RenameError> {
    let Some(plan) = prepare(name, source, offset, env) else {
        let canonical = rename_identifier(new_name).ok_or(RenameError::InvalidName)?;
        return rename_macro(name, source, offset, new_name, &canonical, env);
    };
    let canonical = if plan.symbols.defs[plan.id].kind == crate::resolve::DefKind::Lifetime {
        rename_lifetime(new_name)
    } else {
        rename_identifier(new_name)
    }
    .ok_or(RenameError::InvalidName)?;
    let mut rewritten = source.to_owned();
    for span in plan.spans.iter().rev() {
        rewritten.replace_range(span.start as usize..span.end as usize, new_name);
    }
    let changed = check_source(name, &rewritten, env, true);
    if changed.problems.iter().any(yog_data::Diagnostic::is_error)
        || !same_resolution(&plan, &changed.symbols, &canonical, new_name.len())
        || !same_method_targets(&plan, &changed, &canonical, new_name.len())
    {
        return Err(RenameError::ChangesResolution);
    }
    Ok(plan.spans)
}

struct MacroRename {
    hit: Span,
    spelling: String,
    spans: Vec<Span>,
}

fn prepare_macro(name: &str, source: &str, offset: usize, env: Env<'_>) -> Option<MacroRename> {
    if crate::is_nanites(name) || env.macros.is_some() || !source.is_char_boundary(offset) {
        return None;
    }
    let checked = check_source(name, source, env, true);
    if checked.problems.iter().any(yog_data::Diagnostic::is_error) {
        return None;
    }
    let symbols = checked.macro_symbols;
    let hit = symbols
        .iter()
        .find(|symbol| {
            let span = symbol.token.span;
            (span.start as usize..span.end as usize).contains(&offset)
        })
        .or_else(|| {
            symbols
                .iter()
                .find(|symbol| symbol.token.span.end as usize == offset)
        })?;
    let target = if hit.token.is_declaration {
        hit.token.span
    } else {
        hit.token.definition?
    };
    let spelling = hit.spelling.clone();
    if symbols
        .iter()
        .filter(|symbol| symbol.token.is_declaration && symbol.spelling == spelling)
        .count()
        != 1
    {
        return None;
    }
    let mut spans: Vec<_> = symbols
        .iter()
        .filter(|symbol| {
            symbol.spelling == spelling
                && (symbol.token.span == target || symbol.token.definition == Some(target))
        })
        .map(|symbol| symbol.token.span)
        .collect();
    spans.sort_by_key(|span| (span.start, span.end));
    spans.dedup();
    let mut authored = authored_identifier_spans(name, source, &spelling);
    authored.sort_by_key(|span| (span.start, span.end));
    authored.dedup();
    if spans != authored || !spans.contains(&hit.token.span) || !spans.contains(&target) {
        return None;
    }
    Some(MacroRename {
        hit: hit.token.span,
        spelling,
        spans,
    })
}

fn rename_macro(
    name: &str,
    source: &str,
    offset: usize,
    new_name: &str,
    canonical: &str,
    env: Env<'_>,
) -> Result<Vec<Span>, RenameError> {
    let plan = prepare_macro(name, source, offset, env).ok_or(RenameError::Unsupported)?;
    if canonical != plan.spelling
        && (crate::macros::builtin::named(canonical).is_some()
            || !authored_identifier_spans(name, source, canonical).is_empty())
    {
        return Err(RenameError::ChangesResolution);
    }
    let mut rewritten = source.to_owned();
    for span in plan.spans.iter().rev() {
        rewritten.replace_range(span.start as usize..span.end as usize, new_name);
    }
    let checked = check_source(name, &rewritten, env, true);
    let before = expanded_shape(name, source, env).ok_or(RenameError::ChangesResolution)?;
    if checked.problems.iter().any(yog_data::Diagnostic::is_error)
        || Some(before) != expanded_shape(name, &rewritten, env)
    {
        return Err(RenameError::ChangesResolution);
    }
    Ok(plan.spans)
}

/// Compare the compiler's actual expansion, excluding source coordinates.
/// Hygiene names, literals, token order and nested interpolations remain.
fn expanded_shape(name: &str, source: &str, env: Env<'_>) -> Option<Vec<Token>> {
    let mut report = yog_analysis::Report::new(name, source);
    let mut tokens =
        crate::source_tokens(name, source, (crate::versions::newest(), env), &mut report);
    if report.out.iter().any(yog_data::Diagnostic::is_error) {
        return None;
    }
    erase_spans(&mut tokens);
    Some(tokens)
}

fn erase_spans(tokens: &mut [Token]) {
    for token in tokens {
        token.span = Span::new(0, 0);
        if let Tok::Str(parts) = &mut token.tok {
            for part in parts {
                if let StrPart::Expr { tokens, .. } = part {
                    erase_spans(tokens);
                }
            }
        }
    }
}

/// The canonical spelling of one complete, non-discard identifier.
#[must_use]
pub fn rename_identifier(text: &str) -> Option<String> {
    let mut report = yog_analysis::Report::new("rename.ys", text);
    let tokens = crate::lexer::lex(text, &mut report);
    let [
        Token {
            tok: Tok::Ident(name),
            span,
        },
        Token { tok: Tok::Eof, .. },
    ] = tokens.as_slice()
    else {
        return None;
    };
    (span.start == 0
        && span.end as usize == text.len()
        && name != "_"
        && !report.out.iter().any(yog_data::Diagnostic::is_error))
    .then(|| name.clone())
}

/// A complete lifetime token, including its apostrophe. Reserved lifetimes
/// and character literals cannot be rename destinations.
fn rename_lifetime(text: &str) -> Option<String> {
    let mut report = yog_analysis::Report::new("rename.ys", text);
    let tokens = crate::lexer::lex(text, &mut report);
    let [
        Token {
            tok: Tok::Lifetime(name),
            span,
        },
        Token { tok: Tok::Eof, .. },
    ] = tokens.as_slice()
    else {
        return None;
    };
    (span.start == 0
        && span.end as usize == text.len()
        && !matches!(name.as_str(), "static" | "_")
        && !report.out.iter().any(yog_data::Diagnostic::is_error))
    .then(|| format!("'{name}"))
}

fn prepare(name: &str, source: &str, offset: usize, env: Env<'_>) -> Option<Prepared> {
    // Nanite bindings can denote JVM patch operands; only script locals are
    // supported until those identities have a cross-target contract.
    if crate::is_nanites(name) || !source.is_char_boundary(offset) {
        return None;
    }
    let checked = check_source(name, source, env, true);
    if checked.problems.iter().any(yog_data::Diagnostic::is_error) {
        return None;
    }
    let symbols = checked.symbols;
    let (hit, id) = target(&symbols, offset)?;
    let def = symbols.defs.get(id)?;
    let local_function = symbols.local_functions.contains(&id);
    if !local_function
        && !symbols.local_bindings.contains(&id)
        && !matches!(
            def.kind,
            crate::resolve::DefKind::TypeParameter
                | crate::resolve::DefKind::Lifetime
                | crate::resolve::DefKind::Label
        )
    {
        return None;
    }
    if def.kind == crate::resolve::DefKind::Lifetime && rename_lifetime(&def.name).is_none() {
        return None;
    }
    let mut spans = vec![def.span];
    spans.extend(
        symbols
            .refs
            .iter()
            .filter(|(_, other)| *other == id)
            .map(|(span, _)| *span),
    );
    spans.sort_by_key(|span| (span.start, span.end));
    spans.dedup();
    if spans.windows(2).any(|pair| pair[0].end > pair[1].start)
        || overlaps_other(&symbols, id, &spans)
        || !authored_rename_spans(name, source, &def.name, &spans)
    {
        return None;
    }
    let method_targets = if local_function {
        // The resolver and code generators do not yet disambiguate overloads
        // of a local function consistently. Never offer an ambiguous edit.
        if symbols
            .local_functions
            .iter()
            .filter(|&&other| symbols.defs[other].name == def.name)
            .count()
            != 1
            || !local_method_targets(checked.types.symbol_definitions(), def.span, &spans)
        {
            return None;
        }
        Some(checked.types.symbol_definitions().to_vec())
    } else {
        None
    };
    Some(Prepared {
        id,
        hit,
        spans,
        symbols,
        method_targets,
    })
}

fn target(symbols: &Symbols, offset: usize) -> Option<(Span, usize)> {
    let names = symbols
        .defs
        .iter()
        .enumerate()
        .map(|(id, def)| (def.span, id))
        .chain(symbols.refs.iter().copied());
    names
        .clone()
        .find(|(span, _)| (span.start as usize..span.end as usize).contains(&offset))
        .or_else(|| names.clone().find(|(span, _)| span.end as usize == offset))
}

fn overlaps_other(symbols: &Symbols, id: usize, spans: &[Span]) -> bool {
    symbols
        .defs
        .iter()
        .enumerate()
        .map(|(other, def)| (def.span, other))
        .chain(symbols.refs.iter().copied())
        .any(|(span, other)| other != id && spans.contains(&span))
}

/// Ensure every proposed edit names an exact authored identifier token.
#[must_use]
pub fn authored_rename_spans(name: &str, source: &str, spelling: &str, spans: &[Span]) -> bool {
    let mut report = yog_analysis::Report::new(name, source);
    let tokens = crate::lexer::lex(source, &mut report);
    spans
        .iter()
        .all(|span| real_identifier(&tokens, *span, spelling))
}

/// Every exact authored identifier with this canonical spelling, including
/// interpolation expressions but excluding comments and string text.
#[must_use]
pub fn authored_identifier_spans(name: &str, source: &str, spelling: &str) -> Vec<Span> {
    let mut report = yog_analysis::Report::new(name, source);
    let mut spans = Vec::new();
    collect_identifiers(
        &crate::lexer::lex(source, &mut report),
        spelling,
        &mut spans,
    );
    spans
}

fn collect_identifiers(tokens: &[Token], spelling: &str, spans: &mut Vec<Span>) {
    for token in tokens {
        match &token.tok {
            Tok::Ident(name) if name == spelling => spans.push(token.span),
            Tok::Str(parts) => {
                for part in parts {
                    if let StrPart::Expr { tokens, .. } = part {
                        collect_identifiers(tokens, spelling, spans);
                    }
                }
            }
            _ => {}
        }
    }
}

fn real_identifier(tokens: &[Token], span: Span, spelling: &str) -> bool {
    tokens.iter().any(|token| match &token.tok {
        Tok::Ident(name) => token.span == span && name == spelling,
        Tok::Lifetime(name) => token.span == span && spelling.strip_prefix('\'') == Some(name),
        Tok::Str(parts) => parts.iter().any(|part| match part {
            StrPart::Expr { tokens, .. } => real_identifier(tokens, span, spelling),
            StrPart::Text(_) => false,
        }),
        _ => false,
    })
}

fn same_resolution(plan: &Prepared, changed: &Symbols, name: &str, width: usize) -> bool {
    let previous = &plan.symbols;
    previous.defs.len() == changed.defs.len()
        && previous.refs.len() == changed.refs.len()
        && previous.local_bindings == changed.local_bindings
        && previous.local_functions == changed.local_functions
        && previous
            .defs
            .iter()
            .zip(&changed.defs)
            .enumerate()
            .all(|(id, (old, new))| {
                old.kind == new.kind
                    && new.name == if id == plan.id { name } else { &old.name }
                    && remap_rename_span(old.span, &plan.spans, width) == Some(new.span)
            })
        && previous
            .refs
            .iter()
            .zip(&changed.refs)
            .all(|((old, a), (new, b))| {
                a == b && remap_rename_span(*old, &plan.spans, width) == Some(*new)
            })
}

/// Every proposed local-function occurrence must also be selected by the
/// type checker, including recursion and method-group conversions.
fn local_method_targets(
    definitions: &[crate::semantic::SymbolDefinition],
    declaration: Span,
    spans: &[Span],
) -> bool {
    use crate::semantic::{SemanticKind, SymbolSource};
    let targets: Vec<_> = definitions
        .iter()
        .filter(|(_, target, _, origin, kind)| {
            *target == declaration
                && *origin == SymbolSource::Current
                && *kind == SemanticKind::Method
        })
        .map(|(at, ..)| *at)
        .collect();
    spans
        .iter()
        .all(|span| *span == declaration || targets.contains(span))
        && targets.iter().all(|span| spans.contains(span))
        && definitions.iter().all(|(at, target, _, origin, kind)| {
            !spans.contains(at)
                || (*target == declaration
                    && *origin == SymbolSource::Current
                    && *kind == SemanticKind::Method)
        })
}

fn same_method_targets(
    plan: &Prepared,
    changed: &crate::Checked,
    name: &str,
    width: usize,
) -> bool {
    use crate::semantic::SymbolSource;
    let Some(previous) = &plan.method_targets else {
        return true;
    };
    let declaration = plan.symbols.defs[plan.id].span;
    if changed
        .symbols
        .local_functions
        .iter()
        .filter(|&&id| changed.symbols.defs[id].name == name)
        .count()
        != 1
    {
        return false;
    }
    let next = changed.types.symbol_definitions();
    previous.len() == next.len()
        && previous.iter().zip(next).all(|(old, new)| {
            let (at, target, spelling, origin, kind) = old;
            let expected_target = if *origin == SymbolSource::Current {
                remap_rename_span(*target, &plan.spans, width)
            } else {
                Some(*target)
            };
            let expected_spelling = if *origin == SymbolSource::Current && *target == declaration {
                name
            } else {
                spelling
            };
            remap_rename_span(*at, &plan.spans, width) == Some(new.0)
                && expected_target == Some(new.1)
                && expected_spelling == new.2
                && *origin == new.3
                && *kind == new.4
        })
}

/// Map both boundaries across sorted, nonoverlapping edits. A position strictly within a
/// replacement has no unambiguous counterpart.
#[must_use]
pub fn remap_rename_span(span: Span, edits: &[Span], width: usize) -> Option<Span> {
    let map = |position: u32| {
        let mut mapped = position as usize;
        for edit in edits {
            if position <= edit.start {
                break;
            }
            if position < edit.end {
                return None;
            }
            mapped = mapped
                .checked_sub((edit.end - edit.start) as usize)?
                .checked_add(width)?;
        }
        u32::try_from(mapped).ok()
    };
    Some(Span {
        start: map(span.start)?,
        end: map(span.end)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rename(source: &str, old: &str, new: &str) -> Result<String, RenameError> {
        let spans = rename_local(
            "demo.ys",
            source,
            source.find(old).unwrap(),
            new,
            Env::default(),
        )?;
        let mut result = source.to_owned();
        for span in spans.iter().rev() {
            result.replace_range(span.start as usize..span.end as usize, new);
        }
        Ok(result)
    }

    #[test]
    fn exact_binding_ignores_other_scopes_and_non_code() {
        let text = concat!(
            "i32 One(i32 value) { let mut count = value; count = count + 1; return count; }\n",
            "/// count\ni32 Two() { let count = 5; return count; }\n",
        );
        let expected = text.replacen(
            "let mut count = value; count = count + 1; return count;",
            "let mut tally = value; tally = tally + 1; return tally;",
            1,
        );
        assert_eq!(rename(text, "count", "tally"), Ok(expected));
        let offset = text.find("return count").unwrap() + "return ".len();
        let hit = prepare_local_rename("demo.ys", text, offset, Env::default()).unwrap();
        assert_eq!(&text[hit.start as usize..hit.end as usize], "count");
    }

    #[test]
    fn type_parameter_rename_does_not_change_a_nested_value_binding() {
        let source = "public class Box<T> { public T Read(T value) { let T = 1; T result = value; return result; } }";
        let expected = "public class Box<TItem> { public TItem Read(TItem value) { let T = 1; TItem result = value; return result; } }";
        assert_eq!(rename(source, "T>", "TItem"), Ok(expected.into()));
    }

    #[test]
    fn lifetime_rename_rejects_an_existing_lifetime() {
        let source = "public static class Borrows { public static in 'a i32 First<'a,'b>(in 'a List<i32> items, in 'b List<i32> other) => items[0]; }";
        assert_eq!(
            rename(source, "'a i32", "'b"),
            Err(RenameError::ChangesResolution)
        );
        assert_eq!(
            rename(source, "'a i32", "'data"),
            Ok(source.replace("'a", "'data"))
        );
    }

    #[test]
    fn local_function_rename_refuses_unclear_overloads_and_capture() {
        let source = "i32 Run() { i32 Add(i32 n) => n; i32 Other(i32 n) => n + 1; return Add(1) + Other(2); }";
        assert_eq!(
            rename(source, "Add", "Other"),
            Err(RenameError::ChangesResolution)
        );
        assert_eq!(
            rename(source, "Add", "Increase"),
            Ok(source.replace("Add", "Increase"))
        );
        let overloaded =
            "i32 Run() { i32 Add(i32 n) => n; i32 Add(string s) => 2; return Add(1); }";
        assert_eq!(
            rename(overloaded, "Add", "Increase"),
            Err(RenameError::Unsupported)
        );
    }

    #[test]
    fn label_rename_rejects_enclosing_collision() {
        let source = "void First() { finish: { goto target; target: return; } }";
        assert_eq!(
            rename(source, "target", "finish"),
            Err(RenameError::ChangesResolution)
        );
        assert_eq!(
            rename(source, "target", "done"),
            Ok(source.replace("target", "done"))
        );
    }

    #[test]
    fn capture_is_rejected_but_disjoint_names_are_allowed() {
        let text = "i32 One() { let left = 1; let right = 2; return left + right; }";
        assert_eq!(
            rename(text, "left", "right"),
            Err(RenameError::ChangesResolution)
        );
        let text =
            "i32 One() { let left = 1; return left; }\ni32 Two() { let right = 2; return right; }";
        assert_eq!(
            rename(text, "left", "right"),
            Ok(text.replace("left", "right"))
        );
    }

    #[test]
    fn shadowed_bindings_keep_their_own_references() {
        let text =
            "i32 One() { let value = 1; { let value = 2; let other = value; } return value; }";
        let expected =
            "i32 One() { let outer = 1; { let value = 2; let other = value; } return outer; }";
        assert_eq!(rename(text, "value", "outer"), Ok(expected.into()));
    }

    #[test]
    fn new_binding_cannot_capture_an_existing_outer_use() {
        let text =
            "i32 One() { let value = 1; { let inner = 2; let other = value; } return value; }";
        assert_eq!(
            rename(text, "inner", "value"),
            Err(RenameError::ChangesResolution)
        );
    }

    #[test]
    fn interpolation_changes_the_expression_but_not_literal_text() {
        let text = r#"string One() { let value = 3; return "value: {value}"; }"#;
        let expected = r#"string One() { let amount = 3; return "value: {amount}"; }"#;
        assert_eq!(rename(text, "value", "amount"), Ok(expected.into()));
    }

    #[test]
    fn two_hundred_references_are_nonoverlapping_and_complete() {
        let mut text = String::from("i32 One() { let mut value = 0; ");
        text.push_str(&"value += 1; ".repeat(200));
        text.push_str("return 0; }");
        let spans = rename_local(
            "demo.ys",
            &text,
            text.find("value").unwrap(),
            "сумма",
            Env::default(),
        )
        .unwrap();
        assert_eq!(spans.len(), 201);
        assert!(spans.windows(2).all(|pair| pair[0].end <= pair[1].start));
        assert_eq!(
            rename(&text, "value", "сумма"),
            Ok(text.replace("value", "сумма"))
        );
    }

    #[test]
    fn invalid_names_and_nonlocal_declarations_are_refused() {
        let text = "i32 One(i32 value) { let local = value; return local; }";
        for invalid in ["", "two words", "return", "_", "123", "a;"] {
            assert_eq!(
                rename(text, "local", invalid),
                Err(RenameError::InvalidName),
                "{invalid}"
            );
        }
        assert_eq!(
            rename(text, "value", "argument"),
            Err(RenameError::Unsupported)
        );
        assert_eq!(rename(text, "One", "Other"), Err(RenameError::Unsupported));
        assert_eq!(
            rename(text, "local", "@return"),
            Ok(text.replace("local", "@return"))
        );
        assert_eq!(
            rename(text, "local", "данные"),
            Ok(text.replace("local", "данные"))
        );
    }

    #[test]
    fn macro_argument_repeated_in_expansion_is_edited_once() {
        let text = "macro Twice { ($x:expr) => { $x + $x }; }\ni32 One() { let value = 3; return Twice!(value); }";
        assert_eq!(
            rename(text, "value", "amount"),
            Ok(text.replace("value", "amount"))
        );
    }
}
