//! Typed analyzer completions translated into ordinary LSP text edits.

use lsp_types::{CompletionItem, CompletionItemKind, CompletionTextEdit, Position, TextEdit, Url};
use yog_script_analyze::SemanticKind;

use super::document;

pub(super) fn items(uri: &Url, text: &str, position: Position) -> Option<Vec<CompletionItem>> {
    let path = uri.to_file_path().ok()?;
    let offset = document::offset(text, position)?;
    let result = crate::script::complete(path.to_str()?, text, offset)?;
    let range = document::range(text, result.range.start, result.range.end)?;
    Some(
        result
            .names
            .into_iter()
            .enumerate()
            .map(|(index, name)| CompletionItem {
                kind: Some(kind(name.kind)),
                sort_text: Some(format!("{index:010}")),
                text_edit: Some(CompletionTextEdit::Edit(TextEdit::new(
                    range,
                    name.spelling.clone(),
                ))),
                label: name.spelling,
                ..CompletionItem::default()
            })
            .collect(),
    )
}

fn kind(kind: SemanticKind) -> CompletionItemKind {
    match kind {
        SemanticKind::Type => CompletionItemKind::CLASS,
        SemanticKind::Enum => CompletionItemKind::ENUM,
        SemanticKind::EnumVariant => CompletionItemKind::ENUM_MEMBER,
        SemanticKind::Method => CompletionItemKind::METHOD,
        SemanticKind::Property => CompletionItemKind::PROPERTY,
        SemanticKind::Parameter | SemanticKind::Variable => CompletionItemKind::VARIABLE,
        SemanticKind::Constant => CompletionItemKind::CONSTANT,
        SemanticKind::Lifetime => CompletionItemKind::TYPE_PARAMETER,
    }
}
