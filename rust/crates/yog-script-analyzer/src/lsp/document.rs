//! Navigation and documentation in the analyzer's unsaved source.

use std::path::Path;

use lsp_types::{
    CodeLens, Command, DocumentHighlight, Hover, HoverContents, Location, MarkupContent,
    MarkupKind, Position, Range, Uri,
};
use yog_script_analyze::SemanticToken;

use crate::script::ScriptLocation;

pub(super) fn hover(
    uri: &Uri,
    text: &str,
    position: Position,
    opened: &crate::script::OpenSources<'_>,
    cache: Option<&crate::script::ProjectCache>,
) -> Option<Hover> {
    let (hit, _, local) = symbol(uri, text, position, opened, cache)?;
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
    uri: &Uri,
    text: &str,
    position: Position,
    opened: &crate::script::OpenSources<'_>,
    cache: Option<&crate::script::ProjectCache>,
) -> Option<Location> {
    let (hit, project, _) = symbol(uri, text, position, opened, cache)?;
    target_location(uri, text, &hit, project.as_ref())
}

pub(super) fn type_definition(
    uri: &Uri,
    text: &str,
    position: Position,
    opened: &crate::script::OpenSources<'_>,
) -> Option<Location> {
    let path = super::uri::file_path(uri)?;
    let target =
        crate::script::type_definition(path.to_str()?, text, offset(text, position)?, opened)?;
    script_location(&target)
}

pub(super) fn type_implementations(
    uri: &Uri,
    text: &str,
    position: Position,
    opened: &crate::script::OpenSources<'_>,
) -> Option<Vec<Location>> {
    let path = super::uri::file_path(uri)?;
    Some(
        crate::script::type_implementations(path.to_str()?, text, offset(text, position)?, opened)
            .iter()
            .filter_map(script_location)
            .collect(),
    )
}

pub(super) fn folding_ranges(text: &str) -> Vec<lsp_types::FoldingRange> {
    yog_script_analyze::folding_ranges("editor.ys", text)
        .into_iter()
        .filter_map(|span| {
            let at = range(text, span.start, span.end)?;
            Some(lsp_types::FoldingRange {
                start_line: at.start.line,
                start_character: Some(at.start.character),
                end_line: at.end.line,
                end_character: Some(at.end.character),
                kind: None,
                collapsed_text: None,
            })
        })
        .collect()
}

fn script_location(target: &ScriptLocation) -> Option<Location> {
    let uri = super::uri::file_uri(Path::new(&target.path))?;
    let start = Position::new(target.line.checked_sub(1)?, target.column.checked_sub(1)?);
    let end = Position::new(start.line, target.end_column.checked_sub(1)?);
    Some(Location::new(uri, Range::new(start, end)))
}

