//! Standard LSP outline responses from the language analyzer.

use lsp_types::{SymbolKind, Uri};
use serde_json::{Value, json};
use yog_script_analyze::{OutlineKind, OutlineSymbol};

pub(super) fn symbols(uri: &Uri, text: &str, hierarchy: bool) -> Option<Value> {
    let path = super::uri::file_path(uri)?;
    let symbols = yog_script_analyze::document_outline(path.to_str()?, text);
    if hierarchy {
        Some(json!(
            symbols
                .iter()
                .filter_map(|symbol| nested(text, symbol))
                .collect::<Vec<_>>()
        ))
    } else {
        Some(json!(flat_symbols(uri, text, &symbols)))
    }
}

pub(super) fn flat_symbols(uri: &Uri, text: &str, symbols: &[OutlineSymbol]) -> Vec<Value> {
    let mut flat = Vec::new();
    flatten(uri, text, symbols, None, &mut flat);
    flat
}

fn nested(text: &str, symbol: &OutlineSymbol) -> Option<Value> {
    let mut result = json!({
        "name": symbol.name,
        "kind": kind(symbol.kind),
        "range": super::document::range(text, symbol.span.start, symbol.span.end)?,
        "selectionRange": super::document::range(text, symbol.selection.start, symbol.selection.end)?,
        "children": symbol.children.iter().filter_map(|child| nested(text, child)).collect::<Vec<_>>(),
    });
    if let Some(detail) = &symbol.detail {
        result["detail"] = json!(detail);
    }
    Some(result)
}

fn flatten(
    uri: &Uri,
    text: &str,
    symbols: &[OutlineSymbol],
    container: Option<&str>,
    flat: &mut Vec<Value>,
) {
    for symbol in symbols {
        if let Some(range) =
            super::document::range(text, symbol.selection.start, symbol.selection.end)
        {
            let mut item = json!({
                "name": symbol.name,
                "kind": kind(symbol.kind),
                "location": { "uri": uri, "range": range },
            });
            if let Some(container) = container {
                item["containerName"] = json!(container);
            }
            flat.push(item);
            flatten(uri, text, &symbol.children, Some(&symbol.name), flat);
        }
    }
}

fn kind(kind: OutlineKind) -> SymbolKind {
    match kind {
        OutlineKind::Namespace => SymbolKind::NAMESPACE,
        OutlineKind::Module => SymbolKind::MODULE,
        OutlineKind::Class | OutlineKind::Alias => SymbolKind::CLASS,
        OutlineKind::Struct => SymbolKind::STRUCT,
        OutlineKind::Interface => SymbolKind::INTERFACE,
        OutlineKind::Enum => SymbolKind::ENUM,
        OutlineKind::EnumMember => SymbolKind::ENUM_MEMBER,
        OutlineKind::Function | OutlineKind::Macro => SymbolKind::FUNCTION,
        OutlineKind::Method => SymbolKind::METHOD,
        OutlineKind::Constructor => SymbolKind::CONSTRUCTOR,
        OutlineKind::Field => SymbolKind::FIELD,
        OutlineKind::Property => SymbolKind::PROPERTY,
        OutlineKind::Constant => SymbolKind::CONSTANT,
        OutlineKind::Event => SymbolKind::EVENT,
    }
}
