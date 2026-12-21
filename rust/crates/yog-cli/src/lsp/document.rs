//! Navigation and documentation in the analyzer's unsaved source.

use std::path::Path;

use lsp_types::{Hover, HoverContents, Location, MarkupContent, MarkupKind, Position, Range, Url};
use yog_script_analyze::SemanticToken;

use crate::script::ScriptLocation;

pub(super) fn hover(
    uri: &Url,
    text: &str,
    position: Position,
    opened: &crate::script::OpenSources<'_>,
) -> Option<Hover> {
    let (hit, _, local) = symbol(uri, text, position, opened)?;
    let own = hit.documentation.as_ref();
    let docs = own.or_else(|| local.as_ref()?.documentation.as_ref());
    let signature = hit
        .signature
        .as_ref()
        .or_else(|| local.as_ref()?.signature.as_ref());
    if docs.is_none() && signature.is_none() {
        return None;
    }
    let mut value = String::new();
    if let Some(signature) = signature {
        value.push_str("```yog-script\n");
        value.push_str(signature);
        value.push_str("\n```\n\n");
    }
    if let Some(docs) = docs {
        value.push_str(docs);
    }
    Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value,
        }),
        range: range(text, hit.span.start, hit.span.end),
    })
}

pub(super) fn definition(
    uri: &Url,
    text: &str,
    position: Position,
    opened: &crate::script::OpenSources<'_>,
) -> Option<Location> {
    let (hit, project, _) = symbol(uri, text, position, opened)?;
    if let Some(target) = hit.definition {
        return Some(Location::new(
            uri.clone(),
            range(text, target.start, target.end)?,
        ));
    }
    let project = project?;
    let uri = Url::from_file_path(Path::new(&project.path)).ok()?;
    let start = Position::new(project.line.checked_sub(1)?, project.column.checked_sub(1)?);
    Some(Location::new(
        uri,
        Range::new(
            start,
            Position::new(start.line, project.end_column.checked_sub(1)?),
        ),
    ))
}

fn symbol(
    uri: &Url,
    text: &str,
    position: Position,
    opened: &crate::script::OpenSources<'_>,
) -> Option<(SemanticToken, Option<ScriptLocation>, Option<SemanticToken>)> {
    let path = uri.to_file_path().ok()?;
    let offset = offset(text, position)?;
    let (_, mut names) = crate::script::highlight_text(path.to_str()?, text, opened);
    let at = names.iter().position(|(name, _)| {
        (name.span.start as usize..name.span.end as usize).contains(&offset)
    })?;
    let (hit, project) = names.swap_remove(at);
    let declaration = hit.definition.and_then(|span| {
        names
            .into_iter()
            .find(|(name, _)| name.span == span)
            .map(|(name, _)| name)
    });
    Some((hit, project, declaration))
}

pub(super) fn offset(text: &str, position: Position) -> Option<usize> {
    let mut base = 0;
    for _ in 0..position.line {
        base += text.get(base..)?.find('\n')? + 1;
    }
    let mut line = text.get(base..)?.split('\n').next()?;
    line = line.strip_suffix('\r').unwrap_or(line);
    let mut units = 0;
    for (byte, ch) in line.char_indices() {
        if units == position.character {
            return Some(base + byte);
        }
        units += ch.len_utf16() as u32;
        if units > position.character {
            return None;
        }
    }
    (units == position.character).then_some(base + line.len())
}

pub(super) fn range(text: &str, start: u32, end: u32) -> Option<Range> {
    Some(Range::new(position(text, start)?, position(text, end)?))
}

fn position(text: &str, offset: u32) -> Option<Position> {
    let prefix = text.get(..offset as usize)?;
    let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32;
    let tail = prefix.rsplit('\n').next()?;
    Some(Position::new(line, tail.encode_utf16().count() as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_reject_surrogate_halves_and_the_carriage_return() {
        let text = "a💡b\r\nα";
        assert_eq!(offset(text, Position::new(0, 3)), Some(5));
        assert_eq!(offset(text, Position::new(0, 2)), None);
        assert_eq!(offset(text, Position::new(0, 5)), None);
        assert_eq!(offset(text, Position::new(1, 0)), Some(8));
        assert_eq!(
            range(text, 5, 6),
            Some(Range::new(Position::new(0, 3), Position::new(0, 4)))
        );
    }
}