fn target_location(
    uri: &Uri,
    text: &str,
    hit: &SemanticToken,
    project: Option<&ScriptLocation>,
) -> Option<Location> {
    if let Some(target) = hit.definition {
        return Some(Location::new(
            uri.clone(),
            range(text, target.start, target.end)?,
        ));
    }
    let project = project?;
    let uri = super::uri::file_uri(Path::new(&project.path))?;
    let start = Position::new(project.line.checked_sub(1)?, project.column.checked_sub(1)?);
    Some(Location::new(
        uri,
        Range::new(
            start,
            Position::new(start.line, project.end_column.checked_sub(1)?),
        ),
    ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeclarationIdentity<'a> {
    Local(yog_script_analyze::token::Span),
    External(&'a str, u32, u32, u32),
}

fn identity<'a>(
    name: &SemanticToken,
    project: Option<&'a ScriptLocation>,
) -> Option<DeclarationIdentity<'a>> {
    if let Some(span) = name.definition {
        return Some(DeclarationIdentity::Local(span));
    }
    let project = project?;
    Some(DeclarationIdentity::External(
        &project.path,
        project.line,
        project.column,
        project.end_column,
    ))
}

/// Only highlight names pointing at the exact same resolved declaration.
/// The declaration itself is included when that target lies in this file.
/// Unresolved names and coincidentally identical spellings are not matches.
pub(super) fn highlights(
    uri: &Uri,
    text: &str,
    position: Position,
    opened: &crate::script::OpenSources<'_>,
    cache: Option<&crate::script::ProjectCache>,
) -> Option<Vec<DocumentHighlight>> {
    let path = super::uri::file_path(uri)?;
    let cursor = offset(text, position)?;
    let (_, names) = crate::script::highlight_text_cached(path.to_str()?, text, opened, cache);
    let Some((hit, project)) = names
        .iter()
        .find(|(name, _)| (name.span.start as usize..name.span.end as usize).contains(&cursor))
    else {
        return Some(Vec::new());
    };
    let target = identity(hit, project.as_ref()).or_else(|| {
        // A written declaration with no outgoing definition link can be
        // identified by an incoming resolved reference, not its spelling.
        let local = DeclarationIdentity::Local(hit.span);
        names
            .iter()
            .any(|(name, external)| identity(name, external.as_ref()) == Some(local))
            .then_some(local)
    });
    let Some(target) = target else {
        return Some(Vec::new());
    };
    Some(
        names
            .iter()
            .filter_map(|(name, external)| {
                let is_declaration = target == DeclarationIdentity::Local(name.span);
                let is_reference = identity(name, external.as_ref()) == Some(target);
                if !is_declaration && !is_reference {
                    return None;
                }
                Some(DocumentHighlight {
                    range: range(text, name.span.start, name.span.end)?,
                    kind: None,
                })
            })
            .collect(),
    )
}

pub(super) fn code_lenses(
    uri: &Uri,
    text: &str,
    opened: &crate::script::OpenSources<'_>,
    cache: Option<&crate::script::ProjectCache>,
    cancelled: impl Fn() -> bool,
) -> Option<Vec<CodeLens>> {
    let path = super::uri::file_path(uri)?;
    Some(
        crate::script::reference_counts(path.to_str()?, text, opened, cache, &cancelled)
            .into_iter()
            .filter_map(|(span, count)| {
                Some(CodeLens {
                    range: range(text, span.start, span.end)?,
                    command: Some(Command {
                        title: format!("References: {count}"),
                        command: "substrate.findReferences".to_owned(),
                        arguments: Some(vec![serde_json::json!(count)]),
                    }),
                    data: None,
                })
            })
            .collect(),
    )
}

pub(super) fn references(
    uri: &Uri,
    text: &str,
    position: Position,
    include_declaration: bool,
    opened: &crate::script::OpenSources<'_>,
    cache: Option<&crate::script::ProjectCache>,
) -> Option<Vec<Location>> {
    let path = super::uri::file_path(uri)?;
    let offset = offset(text, position)?;
    Some(
        crate::script::references(
            path.to_str()?,
            text,
            offset,
            include_declaration,
            opened,
            cache,
        )
        .into_iter()
        .filter_map(|item| {
            let uri = super::uri::file_uri(Path::new(&item.path))?;
            let start = Position::new(item.line.checked_sub(1)?, item.column.checked_sub(1)?);
            Some(Location::new(
                uri,
                Range::new(
                    start,
                    Position::new(start.line, item.end_column.checked_sub(1)?),
                ),
            ))
        })
        .collect(),
    )
}

fn symbol(
    uri: &Uri,
    text: &str,
    position: Position,
    opened: &crate::script::OpenSources<'_>,
    cache: Option<&crate::script::ProjectCache>,
) -> Option<(SemanticToken, Option<ScriptLocation>, Option<SemanticToken>)> {
    let path = super::uri::file_path(uri)?;
    let offset = offset(text, position)?;
    let (_, mut names) = crate::script::highlight_text_cached(path.to_str()?, text, opened, cache);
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
    fn highlights_follow_resolved_bindings_not_spelling() {
        let uri = crate::lsp::uri::file_uri(std::env::temp_dir().join("not-written-highlight.ys"))
            .unwrap();
        let text = "i32 One(i32 value) => value;\ni32 Two(i32 value) => value;";
        let first = highlights(&uri, text, Position::new(0, 12), &[], None).unwrap();
        assert_eq!(first.len(), 2);
        assert!(first.iter().all(|item| item.range.start.line == 0));
        let second = highlights(&uri, text, Position::new(1, 23), &[], None).unwrap();
        assert_eq!(second.len(), 2);
        assert!(second.iter().all(|item| item.range.start.line == 1));
        assert!(
            highlights(&uri, text, Position::new(0, 19), &[], None)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn highlights_distinguish_overload_targets() {
        let uri = crate::lsp::uri::file_uri(std::env::temp_dir().join("not-written-overloads.ys"))
            .unwrap();
        let text = "i32 Add(i32 a) => a;\ni32 Add(i32 a, i32 b) => a+b;\ni32 One() => Add(1);\ni32 Two() => Add(2, 3);";
        let result = highlights(&uri, text, Position::new(2, 14), &[], None).unwrap();
        assert_eq!(
            result
                .iter()
                .map(|item| item.range.start.line)
                .collect::<Vec<_>>(),
            vec![0, 2]
        );
    }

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
