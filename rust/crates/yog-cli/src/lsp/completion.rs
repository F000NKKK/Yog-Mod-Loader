//! Typed analyzer completions translated into ordinary LSP text edits.

use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemLabelDetails, CompletionTextEdit,
    Documentation, MarkupContent, MarkupKind, Position, TextEdit, Uri,
};
use yog_script_analyze::SemanticKind;

use super::document;

pub(super) fn items(
    uri: &Uri,
    text: &str,
    position: Position,
    label_details: bool,
    opened: &crate::script::OpenSources<'_>,
) -> Option<Vec<CompletionItem>> {
    let path = super::uri::file_path(uri)?;
    let offset = document::offset(text, position)?;
    let result = crate::script::complete(path.to_str()?, text, offset, opened)?;
    let range = document::range(text, result.range.start, result.range.end)?;
    Some(
        result
            .names
            .into_iter()
            .enumerate()
            .map(|(index, name)| CompletionItem {
                kind: Some(kind(name.kind)),
                data: semantic_type(name.kind),
                sort_text: Some(format!("{index:010}")),
                text_edit: Some(CompletionTextEdit::Edit(TextEdit::new(
                    range,
                    name.spelling.clone(),
                ))),
                detail: name.detail,
                documentation: name.documentation.map(|value| {
                    Documentation::MarkupContent(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value,
                    })
                }),
                label_details: if label_details {
                    name.label_suffix.map(|detail| CompletionItemLabelDetails {
                        detail: Some(detail),
                        description: None,
                    })
                } else {
                    None
                },
                label: name.spelling,
                ..CompletionItem::default()
            })
            .collect(),
    )
}

fn kind(kind: SemanticKind) -> CompletionItemKind {
    match kind {
        SemanticKind::Type | SemanticKind::Decorator => CompletionItemKind::CLASS,
        SemanticKind::Enum => CompletionItemKind::ENUM,
        SemanticKind::EnumVariant => CompletionItemKind::ENUM_MEMBER,
        SemanticKind::Method => CompletionItemKind::METHOD,
        SemanticKind::Property => CompletionItemKind::PROPERTY,
        SemanticKind::Parameter | SemanticKind::Variable => CompletionItemKind::VARIABLE,
        SemanticKind::Constant => CompletionItemKind::CONSTANT,
        SemanticKind::Lifetime | SemanticKind::TypeParameter => CompletionItemKind::TYPE_PARAMETER,
        SemanticKind::Macro => CompletionItemKind::FUNCTION,
        SemanticKind::Label => CompletionItemKind::REFERENCE,
    }
}

/// LSP has no completion category for macros, attributes, or lifetimes.
/// Supply the same explicit semantic role as the tokens in opaque item data;
/// ordinary clients can continue to use the standard CompletionItemKind.
fn semantic_type(kind: SemanticKind) -> Option<serde_json::Value> {
    let role = match kind {
        SemanticKind::Macro => "macro",
        SemanticKind::Decorator => "decorator",
        SemanticKind::Lifetime => "lifetime",
        SemanticKind::TypeParameter => "typeParameter",
        SemanticKind::Label => "label",
        _ => return None,
    };
    Some(serde_json::json!({ "semanticTokenType": role }))
}
