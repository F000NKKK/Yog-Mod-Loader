//! LSP semantic token encoding. Token categories come from the analyzer.

use lsp_types::{Position, SemanticToken, SemanticTokens};
use yog_script_analyze::SemanticKind;

pub(super) const LEGEND: &[&str] = &[
    "type",
    "enum",
    "enumMember",
    "method",
    "property",
    "parameter",
    "variable",
    "lifetime",
    "constant",
    "decorator",
    "macro",
    "typeParameter",
    "label",
];
pub(super) const MODIFIERS: &[&str] = &["readonly", "declaration"];

fn category(kind: SemanticKind) -> (u32, u32) {
    match kind {
        SemanticKind::Type => (0, 0),
        SemanticKind::Enum => (1, 0),
        SemanticKind::EnumVariant => (2, 0),
        SemanticKind::Method => (3, 0),
        SemanticKind::Property => (4, 0),
        SemanticKind::Parameter => (5, 0),
        SemanticKind::Variable => (6, 0),
        SemanticKind::Constant => (8, 1),
        SemanticKind::Lifetime => (7, 0),
        SemanticKind::Decorator => (9, 0),
        SemanticKind::Macro => (10, 0),
        SemanticKind::TypeParameter => (11, 0),
        SemanticKind::Label => (12, 0),
    }
}

pub(super) fn tokens(
    path: &str,
    text: &str,
    opened: &crate::script::OpenSources<'_>,
) -> SemanticTokens {
    let (_, names) = crate::script::highlight_text(path, text, opened);
    let mut previous = Position::default();
    let mut remaining = text;
    let mut consumed = 0;
    let data = names
        .into_iter()
        .filter_map(|(name, _)| {
            let start = name.span.start as usize;
            let end = name.span.end as usize;
            let spelling = text.get(start..end)?;
            if spelling.is_empty() || spelling.contains(['\n', '\r']) {
                return None;
            }
            let prefix = remaining.get(..start.checked_sub(consumed)?)?;
            let (token_type, mut token_modifiers_bitset) = category(name.kind);
            if name.is_declaration {
                token_modifiers_bitset |= 2;
            }
            let lines = prefix.bytes().filter(|&b| b == b'\n').count() as u32;
            let (delta_start, column) = if let Some((_, tail)) = prefix.rsplit_once('\n') {
                let column = tail.encode_utf16().count() as u32;
                (column, column)
            } else {
                let delta = prefix.encode_utf16().count() as u32;
                (delta, previous.character + delta)
            };
            remaining = remaining.get(prefix.len()..)?;
            consumed = start;
            previous = Position::new(previous.line + lines, column);
            Some(SemanticToken {
                delta_line: lines,
                delta_start,
                length: spelling.encode_utf16().count() as u32,
                token_type,
                token_modifiers_bitset,
            })
        })
        .collect();
    SemanticTokens {
        result_id: None,
        data,
    }
}
