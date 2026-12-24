//! Typed analyzer completions translated into ordinary LSP text edits.

use std::collections::HashMap;

use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemLabelDetails, CompletionTextEdit,
    Documentation, InsertTextFormat, MarkupContent, MarkupKind, Position, Range, TextEdit, Uri,
};
use yog_script_analyze::{Completion, CompletionName, ImportCompletion, SemanticKind};

use super::document;

#[derive(Clone, Copy)]
pub(super) struct Capabilities {
    pub label_details: bool,
    pub snippets: bool,
}

pub(super) fn items(
    uri: &Uri,
    text: &str,
    position: Position,
    capabilities: Capabilities,
    opened: &crate::script::OpenSources<'_>,
    cache: Option<&crate::script::ProjectCache>,
) -> Option<Vec<CompletionItem>> {
    let path = super::uri::file_path(uri)?;
    let path = path.to_str()?;
    let offset = document::offset(text, position)?;
    let result = crate::script::complete_cached(path, text, offset, opened, cache);
    let had_result = result.is_some();
    if let Some(result) = result
        && !result.names.is_empty()
    {
        let range = document::range(text, result.range.start, result.range.end)?;
        let call = capabilities.snippets
            && yog_script_analyze::is_member_completion(text, offset)
            && text
                .get(result.range.end as usize..)?
                .trim_start()
                .chars()
                .next()
                .is_none_or(|next| matches!(next, ';' | ')' | ']' | '}' | ','));
        return Some(normal_items(result, range, capabilities, call));
    }
    let imports: Vec<_> = crate::script::complete_imports(path, text, offset, opened, cache)
        .into_iter()
        .filter_map(|item| import_item(text, item))
        .collect();
    (had_result || !imports.is_empty()).then_some(imports)
}

/// The analyzer returns separate overload rows. Do not invent a call
/// argument list where multiple declarations share a spelling.
fn normal_items(
    result: Completion,
    range: Range,
    caps: Capabilities,
    call: bool,
) -> Vec<CompletionItem> {
    let mut counts = HashMap::<String, usize>::new();
    if call {
        for name in &result.names {
            *counts.entry(name.spelling.clone()).or_default() += 1;
        }
    }
    result
        .names
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let snippet = if call && counts.get(&name.spelling) == Some(&1) {
                call_snippet(&name)
            } else {
                None
            };
            normal_item(index, name, range, caps.label_details, snippet)
        })
        .collect()
}

fn call_snippet(name: &CompletionName) -> Option<String> {
    let params = name.call_parameters()?;
    let args: Vec<_> = params
        .iter()
        .enumerate()
        .map(|(index, param)| format!("${{{}:{param}}}", index + 1))
        .collect();
    Some(format!("{}({})$0", name.spelling, args.join(", ")))
}

fn normal_item(
    index: usize,
    name: CompletionName,
    range: Range,
    label_details: bool,
    snippet: Option<String>,
) -> CompletionItem {
    CompletionItem {
        kind: Some(kind(name.kind)),
        data: semantic_type(name.kind),
        sort_text: Some(format!("{index:010}")),
        insert_text_format: snippet.as_ref().map(|_| InsertTextFormat::SNIPPET),
        text_edit: Some(CompletionTextEdit::Edit(TextEdit::new(
            range,
            snippet.unwrap_or_else(|| name.spelling.clone()),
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
    }
}

fn import_item(text: &str, item: ImportCompletion) -> Option<CompletionItem> {
    let range = document::range(text, item.range.start, item.range.end)?;
    let at = Position::new(0, 0);
    Some(CompletionItem {
        kind: Some(kind(item.kind)),
        text_edit: Some(CompletionTextEdit::Edit(TextEdit::new(
            range,
            item.spelling.clone(),
        ))),
        additional_text_edits: Some(vec![TextEdit::new(Range::new(at, at), item.fix.insertion)]),
        detail: Some(item.fix.title),
        label: item.spelling,
        ..CompletionItem::default()
    })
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
        SemanticKind::Keyword => CompletionItemKind::KEYWORD,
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
