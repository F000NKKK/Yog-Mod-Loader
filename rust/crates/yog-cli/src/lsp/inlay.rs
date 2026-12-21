//! Standard LSP inlay hints; the typed analyzer owns their contents.

use lsp_types::{InlayHint, InlayHintKind, InlayHintLabel, Range, Url};

use super::document;

pub(super) fn hints(
    uri: &Url,
    text: &str,
    visible: Range,
    opened: &crate::script::OpenSources<'_>,
) -> Option<Vec<InlayHint>> {
    let path = uri.to_file_path().ok()?;
    let from = document::offset(text, visible.start)?;
    let to = document::offset(text, visible.end)?;
    if from > to {
        return None;
    }
    Some(
        crate::script::inferred_type_hints(path.to_str()?, text, opened)
            .into_iter()
            .filter_map(|hint| {
                let offset = hint.span.end as usize;
                if offset < from || offset > to {
                    return None;
                }
                let position = document::range(text, hint.span.end, hint.span.end)?.start;
                Some(InlayHint {
                    position,
                    label: InlayHintLabel::String(format!(": {}", hint.ty)),
                    kind: Some(InlayHintKind::TYPE),
                    text_edits: None,
                    tooltip: None,
                    padding_left: Some(false),
                    padding_right: Some(false),
                    data: None,
                })
            })
            .collect(),
    )
}
