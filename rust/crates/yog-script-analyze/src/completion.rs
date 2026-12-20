//! Scope and receiver completion for an unsaved Yog Script expression.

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

struct Site {
    range: Span,
    prefix: String,
    verbatim: bool,
    member: bool,
}

impl Site {
    fn at(source: &str, offset: usize) -> Option<Self> {
        u32::try_from(source.len()).ok()?;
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
        Some(Self {
            range: Span::new(from, end),
            prefix: source[start..offset].to_owned(),
            verbatim,
            member: source[..from].trim_end().ends_with('.'),
        })
    }

    fn edit(&self, source: &str) -> Option<(String, Span)> {
        let start = self.range.start as usize;
        let end = self.range.end as usize;
        let mut text = String::new();
        text.push_str(&source[..start]);
        text.push_str(PROBE_NAME);
        let probe_end = text.len();
        let tail = &source[end..];
        if tail.trim_start().starts_with('}') || tail.trim_start().is_empty() {
            text.push(';');
        }
        text.push_str(tail);
        u32::try_from(text.len()).ok()?;
        Some((text, Span::new(start, probe_end)))
    }
}

/// A cheap route check; the actual completion still requires a parsed member.
#[must_use]
pub fn is_member_completion(source: &str, offset: usize) -> bool {
    Site::at(source, offset).is_some_and(|site| site.member)
}

/// Completes parameters, local bindings and local functions.
#[must_use]
pub fn complete_locals(path: &str, source: &str, offset: usize) -> Option<Completion> {
    let site = Site::at(source, offset)?;
    if site.member {
        return None;
    }
    let (text, span) = site.edit(source)?;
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
            span,
            prefix: site.prefix,
            verbatim: site.verbatim,
            locals: HashSet::new(),
            result: None,
        },
    )?;
    Some(Completion {
        range: site.range,
        names,
    })
}

pub(crate) struct MemberProbe {
    pub(crate) span: Span,
    pub(crate) result: Option<Vec<CompletionName>>,
}

/// Completes members of the receiver resolved by the type checker, including
/// declared types from other sources in the same project.
#[must_use]
pub fn complete_members_in(
    path: &str,
    source: &str,
    offset: usize,
    env: Env<'_>,
) -> Option<Completion> {
    let site = Site::at(source, offset)?;
    if !site.member {
        return None;
    }
    let (text, span) = site.edit(source)?;
    let mut report = yog_analysis::Report::new(path, &text);
    let file = crate::read(path, &text, (crate::versions::newest(), env), &mut report);
    let mut names = crate::typeck::complete_members(&file, env, &mut report, span)?;
    names.retain(|name| name.spelling.starts_with(&site.prefix));
    for name in &mut names {
        if site.verbatim || crate::spelling::is_keyword(&name.spelling) {
            name.spelling.insert(0, '@');
        }
    }
    names.sort_unstable_by(|a, b| a.spelling.cmp(&b.spelling));
    names.truncate(128);
    Some(Completion {
        range: site.range,
        names,
    })
}
