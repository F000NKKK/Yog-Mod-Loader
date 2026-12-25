//! Source ranges for semantic highlighting. The editor chooses the colors.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::ast::{Decl, DeclKind, Name};
use crate::resolve::DefKind;
use crate::token::Span;
use crate::{Env, check_source};

mod recovery;
mod type_definition;
pub(crate) use type_definition::TypeDefinitionMark;
pub use type_definition::{
    HierarchyNode, TypeDefinition, TypeHierarchy, method_family_source_safe, method_rename_family,
    type_definition, type_hierarchy, type_implementations,
};

/// A symbol category determined by the source resolver or type checker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticKind {
    Type,
    TypeParameter,
    Enum,
    EnumVariant,
    Method,
    Property,
    Parameter,
    Variable,
    Constant,
    Lifetime,
    Label,
    Decorator,
    Macro,
    Keyword,
}

impl SemanticKind {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Type => "type",
            Self::TypeParameter => "type_parameter",
            Self::Enum => "enum",
            Self::EnumVariant => "enum_variant",
            Self::Method => "method",
            Self::Property => "property",
            Self::Parameter => "parameter",
            Self::Variable => "variable",
            Self::Constant => "constant",
            Self::Lifetime => "lifetime",
            Self::Label => "label",
            Self::Decorator => "decorator",
            Self::Macro => "macro",
            Self::Keyword => "keyword",
        }
    }
}

/// A classified name's UTF-8 byte range in the checked source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticToken {
    pub span: Span,
    pub kind: SemanticKind,
    /// A declaration written at this exact source range.
    pub is_declaration: bool,
    /// Same-source declaration for a reference resolved by lexical scope.
    /// Overload and member calls need the type checker's selected declaration.
    pub definition: Option<Span>,
    /// A declaration in the matching entry of Env::others.
    pub project_definition: Option<ProjectDefinition>,
    /// Markdown from the parsed `///` comments on this declaration.
    pub documentation: Option<String>,
    /// A method signature suitable for plaintext display, without its body.
    pub signature: Option<String>,
}

