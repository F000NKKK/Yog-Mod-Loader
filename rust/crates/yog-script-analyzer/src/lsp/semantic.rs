//! LSP semantic token encoding. Token categories come from the analyzer.

use std::collections::BTreeSet;
use std::path::{Component, PathBuf};

use lsp_types::{Position, SemanticToken, SemanticTokens, Uri};
use serde::Deserialize;
use serde_json::{Value, json};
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
    "keyword",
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
        SemanticKind::Keyword => (13, 0),
    }
}

pub(super) fn tokens(
    path: &str,
    text: &str,
    opened: &crate::script::OpenSources<'_>,
    cache: Option<&crate::script::ProjectCache>,
) -> SemanticTokens {
    let (_, names) = crate::script::highlight_text_cached(path, text, opened, cache);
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

#[derive(Deserialize)]
pub(super) struct PreviewParams {
    documents: Vec<PreviewDocument>,
}

#[derive(Deserialize)]
struct PreviewDocument {
    uri: Uri,
    text: String,
}

fn preview_path(uri: &Uri, roots: &[PathBuf]) -> Option<PathBuf> {
    let path = super::uri::file_path(uri)?;
    if path
        .components()
        .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
        || yog_ids::Format::of_path(&path) != Some(yog_ids::Format::Script)
    {
        return None;
    }
    let parent = path.parent()?.canonicalize().ok()?;
    if !roots.iter().any(|root| {
        path.starts_with(root)
            && root
                .canonicalize()
                .is_ok_and(|base| parent.starts_with(base))
    }) {
        return None;
    }
    if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return None;
    }
    Some(path)
}

/// Analyze proposed full documents in one immutable overlay. No didOpen,
/// didChange, diagnostics publication, or filesystem mutation is performed.
pub(super) fn preview(
    request: &PreviewParams,
    roots: &[PathBuf],
    opened: &crate::script::OpenSources<'_>,
) -> Option<Value> {
    let documents = &request.documents;
    if documents.is_empty()
        || documents.len() > 128
        || documents.iter().map(|d| d.text.len()).sum::<usize>() > 8 * 1024 * 1024
    {
        return None;
    }
    let mut paths = BTreeSet::new();
    let mut overlay = Vec::new();
    for doc in documents {
        let path = preview_path(&doc.uri, roots)?;
        if !paths.insert(path.clone()) {
            return None;
        }
        overlay.push((path, doc.text.as_str()));
    }
    let mut all: Vec<_> = opened
        .iter()
        .filter(|(path, _)| !paths.contains(path))
        .cloned()
        .collect();
    all.extend(overlay.iter().cloned());
    let result = documents
        .iter()
        .zip(&overlay)
        .map(|(doc, (path, text))| {
            Some(json!({"uri":doc.uri,"tokens":tokens(path.to_str()?, text, &all,None)}))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(json!({"documents":result}))
}
