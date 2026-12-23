//! Standard LSP inlay hints; the typed analyzer owns their contents.

use lsp_types::{InlayHint, InlayHintKind, InlayHintLabel, Range, Uri};

use super::document;

pub(super) fn hints(
    uri: &Uri,
    text: &str,
    visible: Range,
    opened: &crate::script::OpenSources<'_>,
    cache: Option<&crate::script::ProjectCache>,
) -> Option<Vec<InlayHint>> {
    let path = super::uri::file_path(uri)?;
    let from = document::offset(text, visible.start)?;
    let to = document::offset(text, visible.end)?;
    if from > to {
        return None;
    }
    let hints = crate::script::inlay_hints(path.to_str()?, text, opened, cache);
    let at = |offset: u32, label: String, kind: InlayHintKind, padding_right| {
        if (offset as usize) < from || (offset as usize) > to {
            return None;
        }
        let position = document::range(text, offset, offset)?.start;
        Some(InlayHint {
            position,
            label: InlayHintLabel::String(label),
            kind: Some(kind),
            text_edits: None,
            tooltip: None,
            padding_left: Some(false),
            padding_right: Some(padding_right),
            data: None,
        })
    };
    let mut result: Vec<_> = hints
        .types
        .into_iter()
        .filter_map(|hint| {
            at(
                hint.span.end,
                format!(": {}", hint.ty),
                InlayHintKind::TYPE,
                false,
            )
        })
        .chain(hints.parameters.into_iter().filter_map(|hint| {
            at(
                hint.span.start,
                format!("{}:", hint.name),
                InlayHintKind::PARAMETER,
                true,
            )
        }))
        .collect();
    result.sort_by_key(|hint| (hint.position.line, hint.position.character));
    Some(result)
}
