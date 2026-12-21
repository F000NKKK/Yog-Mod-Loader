//! Symbols from the compiler's macro tables and authored tokens, before
//! expansion erases their ranges. No name guessed from arbitrary source text.

use std::collections::HashMap;

use super::{Declared, builtin, call_at};
use crate::{
    SemanticKind, SemanticToken,
    token::{Punct, Span, Tok, Token},
};

pub(crate) type Symbols = Vec<MacroSymbol>;

#[derive(Debug)]
pub(crate) struct MacroSymbol {
    pub(crate) spelling: String,
    pub(crate) token: SemanticToken,
    pub(crate) declaration_span: Option<Span>,
}

fn add(
    symbols: &mut Symbols,
    spelling: &str,
    span: Span,
    declaration: bool,
    definition: Option<Span>,
    documentation: Option<String>,
    signature: Option<String>,
    declaration_span: Option<Span>,
) {
    symbols.push(MacroSymbol {
        spelling: spelling.to_owned(),
        token: SemanticToken {
            span,
            kind: SemanticKind::Macro,
            is_declaration: declaration,
            definition,
            project_definition: None,
            documentation,
            signature,
        },
        declaration_span,
    });
}

pub(super) fn declared(symbols: &mut Symbols, name: &str, declared: &Declared) {
    add(
        symbols,
        name,
        declared.name,
        true,
        None,
        declared.documentation.clone(),
        Some(format!("macro {name}")),
        Some(declared.span),
    );
}

pub(super) fn procedural(symbols: &mut Symbols, name: &str, span: Span) {
    add(
        symbols,
        name,
        span,
        false,
        None,
        None,
        Some(format!("{name}!")),
        None,
    );
}

pub(super) fn collect_calls(
    tokens: &[Token],
    macros: &HashMap<String, Declared>,
    symbols: &mut Symbols,
) {
    for (i, token) in tokens.iter().enumerate() {
        let Tok::Ident(name) = &token.tok else {
            continue;
        };
        // A metavariable name in a rule is not a statically resolved call.
        if i > 0 && tokens[i - 1].tok == Tok::Punct(Punct::Dollar) {
            continue;
        }
        if let Some(declared) = call_at(tokens, i, macros) {
            add(
                symbols,
                name,
                token.span,
                false,
                Some(declared.name),
                declared.documentation.clone(),
                Some(format!("macro {name}")),
                None,
            );
        } else if let Some(built) = builtin::named(name)
            && let (Some(bang), Some(open)) = (tokens.get(i + 1), tokens.get(i + 2))
            && bang.tok == Tok::Punct(Punct::Bang)
            && open.tok == Tok::Punct(Punct::LParen)
            && token.span.end == bang.span.start
            && bang.span.end == open.span.start
        {
            add(
                symbols,
                name,
                token.span,
                false,
                None,
                Some(built.doc.to_owned()),
                Some(format!("{name}!")),
                None,
            );
        }
    }
}

/// A real token at the caret followed immediately by the macro delimiters.
pub(crate) fn macro_name_at(tokens: &[Token], span: Span) -> bool {
    tokens.windows(3).any(|window| {
        let [name, bang, open] = window else {
            return false;
        };
        name.span == span
            && matches!(name.tok, Tok::Ident(_))
            && bang.tok == Tok::Punct(Punct::Bang)
            && name.span.end == bang.span.start
            && bang.span.end == open.span.start
            && super::tree::closer(&open.tok).is_some()
    })
}

pub(crate) fn complete(
    tokens: &mut Vec<Token>,
    prefix: &str,
    verbatim: bool,
    existing: bool,
    report: &mut yog_analysis::Report<'_>,
) -> Vec<crate::CompletionName> {
    let mut symbols = Vec::new();
    let declared = super::take_macros(tokens, report, Some(&mut symbols));
    let candidate = |name: &str, documentation: Option<String>, detail: String| {
        if !name.starts_with(prefix) {
            return None;
        }
        let spelling = format!(
            "{}{}{}",
            if verbatim || crate::spelling::is_keyword(name) {
                "@"
            } else {
                ""
            },
            name,
            if existing { "" } else { "!" }
        );
        let mut item = crate::CompletionName::new(spelling, SemanticKind::Macro);
        item.detail = Some(detail);
        item.documentation = documentation;
        Some(item)
    };
    let mut result: Vec<_> = declared
        .iter()
        .filter_map(|(name, decl)| {
            candidate(name, decl.documentation.clone(), format!("macro {name}"))
        })
        .collect();
    result.extend(
        builtin::ALL
            .iter()
            .filter(|built| !declared.contains_key(built.name))
            .filter_map(|built| {
                candidate(
                    built.name,
                    Some(built.doc.to_owned()),
                    format!("{}!", built.name),
                )
            }),
    );
    result
}
