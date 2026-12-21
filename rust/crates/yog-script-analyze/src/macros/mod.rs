//! Declarative macros (`ys.md` §3, Attributes and macros), expanded over
//! the tokens before anything reads the code: `macro Name { rules }` is
//! taken out, each `Name!(…)` replaced by what its first matching rule
//! writes, again and again until no call of a declared macro is left. The
//! built-in macros (`panic!`, …) stay for the parser.

pub mod builtin;
mod calls;
mod fragment;
mod generated;
mod includes;
mod intelligence;
mod matcher;
mod procs;
mod rules;
mod transcribe;
mod tree;

use std::collections::HashMap;

use yog_ids::script_problem;

use crate::source::token::{Punct, Tok, Token};
use crate::token::Span;
use crate::words::r#macro;
pub(crate) use intelligence::{Symbols, complete, macro_name_at};
use rules::Macro;
use tree::{Tree, closer, tree_at};
use yog_analysis::Report;

pub use includes::ModFiles;
pub use procs::ProcMacros;
pub(crate) use transcribe::HYGIENE_MARK;

/// How many expansions one source may make: a macro calling itself
/// forever stops here.
const MAX_EXPANSIONS: usize = 4096;

/// `tokens` (ending with `Eof`, cut from `text`, of source `source`) with
/// the source's macros expanded: its declared ones, the build's procedural
/// ones, then the files it includes.
pub(crate) fn expand(
    mut tokens: Vec<Token>,
    (text, source): (&str, &str),
    (procs, files): (Option<&dyn ProcMacros>, Option<&dyn ModFiles>),
    report: &mut Report<'_>,
    mut symbols: Option<&mut Symbols>,
) -> Vec<Token> {
    let eof = tokens.pop();
    let macros = take_macros(&mut tokens, report, symbols.as_deref_mut());
    if let Some(symbols) = symbols.as_deref_mut() {
        intelligence::collect_calls(&tokens, &macros, symbols);
        for declared in macros.values() {
            for rule in &declared.rules.rules {
                let mut body = Vec::new();
                tree::flatten(&rule.body, &mut body);
                intelligence::collect_calls(&body, &macros, symbols);
            }
        }
    }
    if !macros.is_empty() {
        tokens = expand_calls(tokens, &macros, report);
    }
    tokens = generated::expand(tokens, text, report);
    if let Some(procs) = procs {
        tokens = calls::expand(tokens, text, procs, report, symbols);
    }
    if let Some(files) = files {
        tokens = includes::expand(tokens, (source, files), report);
    }
    tokens.extend(eof);
    tokens
}

/// Takes every `macro Name { … }` out of `tokens`: the macros by name.
struct Declared {
    rules: Macro,
    name: Span,
    span: Span,
    documentation: Option<String>,
}

fn take_macros(
    tokens: &mut Vec<Token>,
    report: &mut Report<'_>,
    mut symbols: Option<&mut Symbols>,
) -> HashMap<String, Declared> {
    let mut macros = HashMap::new();
    let mut i = 0;
    while i < tokens.len() {
        let is_decl = matches!(&tokens[i].tok, Tok::Keyword(w) if **w == r#macro::WORD)
            && matches!(tokens.get(i + 1).map(|t| &t.tok), Some(Tok::Ident(_)))
            && tokens
                .get(i + 2)
                .is_some_and(|t| t.tok == Tok::Punct(Punct::LBrace));
        if !is_decl {
            i += 1;
            continue;
        }
        let Tok::Ident(name) = tokens[i + 1].tok.clone() else {
            continue;
        };
        let (body, end) = tree_at(tokens, i + 2);
        let mut start = i;
        while start > 0 && matches!(tokens[start - 1].tok, Tok::Doc(_)) {
            start -= 1;
        }
        if let Tree::Group { inner, .. } = &body {
            let documentation = if symbols.is_some() {
                let doc: Vec<_> = tokens[start..i]
                    .iter()
                    .filter_map(|t| match &t.tok {
                        Tok::Doc(text) => Some(text.clone()),
                        _ => None,
                    })
                    .collect();
                crate::semantic::markdown(&doc)
            } else {
                None
            };
            let declared = Declared {
                rules: rules::read(inner, tokens[i].span, report),
                name: tokens[i + 1].span,
                span: tokens[start].span.to(tokens[end - 1].span),
                documentation,
            };
            if let Some(symbols) = symbols.as_deref_mut() {
                intelligence::declared(symbols, &name, &declared);
            }
            macros.insert(name, declared);
        }
        tokens.drain(start..end);
        i = start;
    }
    macros
}

/// Each `Name!( … )` of a declared macro replaced by its expansion.
fn expand_calls(
    mut tokens: Vec<Token>,
    macros: &HashMap<String, Declared>,
    report: &mut Report<'_>,
) -> Vec<Token> {
    let mut made = 0;
    let mut i = 0;
    while i < tokens.len() {
        let Some(m) = call_at(&tokens, i, macros) else {
            i += 1;
            continue;
        };
        let at = tokens[i].span;
        let (args, end) = tree_at(&tokens, i + 2);
        let Tree::Group { inner, .. } = args else {
            break;
        };
        made += 1;
        if made > MAX_EXPANSIONS {
            report.error(
                script_problem::MACRO,
                at,
                "macros expand without end here (a macro calling itself?)",
            );
            break;
        }
        let Some(written) = expansion(&m.rules, &inner, at, made, report) else {
            i = end;
            continue;
        };
        tokens.splice(i..end, written);
    }
    tokens
}

/// The declared macro called at `i` (`Name!` then a bracket, no spaces).
fn call_at<'m>(
    tokens: &[Token],
    i: usize,
    macros: &'m HashMap<String, Declared>,
) -> Option<&'m Declared> {
    let Tok::Ident(name) = &tokens[i].tok else {
        return None;
    };
    let bang = tokens.get(i + 1)?;
    let open = tokens.get(i + 2)?;
    // Transcribed rule-body tokens share the invocation span, so byte
    // adjacency is meaningful only on authored tokens.
    let adjacent = bang.span.start == tokens[i].span.end && open.span.start == bang.span.end;
    let transcribed = tokens[i].span == bang.span && bang.span == open.span;
    let joined = bang.tok == Tok::Punct(Punct::Bang)
        && (adjacent || transcribed)
        && closer(&open.tok).is_some();
    if joined { macros.get(name) } else { None }
}

/// What macro `m` writes for a call with `args`, by its first rule that
/// matches them.
fn expansion(
    m: &Macro,
    args: &[Tree],
    at: crate::source::token::Span,
    n: usize,
    report: &mut Report<'_>,
) -> Option<Vec<Token>> {
    for rule in &m.rules {
        if let Some(b) = matcher::matched(&rule.matcher, args, report) {
            let mut w = transcribe::Writer::new(at, report);
            w.write(&rule.body, &b);
            return Some(w.finish(n));
        }
    }
    report.error(
        script_problem::MACRO,
        at,
        "no rule of this macro matches these arguments",
    );
    None
}