pub(crate) type Marks = Vec<(Span, SemanticKind, String)>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SymbolSource {
    Current,
    Other(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDefinition {
    pub source: usize,
    pub span: Span,
    pub spelling: String,
    /// Exact header range of the selected declaration in its own file.
    pub signature: Option<Span>,
    /// Parsed Markdown of the selected declaration, if unambiguous.
    pub documentation: Option<String>,
}

pub(crate) type SymbolDefinition = (Span, Span, String, SymbolSource, SemanticKind);
pub(crate) type SymbolDefinitions = Vec<SymbolDefinition>;

/// Checks the source in its project and returns source-ordered symbol ranges.
/// Incomplete code still gets names the resolver can identify. Unresolved
/// symbols are omitted rather than guessed. Macro-generated names are
/// painted only when they correspond to the same spelling in the source.
#[must_use]
pub fn semantic_tokens(name: &str, source: &str, env: Env<'_>) -> Vec<SemanticToken> {
    check_with_semantics(name, source, env).1
}

/// The diagnostics and semantic ranges from one analyzer pass.
#[must_use]
pub fn check_with_semantics(
    name: &str,
    source: &str,
    env: Env<'_>,
) -> (Vec<yog_data::Diagnostic>, Vec<SemanticToken>) {
    let analysis = editor_analysis(name, source, env);
    (analysis.diagnostics, analysis.tokens)
}

/// All editor facts from one checked immutable source snapshot.
#[derive(Debug, Clone)]
pub struct EditorAnalysis {
    pub diagnostics: Vec<yog_data::Diagnostic>,
    pub tokens: Vec<SemanticToken>,
    pub hints: crate::InlayHints,
}

/// Compute diagnostics, tokens and inlay hints in a single checker pass.
#[must_use]
pub fn editor_analysis(name: &str, source: &str, env: Env<'_>) -> EditorAnalysis {
    let mut checked = check_source(name, source, env, true);
    if !checked.types.collects_semantics()
        && let Some(scratch) = recovery::without_dangling_members(name, source)
    {
        let mut recovered = check_source(name, &scratch, env, true);
        if recovered.types.collects_semantics() {
            // Keep diagnostics from the actual buffer. Only names and spans
            // proven on the width-preserving scratch input can be reused.
            recovered.problems = checked.problems;
            checked = recovered;
        }
    }
    if !checked.types.collects_semantics()
        && let Some(written) = checked.symbols.written_types.as_ref()
    {
        let nanites = crate::is_nanites(name);
        let allowed = crate::typeck::Allowed {
            nanites,
            to_server: env.to_server,
            content: env.content.map(<[_]>::to_vec),
        };
        let mut recovery_report = yog_analysis::Report::new(name, source);
        checked.types = crate::typeck::attribute_semantics(
            &checked.file,
            allowed,
            (env.game.filter(|_| nanites), env.others),
            &mut recovery_report,
            written,
        );
    }
    let mut tokens = BTreeMap::new();
    let mut add = |span: Span,
                   kind: SemanticKind,
                   spelling: &str,
                   definition: Option<Span>,
                   declaration: bool| {
        if written_name(source, span, spelling) {
            let item = tokens
                .entry((span.start, span.end))
                .or_insert(SemanticToken {
                    span,
                    kind,
                    is_declaration: false,
                    definition: None,
                    project_definition: None,
                    documentation: None,
                    signature: None,
                });
            item.kind = kind;
            item.is_declaration |= declaration;
            item.definition = definition.or(item.definition);
        }
    };
    for def in &checked.symbols.defs {
        add(def.span, kind_of(def.kind), &def.name, None, true);
    }
    for (span, index) in &checked.symbols.refs {
        if let Some(def) = checked.symbols.defs.get(*index) {
            // The lexical resolver stores only the first method of an overload
            // set. Do not send a guessed destination for one of its calls.
            let definition = matches!(
                def.kind,
                DefKind::Param
                    | DefKind::ReadOnly
                    | DefKind::Variable
                    | DefKind::Constant
                    | DefKind::TypeParameter
                    | DefKind::Lifetime
                    | DefKind::Label
            )
            .then_some(def.span)
            .filter(|target| *target != *span && written_name(source, *target, &def.name));
            add(*span, kind_of(def.kind), &def.name, definition, false);
        }
    }
    for &span in &checked.symbols.static_lifetimes {
        add(span, SemanticKind::Lifetime, "'static", None, false);
    }
    for (span, kind, spelling) in checked.types.semantic_marks().iter() {
        add(*span, *kind, spelling, None, false);
    }
    add_symbol_definitions(
        source,
        env.others,
        checked.types.symbol_definitions(),
        &mut tokens,
    );
    add_documentation(
        source,
        &checked.file.decls,
        checked
            .symbols
            .local_function_docs
            .as_deref()
            .unwrap_or_default(),
        &mut tokens,
    );
    for (span, spelling, documentation, signature) in checked.types.attribute_details() {
        if written_name(source, *span, spelling)
            && let Some(token) = tokens.get_mut(&(span.start, span.end))
        {
            token.documentation = documentation.clone();
            token.signature = Some(signature.clone());
        }
    }
    for symbol in checked.macro_symbols {
        let token = symbol.token;
        if written_name(source, token.span, &symbol.spelling) {
            // Expansion-generated identifiers do not replace the authored macro token.
            tokens.insert((token.span.start, token.span.end), token);
        }
    }
    mark_accessor_keywords(source, &checked.file.decls, &checked.symbols, &mut tokens);
    mark_async_keywords(
        source,
        &checked.symbols,
        &checked.async_keywords,
        &mut tokens,
    );
    EditorAnalysis {
        diagnostics: checked.problems,
        tokens: tokens.into_values().collect(),
        hints: crate::inlay::from_types(source, &checked.types),
    }
}

/// Iterator `yield` is contextual; reserved async/await are lexical, even
/// when the editor buffer is temporarily incomplete. Neither identifiers
/// named yield nor text in comments or strings become keyword tokens.
fn mark_async_keywords(
    source: &str,
    symbols: &crate::resolve::Symbols,
    reserved: &[(Span, &str)],
    tokens: &mut BTreeMap<(u32, u32), SemanticToken>,
) {
    fn mark(
        source: &str,
        span: Span,
        spelling: &str,
        tokens: &mut BTreeMap<(u32, u32), SemanticToken>,
    ) {
        if source.get(span.start as usize..span.end as usize) == Some(spelling) {
            tokens.insert(
                (span.start, span.end),
                SemanticToken {
                    span,
                    kind: SemanticKind::Keyword,
                    is_declaration: false,
                    definition: None,
                    project_definition: None,
                    documentation: None,
                    signature: None,
                },
            );
        }
    }
    for &span in &symbols.iterator_keywords {
        mark(source, span, crate::words::r#yield::WORD.text, tokens);
    }
    for &(span, spelling) in reserved {
        mark(source, span, spelling, tokens);
    }
}

/// Accessor words are contextual. Use authored AST spans and the resolver's
/// implicit backing-field binding instead of coloring arbitrary identifiers.
fn mark_accessor_keywords(
    source: &str,
    declarations: &[Decl],
    symbols: &crate::resolve::Symbols,
    tokens: &mut BTreeMap<(u32, u32), SemanticToken>,
) {
    use crate::ast::MethodBody;
    let mut backing_fields = BTreeSet::new();
    let mut mark = |span: Span, spelling: &str| {
        if source.get(span.start as usize..span.end as usize) == Some(spelling) {
            tokens.insert(
                (span.start, span.end),
                SemanticToken {
                    span,
                    kind: SemanticKind::Keyword,
                    is_declaration: false,
                    definition: None,
                    project_definition: None,
                    documentation: None,
                    signature: None,
                },
            );
        }
    };
    for decl in walk_declarations(declarations) {
        let (accessors, property) = match &decl.kind {
            DeclKind::Property { accessors, .. } => (accessors.as_slice(), true),
            DeclKind::Indexer(indexer) => (indexer.accessors.as_slice(), false),
            _ => continue,
        };
        for accessor in accessors {
            if let Some(span) = accessor.private {
                mark(span, crate::words::private::WORD.text);
            }
            let span = accessor.name.span;
            if property {
                backing_fields.insert((span.start, span.end));
            }
            // Arrow properties carry a synthetic getter at the expression's
            // span; that expression could itself be named `get`.
            if !matches!(&accessor.body, Some(MethodBody::Expr(value)) if value.span == span) {
                mark(span, &accessor.name.text);
            }
        }
    }
    for (span, index) in &symbols.refs {
        if let Some(def) = symbols.defs.get(*index)
            && def.kind == DefKind::Param
            && def.name == crate::words::field::WORD.text
            && backing_fields.contains(&(def.span.start, def.span.end))
        {
            mark(*span, crate::words::field::WORD.text);
        }
    }
}

fn add_symbol_definitions(
    source: &str,
    others: &[&[Decl]],
    definitions: &[SymbolDefinition],
    tokens: &mut BTreeMap<(u32, u32), SemanticToken>,
) {
    // Different macro expansions can share an editor span. Suppress conflicting targets.
    let mut calls = BTreeMap::new();
    for (span, target, spelling, origin, kind) in definitions {
        if written_name(source, *span, spelling)
            && (*origin != SymbolSource::Current
                || (span != target && written_name(source, *target, spelling)))
        {
            let resolved = (*target, spelling.as_str(), *origin, *kind);
            calls
                .entry((span.start, span.end))
                .and_modify(|previous| {
                    if *previous != Some(resolved) {
                        *previous = None;
                    }
                })
                .or_insert(Some(resolved));
        }
    }
    let mut sibling_docs = HashMap::new();
    for ((start, end), target) in calls {
        let Some((span, spelling, origin, kind)) = target else {
            continue;
        };
        let item = tokens.entry((start, end)).or_insert(SemanticToken {
            span: Span { start, end },
            kind,
            is_declaration: false,
            definition: None,
            project_definition: None,
            documentation: None,
            signature: None,
        });
        item.kind = kind;
        match origin {
            SymbolSource::Current => {
                item.definition = Some(span);
                item.project_definition = None;
            }
            SymbolSource::Other(source) => {
                item.definition = None;
                let details = others.get(source).and_then(|decls| {
                    sibling_docs
                        .entry(source)
                        .or_insert_with(|| declaration_docs(decls))
                        .get(&(span.start, span.end, spelling))
                        .copied()
                        .flatten()
                });
                item.project_definition = Some(ProjectDefinition {
                    source,
                    span,
                    spelling: spelling.to_owned(),
                    documentation: details.and_then(|(_, doc)| markdown(doc)),
                    signature: details.and_then(|(signature, _)| signature),
                })
            }
        }
    }
}

type DeclarationDocs<'a> = BTreeMap<(u32, u32, &'a str), Option<(Option<Span>, &'a [String])>>;

fn declaration_docs(declarations: &[Decl]) -> DeclarationDocs<'_> {
    let mut docs = BTreeMap::new();
    fn add<'a>(
        docs: &mut DeclarationDocs<'a>,
        name: &'a Name,
        signature: Option<Span>,
        doc: &'a [String],
    ) {
        docs.entry((name.span.start, name.span.end, name.text.as_str()))
            .and_modify(|previous| *previous = None)
            .or_insert(Some((signature, doc)));
    }
    for declaration in walk_declarations(declarations) {
        if let Some((name, _)) = documentation_name(&declaration.kind) {
            let signature = match &declaration.kind {
                DeclKind::Method(method) => Some(method.signature),
                _ => None,
            };
            add(&mut docs, name, signature, declaration.doc.as_slice());
        }
        if let DeclKind::Enum { variants, .. } = &declaration.kind {
            for variant in variants {
                add(&mut docs, &variant.name, None, variant.doc.as_slice());
            }
        }
    }
    docs
}

fn walk_declarations(declarations: &[Decl]) -> impl Iterator<Item = &Decl> {
    let mut pending = vec![declarations.iter()];
    std::iter::from_fn(move || {
        while let Some(group) = pending.last_mut() {
            if let Some(declaration) = group.next() {
                let members = declaration.kind.members();
                if !members.is_empty() {
                    pending.push(members.iter());
                }
                return Some(declaration);
            }
            pending.pop();
        }
        None
    })
}

pub(crate) fn markdown(doc: &[String]) -> Option<String> {
    doc.iter()
        .any(|line| !line.trim().is_empty())
        .then(|| doc.join("\n"))
}

fn add_documentation(
    source: &str,
    declarations: &[Decl],
    local_functions: &[crate::resolve::LocalFunctionDoc],
    tokens: &mut BTreeMap<(u32, u32), SemanticToken>,
) {
    // Use the parser's attachment, including doc lines before attributes;
    // a spelling search could attach one overload's docs to another.
    for decl in walk_declarations(declarations) {
        if let Some((name, kind)) = documentation_name(&decl.kind) {
            let signature = match &decl.kind {
                DeclKind::Method(method) => method_signature(source, method.signature, name.span),
                _ => None,
            };
            record_documentation(source, name, kind, (&decl.doc, signature), tokens);
        }
        if let DeclKind::Enum { variants, .. } = &decl.kind {
            for variant in variants {
                record_documentation(
                    source,
                    &variant.name,
                    SemanticKind::EnumVariant,
                    (&variant.doc, None),
                    tokens,
                );
            }
        }
    }
    for function in local_functions {
        let signature = method_signature(source, function.signature, function.name.span);
        record_documentation(
            source,
            &function.name,
            SemanticKind::Method,
            (&function.doc, signature),
            tokens,
        );
    }
}

fn documentation_name(kind: &DeclKind) -> Option<(&Name, SemanticKind)> {
    Some(match kind {
        DeclKind::Method(method) => (&method.name, SemanticKind::Method),
        DeclKind::Delegate(method) => (&method.name, SemanticKind::Type),
        DeclKind::Field(field) => (&field.name, SemanticKind::Property),
        DeclKind::Event { name, .. } | DeclKind::Property { name, .. } => {
            (name, SemanticKind::Property)
        }
        DeclKind::Content { kind, .. } if kind.text == yog_ids::kind::RECIPE => return None,
        DeclKind::Type { name, .. }
        | DeclKind::Unit { name, .. }
        | DeclKind::Alias { name, .. }
        | DeclKind::Content { name, .. }
        | DeclKind::Component { name, .. }
        | DeclKind::Screen { name, .. }
        | DeclKind::Mod { name, .. } => (name, SemanticKind::Type),
        DeclKind::Enum { name, .. } => (name, SemanticKind::Enum),
        DeclKind::System { name, .. } => (name, SemanticKind::Method),
        _ => return None,
    })
}

fn record_documentation(
    source: &str,
    name: &Name,
    kind: SemanticKind,
    (doc, signature): (&[String], Option<String>),
    tokens: &mut BTreeMap<(u32, u32), SemanticToken>,
) {
    let span = name.span;
    if !written_name(source, span, &name.text) {
        return;
    }
    let documentation = markdown(doc);
    let item = tokens
        .entry((span.start, span.end))
        .or_insert(SemanticToken {
            span,
            kind,
            is_declaration: true,
            definition: None,
            project_definition: None,
            documentation: None,
            signature: None,
        });
    item.is_declaration = true;
    item.documentation = documentation;
    item.signature = signature;
}

/// Extracts the parser's header as plain text, or suppresses an invalid/synthetic
/// span. Complex types, defaults and line breaks stay exactly as written.
#[must_use]
pub fn method_signature(source: &str, header: Span, name: Span) -> Option<String> {
    const MAX_HEADER_BYTES: u32 = 4096;
    if !(header.start < name.start && name.end < header.end)
        || header.end - header.start > MAX_HEADER_BYTES
    {
        return None;
    }
    source
        .get(header.start as usize..header.end as usize)
        .map(str::to_owned)
}

pub(crate) fn written_name(source: &str, span: Span, spelling: &str) -> bool {
    source
        .get(span.start as usize..span.end as usize)
        .is_some_and(|text| {
            !text.is_empty() && (text == spelling || text.strip_prefix('@') == Some(spelling))
        })
}

fn kind_of(kind: DefKind) -> SemanticKind {
    match kind {
        DefKind::Type | DefKind::Content | DefKind::Component | DefKind::Import => {
            SemanticKind::Type
        }
        DefKind::TypeParameter => SemanticKind::TypeParameter,
        DefKind::Enum => SemanticKind::Enum,
        DefKind::Case => SemanticKind::EnumVariant,
        DefKind::Method => SemanticKind::Method,
        DefKind::Field | DefKind::ReadOnlyField => SemanticKind::Property,
        DefKind::Param => SemanticKind::Parameter,
        DefKind::ReadOnly | DefKind::Variable => SemanticKind::Variable,
        DefKind::Constant => SemanticKind::Constant,
        DefKind::Lifetime => SemanticKind::Lifetime,
        DefKind::Label => SemanticKind::Label,
    }
}
