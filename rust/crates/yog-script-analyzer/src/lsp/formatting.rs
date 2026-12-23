//! LSP text edits from the language formatter.

use lsp_types::{FormattingOptions, Position, Range, TextEdit, Uri};

use super::document::{offset, range};
use crate::script::{OpenSources, ProjectCache};

pub(super) fn edits(
    uri: &Uri,
    text: &str,
    options: &FormattingOptions,
    selection: Option<Range>,
    opened: &OpenSources<'_>,
    cache: &ProjectCache,
) -> Option<Vec<TextEdit>> {
    let path = super::uri::file_path(uri)?;
    let path_str = path.to_str()?;
    let (from, to) = match selection {
        Some(selection) => (offset(text, selection.start)?, offset(text, selection.end)?),
        None => (0, text.len()),
    };
    let original = text.get(from..to)?;
    let ordinary = if text.contains('[')
        && yog_ids::Format::of_path(&path) == Some(yog_ids::Format::Script)
        && let Some(root) = crate::script::mod_root(&path)
    {
        let relative = crate::shown_path(root, &path);
        let snapshot = cache.snapshot(root, opened, Some((&relative, text)));
        snapshot
            .project
            .formatting_attributes(path_str, &relative, text)
    } else {
        Vec::new()
    };
    let formatted = yog_script_analyze::format_source_with_attributes(
        path_str,
        text,
        options.tab_size as usize,
        options.insert_spaces,
        Some(from..to),
        &ordinary,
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
    opened: &OpenSources<'_>,
    cache: &ProjectCache,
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
    let mut result = edits(uri, text, options, Some(selection), opened, cache)?;
    if let Some(edit) = result.first_mut() {
        // Range rendering may add whitespace to the zero-width gap after
        // the closing brace. That gap belongs to the surrounding code, not
        // this block: leave the original suffix exactly as typed.
        edit.new_text.truncate(edit.new_text.trim_end().len());
        if text.get(matched)? == edit.new_text {
            result.clear();
        }
    }
    Some(result)
}
