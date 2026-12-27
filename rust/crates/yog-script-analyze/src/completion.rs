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
    pub(crate) labels_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionName {
    pub spelling: String,
    pub kind: SemanticKind,
    /// Parsed documentation for this candidate; overloads have separate candidates.
    pub documentation: Option<String>,
    /// The method's source and exact declaration spans.
    pub declaration: Option<CompletionDeclaration>,
    /// Exact declaration text when its source is available.
    pub detail: Option<String>,
    /// Text after the exact declaration name (generics and parameters).
    pub label_suffix: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompletionDeclaration {
    /// None denotes the current source, not a built-in member.
    pub source: Option<usize>,
    pub header: Span,
    pub name: Span,
}

impl CompletionName {
    pub(crate) fn new(spelling: String, kind: SemanticKind) -> Self {
        Self {
            spelling,
            kind,
            documentation: None,
            declaration: None,
            detail: None,
            label_suffix: None,
        }
    }

    /// Restore current-file declaration offsets after the editor probe.
    fn restore_declaration(&mut self, source: &str, replaced: Span, delta: i64) -> Option<()> {
        if let Some(decl) = self.declaration.filter(|decl| decl.source.is_none()) {
            let probe_end = u32::try_from(i64::from(replaced.end) + delta).ok()?;
            self.declaration = original_span(decl.header, replaced, probe_end, delta)
                .zip(original_span(decl.name, replaced, probe_end, delta))
                .map(|(header, name)| CompletionDeclaration {
                    source: None,
                    header,
                    name,
                });
            self.resolve_detail(source);
        }
        Some(())
    }

    /// Resolve an exact header against its designated source.
    pub fn resolve_detail(&mut self, source: &str) {
        let Some(decl) = self.declaration else {
            return;
        };
        let spelling = self.spelling.strip_prefix('@').unwrap_or(&self.spelling);
        self.detail = source
            .get(decl.name.start as usize..decl.name.end as usize)
            .filter(|text| *text == spelling || text.strip_prefix('@') == Some(spelling))
            .and_then(|_| crate::method_signature(source, decl.header, decl.name));
        self.label_suffix = self.detail.as_ref().and_then(|_| {
            source
                .get(decl.name.end as usize..decl.header.end as usize)
                .map(str::to_owned)
        });
    }

    /// Argument names from the exact authored header of a selected callable.
    /// Complex calling conventions still use ordinary name completion.
    #[must_use]
    pub fn call_parameters(&self) -> Option<Vec<String>> {
        if self.kind != SemanticKind::Method || self.declaration.is_none() {
            return None;
        }
        let header = self.detail.as_deref()?;
        if header.contains(['!', '#']) {
            return None;
        }
        let text = format!("{header};");
        let parsed = crate::parse("completion.ys", &text);
        if parsed.problems.iter().any(|problem| problem.is_error()) {
            return None;
        }
        let [decl] = parsed.file.decls.as_slice() else {
            return None;
        };
        let crate::ast::DeclKind::Method(method) = &decl.kind else {
            return None;
        };
        let spelling = self.spelling.strip_prefix('@').unwrap_or(&self.spelling);
        if method.name.text != spelling
            || method.explicit.is_some()
            || !method.generics.is_empty()
            || !method.constraints.is_empty()
            || method.requires.is_some()
            || method.body.is_some()
        {
            return None;
        }
        let mut seen = HashSet::new();
        method
            .params
            .iter()
            .map(|param| {
                if param.extension
                    || param.params
                    || param.pass.is_some()
                    || param.lifetime.is_some()
                    || param.default.is_some()
                {
                    return None;
                }
                let written =
                    text.get(param.name.span.start as usize..param.name.span.end as usize)?;
                if crate::rename_identifier(written).as_deref() != Some(param.name.text.as_str())
                    || !seen.insert(param.name.text.as_str())
                {
                    return None;
                }
                Some(written.to_owned())
            })
            .collect()
    }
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

/// A nonempty, unqualified authored name with room for a separate using edit.
pub(crate) fn import_site(source: &str, offset: usize) -> Option<(Span, String)> {
    let site = Site::at(source, offset)?;
    (!site.member && !site.verbatim && !site.prefix.is_empty() && site.range.start > 0)
        .then_some((site.range, site.prefix))
}

/// A cheap route check; the actual completion still requires a parsed member.
#[must_use]
pub fn is_member_completion(source: &str, offset: usize) -> bool {
    Site::at(source, offset).is_some_and(|site| site.member)
}

/// Completes parameters, local bindings and local functions.
#[must_use]
pub fn complete_locals(path: &str, source: &str, offset: usize) -> Option<Completion> {
    complete_lexical(path, source, offset).map(|(completion, _)| completion)
}

fn complete_lexical(path: &str, source: &str, offset: usize) -> Option<(Completion, bool)> {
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
    lexical_from(&file, &mut report, &site, span, source, text.len())
}

fn lexical_from(
    file: &crate::ast::File,
    report: &mut yog_analysis::Report<'_>,
    site: &Site,
    span: Span,
    source: &str,
    text_len: usize,
) -> Option<(Completion, bool)> {
    let (mut names, labels_only) = crate::resolve::complete(
        file,
        report,
        Probe {
            span,
            prefix: site.prefix.clone(),
            verbatim: site.verbatim,
            locals: HashSet::new(),
            result: None,
            labels_only: false,
        },
    )?;
    for name in &mut names {
        name.restore_declaration(source, site.range, text_len as i64 - source.len() as i64)?;
    }
    Some((
        Completion {
            range: site.range,
            names,
        },
        labels_only,
    ))
}

/// Completes lexical names, implicit receiver members, types, namespaces
/// and macros using parsed declarations and the exact editor probe.
#[must_use]
pub fn complete_expressions(
    path: &str,
    source: &str,
    offset: usize,
    env: Env<'_>,
) -> Option<Completion> {
    let site = Site::at(source, offset)?;
    if site.member {
        return None;
    }
    let (scratch, span) = site.edit(source)?;
    let mut scratch_report = yog_analysis::Report::new(path, &scratch);
    let mc = env
        .game
        .map_or(crate::versions::newest(), |index| index.mc.as_str());
    let file = crate::read(path, &scratch, (mc, env), &mut scratch_report);
    let lexical = lexical_from(
        &file,
        &mut scratch_report,
        &site,
        span,
        source,
        scratch.len(),
    );
    let expression_site = lexical.is_some();
    let mut result = match lexical {
        Some((completion, true)) => return Some(completion),
        Some((completion, false)) => Some(completion),
        None => None,
    };
    if let Some(mut typed) = crate::typeck::complete_members(
        path,
        &file,
        env,
        &mut scratch_report,
        span,
        ProbeMode::Unqualified,
    ) {
        typed.retain(|name| prefix_matches(&name.spelling, &site.prefix));
        for name in &mut typed {
            name.restore_declaration(
                source,
                site.range,
                scratch.len() as i64 - source.len() as i64,
            )?;
            escape_candidate(name, &site);
        }
        let completion = result.get_or_insert_with(|| Completion {
            range: site.range,
            names: Vec::new(),
        });
        let lexical: HashSet<String> = completion
            .names
            .iter()
            .map(|name| name.spelling.clone())
            .collect();
        completion.names.extend(
            typed
                .into_iter()
                .filter(|name| !lexical.contains(&name.spelling)),
        );
    }
    let mut report = yog_analysis::Report::new(path, source);
    let text = crate::preprocessed(source, mc, crate::is_nanites(path), &mut report);
    let mut tokens = crate::lexer::lex(&text, &mut report);
    let existing = crate::macros::macro_name_at(&tokens, site.range);
    if !existing && !expression_site {
        let mut completion = result?;
        sort_matches(&mut completion.names, &site.prefix);
        completion.names.truncate(128);
        return Some(completion);
    }
    let names = crate::macros::complete(
        &mut tokens,
        &site.prefix,
        site.verbatim,
        existing,
        &mut report,
    );
    if existing {
        result = Some(Completion {
            range: site.range,
            names: Vec::new(),
        });
    }
    let result = result.as_mut()?;
    result.names.extend(names);
    sort_matches(&mut result.names, &site.prefix);
    result.names.truncate(128);
    Some(Completion {
        range: result.range,
        names: std::mem::take(&mut result.names),
    })
}

fn original_span(span: Span, replaced: Span, probe_end: u32, length_delta: i64) -> Option<Span> {
    if span.end <= replaced.start {
        return Some(span);
    }
    if span.start < probe_end {
        return None;
    }
    Some(Span {
        start: u32::try_from(i64::from(span.start) - length_delta).ok()?,
        end: u32::try_from(i64::from(span.end) - length_delta).ok()?,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProbeMode {
    Unqualified,
    Member,
}

pub(crate) struct MemberProbe {
    pub(crate) span: Span,
    pub(crate) mode: ProbeMode,
    pub(crate) static_context: bool,
    pub(crate) result: Option<Vec<CompletionName>>,
}

pub(crate) fn prefix_matches(name: &str, prefix: &str) -> bool {
    name.starts_with(prefix)
        || name
            .get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

fn sort_matches(names: &mut [CompletionName], prefix: &str) {
    names.sort_by(|a, b| {
        let rank =
            |name: &CompletionName| !name.spelling.trim_start_matches('@').starts_with(prefix);
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.spelling.cmp(&b.spelling))
    });
}

fn escape_candidate(name: &mut CompletionName, site: &Site) {
    if !name.spelling.starts_with('@')
        && (site.verbatim || crate::spelling::is_keyword(&name.spelling))
    {
        name.spelling.insert(0, '@');
    }
}

/// Completes members of resolved receivers and declaration attributes, including
/// declared types from other sources in the same project.
#[must_use]
pub fn complete_members_in(
    path: &str,
    source: &str,
    offset: usize,
    env: Env<'_>,
) -> Option<Completion> {
    let site = Site::at(source, offset)?;
    if !site.member
        && !source[..site.range.start as usize]
            .trim_end()
            .ends_with(['[', ','])
    {
        return None;
    }
    let (mut text, span) = site.edit(source)?;
    let query = |text: &str| {
        let mut report = yog_analysis::Report::new(path, text);
        let mc = env
            .game
            .map_or(crate::versions::newest(), |index| index.mc.as_str());
        let file = crate::read(path, text, (mc, env), &mut report);
        crate::typeck::complete_members(path, &file, env, &mut report, span, ProbeMode::Member)
    };
    let mut names = if let Some(names) = query(&text) {
        names
    } else {
        // An open attribute list may not have its closing bracket yet.
        // The parser must recognize the probe as a declaration attribute;
        // never infer that an ordinary indexing expression is an attribute.
        let tail = &source[site.range.end as usize..];
        if tail.trim_start().starts_with([']', '(', ',']) {
            return None;
        }
        let mut repair = source[..site.range.start as usize].to_owned();
        repair.push_str(PROBE_NAME);
        repair.push(']');
        if tail.trim_start().is_empty() || tail.trim_start().starts_with('}') {
            repair.push_str(" class yogEditorAttributeProbe {} ");
        }
        repair.push_str(tail);
        let names = query(&repair)?;
        if names.iter().any(|n| n.kind != SemanticKind::Decorator) {
            return None;
        }
        text = repair;
        names
    };
    names.retain(|name| prefix_matches(&name.spelling, &site.prefix));
    let delta = text.len() as i64 - source.len() as i64;
    for name in &mut names {
        name.restore_declaration(source, site.range, delta)?;
        escape_candidate(name, &site);
    }
    sort_matches(&mut names, &site.prefix);
    names.truncate(128);
    Some(Completion {
        range: site.range,
        names,
    })
}
