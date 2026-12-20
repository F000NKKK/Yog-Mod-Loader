//! Parameter information about a source call, independent of editor protocol.

use crate::parser::{CallSite, Parser};
use crate::token::{Punct, Span, Tok, Token};
use crate::{Env, ast, source_tokens, typeck, versions};

/// One callable overload and the parameter the cursor is editing.
#[derive(Debug, PartialEq, Eq)]
pub struct CallSignature {
    pub label: String,
    /// Byte ranges in `label`, one per parameter.
    pub parameters: Vec<Span>,
    pub active_parameter: Option<usize>,
}

/// The overloads at the cursor, selected by the known argument prefix.
#[derive(Debug, PartialEq, Eq)]
pub struct SignatureHelp {
    pub signatures: Vec<CallSignature>,
    pub active_signature: usize,
}

pub(crate) struct Probe {
    pub site: CallSite,
    pub result: Option<SignatureHelp>,
}

/// Resolves the innermost call containing the original UTF-8 byte `cursor`.
/// The parser counts only that call's own separators. A missing closing
/// paren at a statement boundary is recovered for this query only.
#[must_use]
pub fn signature_help(name: &str, src: &str, cursor: usize, env: Env<'_>) -> Option<SignatureHelp> {
    if !src.is_char_boundary(cursor) || crate::is_nanites(name) {
        return None;
    }
    let cursor = u32::try_from(cursor).ok()?;
    let mut report = yog_analysis::Report::new(name, src);
    let mc = env
        .game
        .map_or(versions::newest(), |index| index.mc.as_str());
    let mut tokens = source_tokens(name, src, (mc, env), &mut report);
    let (file, site) = Parser::new(&tokens, &mut report, false).file_at_call(cursor);
    let (file, site) = match site {
        Some(site) => (file, site),
        None => recover(&mut tokens, cursor, &mut report)?,
    };
    typeck::signature_help(&file, env, &mut report, site)
}

fn recover(
    tokens: &mut Vec<Token>,
    cursor: u32,
    report: &mut yog_analysis::Report<'_>,
) -> Option<(ast::File, CallSite)> {
    let next = tokens
        .iter()
        .position(|token| token.span.end > cursor || token.tok == Tok::Eof)?;
    if !matches!(
        tokens[next].tok,
        Tok::Eof | Tok::Punct(Punct::Semi | Punct::RBrace)
    ) || tokens[next].span.start < cursor
    {
        return None;
    }
    tokens.insert(
        next,
        Token {
            tok: Tok::Punct(Punct::RParen),
            span: Span {
                start: cursor,
                end: cursor,
            },
        },
    );
    let (file, site) = Parser::new(tokens, report, false).file_at_call(cursor);
    Some((file, site?))
}
