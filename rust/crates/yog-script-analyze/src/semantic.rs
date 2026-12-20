//! Source ranges for semantic highlighting. The editor chooses the colors.

use std::collections::BTreeMap;

use crate::resolve::DefKind;
use crate::token::Span;
use crate::{Env, check_source};

/// A symbol category determined by the source resolver or type checker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticKind {
    Type,
    Enum,
    EnumVariant,
    Method,
    Property,
    Parameter,
    Variable,
    Constant,
    Lifetime,
}

impl SemanticKind {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Type => "type",
            Self::Enum => "enum",
            Self::EnumVariant => "enum_variant",
            Self::Method => "method",
            Self::Property => "property",
            Self::Parameter => "parameter",
            Self::Variable => "variable",
            Self::Constant => "constant",
            Self::Lifetime => "lifetime",
        }
    }
}

/// A classified name's UTF-8 byte range in the checked source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SemanticToken {
    pub span: Span,
    pub kind: SemanticKind,
    /// Same-source declaration for a reference resolved by lexical scope.
    /// Overload and member calls need the type checker's selected declaration.
    pub definition: Option<Span>,
}

pub(crate) type Marks = Vec<(Span, SemanticKind, String)>;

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
    let checked = check_source(name, source, env, true);
    let mut tokens = BTreeMap::new();
    let mut add = |span: Span, kind: SemanticKind, spelling: &str, definition: Option<Span>| {
        if written_name(source, span, spelling) {
            let item = tokens
                .entry((span.start, span.end))
                .or_insert(SemanticToken {
                    span,
                    kind,
                    definition: None,
                });
            item.kind = kind;
            item.definition = definition.or(item.definition);
        }
    };
    for def in &checked.symbols.defs {
        add(def.span, kind_of(def.kind), &def.name, None);
    }
    for (span, index) in &checked.symbols.refs {
        if let Some(def) = checked.symbols.defs.get(*index) {
            // The lexical resolver stores only the first method of an overload
            // set. Do not send a guessed destination for one of its calls.
            let definition = matches!(
                def.kind,
                DefKind::Param | DefKind::ReadOnly | DefKind::Variable | DefKind::Constant
            )
            .then_some(def.span)
            .filter(|target| *target != *span && written_name(source, *target, &def.name));
            add(*span, kind_of(def.kind), &def.name, definition);
        }
    }
    for (span, kind, spelling) in checked.types.semantic_marks().iter() {
        add(*span, *kind, spelling, None);
    }
    (checked.problems, tokens.into_values().collect())
}

fn written_name(source: &str, span: Span, spelling: &str) -> bool {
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
        DefKind::Enum => SemanticKind::Enum,
        DefKind::Case => SemanticKind::EnumVariant,
        DefKind::Method => SemanticKind::Method,
        DefKind::Field | DefKind::ReadOnlyField => SemanticKind::Property,
        DefKind::Param => SemanticKind::Parameter,
        DefKind::ReadOnly | DefKind::Variable => SemanticKind::Variable,
        DefKind::Constant => SemanticKind::Constant,
        DefKind::Lifetime => SemanticKind::Lifetime,
    }
}
