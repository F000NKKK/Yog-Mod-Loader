//! Scope completion for an unsaved Yog Script expression.

use std::collections::HashSet;

use crate::{Env, SemanticKind, lexer, token::Span};

pub(crate) const PROBE_NAME: &str = "yogEditorCompletionProbe";
pub(crate) struct Probe {
    pub(crate) span: Span,
    pub(crate) prefix: String,
    pub(crate) verbatim: bool,
    pub(crate) locals: HashSet<usize>,
    pub(crate) result: Option<Vec<CompletionName>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionName {
    pub spelling: String,
    pub kind: SemanticKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    /// UTF-8 byte range of the whole name being edited.
    pub range: Span,
    pub names: Vec<CompletionName>,
}

/// Completes parameters, local bindings and local functions at a written
/// expression. Member completion needs type information and is intentionally
/// not guessed here. The temporary probe never reaches the type checker.
#[must_use]
pub fn complete_locals(path: &str, source: &str, offset: usize) -> Option<Completion> {
    let before = source.get(..offset)?;
    let after = source.get(offset..)?;
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| lexer::is_ident_char(*c))
        .last()
        .map_or(offset, |(at, _)| at);
    let len: usize = after
        .chars()
        .take_while(|&c| lexer::is_ident_char(c))
        .map(char::len_utf8)
        .sum();
    let end = offset + len;
    let word = &source[start..end];
    if word
        .chars()
        .next()
        .is_some_and(|c| !lexer::is_ident_start(c))
    {
        return None;
    }
    let verbatim = source[..start].ends_with('@');
    let from = start - usize::from(verbatim);
    let mut text = String::new();
    text.push_str(&source[..from]);
    text.push_str(PROBE_NAME);
    let probe_end = text.len();
    let tail = &source[end..];
    if tail.trim_start().starts_with('}') || tail.trim_start().is_empty() {
        text.push(';');
    }
    text.push_str(tail);
    u32::try_from(text.len()).ok()?;

    let mut report = yog_analysis::Report::new(path, &text);
    let file = crate::read(
        path,
        &text,
        (crate::versions::newest(), Env::default()),
        &mut report,
    );
    let names = crate::resolve::complete(
        &file,
        &mut report,
        Probe {
            span: Span::new(from, probe_end),
            prefix: source[start..offset].to_owned(),
            verbatim,
            locals: HashSet::new(),
            result: None,
        },
    )?;
    Some(Completion {
        range: Span::new(from, end),
        names,
    })
}
