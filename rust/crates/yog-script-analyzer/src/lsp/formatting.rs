//! LSP text edits from the language formatter.

use lsp_types::{FormattingOptions, Position, Range, TextEdit, Uri};

use super::document::{offset, range};

pub(super) fn edits(
    uri: &Uri,
    text: &str,
    options: &FormattingOptions,
    selection: Option<Range>,
) -> Option<Vec<TextEdit>> {
    let path = super::uri::file_path(uri)?;
    let path = path.to_str()?;
    let (from, to) = match selection {
        Some(selection) => (offset(text, selection.start)?, offset(text, selection.end)?),
        None => (0, text.len()),
    };
    let original = text.get(from..to)?;
    let formatted = yog_script_analyze::format_source(
        path,
        text,
        options.tab_size as usize,
        options.insert_spaces,
        Some(from..to),
    )?;
    // The formatter may only edit gaps completely contained in the
    // requested range. Never send text outside the selected source.
    let replacement = formatted
        .strip_prefix(&text[..from])?
        .strip_suffix(&text[to..])?;
    if replacement == original {
        return Some(Vec::new());
    }
    Some(vec![TextEdit::new(
        range(text, u32::try_from(from).ok()?, u32::try_from(to).ok()?)?,
        replacement.to_owned(),
    )])
}

/// LSP on-type formatting is intentionally limited to a typed closing brace.
pub(super) fn on_type(
    uri: &Uri,
    text: &str,
    options: &FormattingOptions,
    position: Position,
    trigger: &str,
) -> Option<Vec<TextEdit>> {
    if trigger != "}" {
        return None;
    }
    let path = super::uri::file_path(uri)?;
    let after = offset(text, position)?;
    let matched = yog_script_analyze::formatting_brace_range(path.to_str()?, text, after)?;
    let selection = range(
        text,
        matched.start.try_into().ok()?,
        matched.end.try_into().ok()?,
    )?;
    edits(uri, text, options, Some(selection))
}
