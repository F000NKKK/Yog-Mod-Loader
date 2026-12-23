//! Find resolved references in a single immutable project snapshot.

use std::path::Path;

use yog_script_analyze::{Env, SemanticKind, SemanticToken, token::Span};

use super::{OpenSources, ProjectCache, ScriptLocation, ScriptLocations, cache, mod_root};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Identity {
    pub(super) source: usize,
    pub(super) span: Span,
}

pub(super) fn target_of(
    source: usize,
    token: &SemanticToken,
    sources: &[(String, String)],
) -> Option<Identity> {
    if let Some(span) = token.definition {
        return Some(Identity { source, span });
    }
    let external = token.project_definition.as_ref()?;
    // Env::others excludes precisely this source, keeping its original order.
    let index = external.source + usize::from(external.source >= source);
    let text = &sources.get(index)?.1;
    let spelling = text.get(external.span.start as usize..external.span.end as usize)?;
    if spelling != external.spelling && spelling.strip_prefix('@') != Some(&external.spelling) {
        return None;
    }
    Some(Identity {
        source: index,
        span: external.span,
    })
}

pub(super) fn hit_at(tokens: &[SemanticToken], offset: usize) -> Option<&SemanticToken> {
    tokens
        .iter()
        .find(|t| (t.span.start as usize..t.span.end as usize).contains(&offset))
        .or_else(|| tokens.iter().find(|t| t.span.end as usize == offset))
}

/// All currently resolved references, optionally including their declaration.
/// Unsaved overlays take precedence over disk; one declaration index is shared
/// across the separate source checks. A local binding never needs a project scan.
pub(crate) fn references(
    path: &str,
    text: &str,
    offset: usize,
    include_declaration: bool,
    opened: &OpenSources<'_>,
    cached: Option<&ProjectCache>,
) -> Vec<ScriptLocation> {
    if let Some(root) = mod_root(Path::new(path)) {
        let relative = crate::shown_path(root, Path::new(path));
        let snapshot = cache::snapshot(root, opened, Some((&relative, text)), cached);
        let sources = &snapshot.sources;
        let Some(source) = sources.iter().position(|(name, _)| *name == relative) else {
            return Vec::new();
        };
        let project = &snapshot.project;
        let mut locations = std::collections::HashMap::new();
        search(
            sources,
            source,
            offset,
            include_declaration,
            |i| {
                let path = root.join(&sources[i].0);
                project
                    .highlight(&path.to_string_lossy(), &sources[i].0, &sources[i].1)
                    .1
            },
            |i, span| {
                locations
                    .entry(i)
                    .or_insert_with(|| ScriptLocations::new(root, &sources[i].0, &sources[i].1))
                    .as_ref()?
                    .locate_span(span)
            },
        )
    } else {
        let sources = vec![(path.to_owned(), text.to_owned())];
        let locations = ScriptLocations::for_path(path.to_owned(), text);
        search(
            &sources,
            0,
            offset,
            include_declaration,
            |_| yog_script_analyze::semantic_tokens(path, text, Env::default()),
            |_, span| locations.locate_span(span),
        )
    }
}

fn project_symbol(kind: SemanticKind) -> bool {
    matches!(
        kind,
        SemanticKind::Method
            | SemanticKind::Decorator
            | SemanticKind::Type
            | SemanticKind::Enum
            | SemanticKind::EnumVariant
            | SemanticKind::Property
            | SemanticKind::Parameter
    )
}

/// CodeLens counts every eligible declaration with a single project scan.
/// Unlike repeatedly calling references per declaration, this is linear in
/// the number of source checks. The declaration itself is excluded.
pub(crate) fn reference_counts(
    path: &str,
    text: &str,
    opened: &OpenSources<'_>,
    cached: Option<&ProjectCache>,
    cancelled: &dyn Fn() -> bool,
) -> Vec<(Span, usize)> {
    if let Some(root) = mod_root(Path::new(path)) {
        let relative = crate::shown_path(root, Path::new(path));
        let snapshot = cache::snapshot(root, opened, Some((&relative, text)), cached);
        let sources = &snapshot.sources;
        let Some(source) = sources.iter().position(|(name, _)| *name == relative) else {
            return Vec::new();
        };
        let project = &snapshot.project;
        count(sources, source, cancelled, |i| {
            let path = root.join(&sources[i].0);
            project
                .highlight(&path.to_string_lossy(), &sources[i].0, &sources[i].1)
                .1
        })
    } else {
        let sources = vec![(path.to_owned(), text.to_owned())];
        count(&sources, 0, cancelled, |_| {
            yog_script_analyze::semantic_tokens(path, text, Env::default())
        })
    }
}

fn count(
    sources: &[(String, String)],
    source: usize,
    cancelled: &dyn Fn() -> bool,
    analyze: impl Fn(usize) -> Vec<SemanticToken>,
) -> Vec<(Span, usize)> {
    if cancelled() {
        return Vec::new();
    }
    let current = analyze(source);
    let mut counts: std::collections::BTreeMap<(u32, u32), usize> = current
        .iter()
        .filter(|t| {
            t.is_declaration
                && t.kind != SemanticKind::Parameter
                && (project_symbol(t.kind) || t.kind == SemanticKind::Macro)
        })
        .map(|t| ((t.span.start, t.span.end), 0))
        .collect();
    if counts.is_empty() {
        return Vec::new();
    }
    for i in 0..sources.len() {
        if cancelled() {
            return Vec::new();
        }
        let elsewhere;
        let tokens = if i == source {
            &current
        } else {
            elsewhere = analyze(i);
            &elsewhere
        };
        for token in tokens {
            if let Some(target) = target_of(i, token, sources)
                && target.source == source
                && let Some(n) = counts.get_mut(&(target.span.start, target.span.end))
            {
                *n += 1;
            }
        }
    }
    counts
        .into_iter()
        .map(|((start, end), count)| (Span { start, end }, count))
        .collect()
}

fn search(
    sources: &[(String, String)],
    source: usize,
    offset: usize,
    include_declaration: bool,
    analyze: impl Fn(usize) -> Vec<SemanticToken>,
    mut location: impl FnMut(usize, Span) -> Option<ScriptLocation>,
) -> Vec<ScriptLocation> {
    let current = analyze(source);
    let Some(hit) = hit_at(&current, offset) else {
        return Vec::new();
    };
    let Some(target) = target_of(source, hit, sources).or_else(|| {
        hit.is_declaration.then_some(Identity {
            source,
            span: hit.span,
        })
    }) else {
        return Vec::new();
    };
    // Only kinds with project-resolved identities may cross documents.
    let project_wide = project_symbol(hit.kind);
    let mut matches = Vec::new();
    if include_declaration {
        matches.push(target);
    }
    for i in 0..sources.len() {
        if i != source && !project_wide {
            continue;
        }
        let elsewhere;
        let tokens = if i == source {
            &current
        } else {
            elsewhere = analyze(i);
            &elsewhere
        };
        for token in tokens {
            if target_of(i, token, sources) == Some(target) {
                matches.push(Identity {
                    source: i,
                    span: token.span,
                });
            }
        }
    }
    let mut result: Vec<_> = matches
        .into_iter()
        .filter_map(|m| location(m.source, m.span))
        .collect();
    result.sort_by(|a, b| {
        (&a.path, a.line, a.column, a.end_column).cmp(&(&b.path, b.line, b.column, b.end_column))
    });
    result.dedup_by(|a, b| {
        (&a.path, a.line, a.column, a.end_column) == (&b.path, b.line, b.column, b.end_column)
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lexical_references_do_not_merge_same_named_parameters() {
        let path = std::env::temp_dir().join("not-written-reference.ys");
        let text = "i32 One(i32 value) => value;\ni32 Two(i32 value) => value;";
        let first = references(path.to_str().unwrap(), text, 13, true, &[], None);
        assert_eq!(first.len(), 2);
        assert!(first.iter().all(|r| r.line == 1));
        assert_eq!(
            references(path.to_str().unwrap(), text, 13, false, &[], None).len(),
            1
        );
    }

    #[test]
    fn macro_references_count_authored_calls_not_the_expansion() {
        let path = std::env::temp_dir().join("not-written-macro-reference.ys");
        let path = path.to_str().unwrap();
        let text = "macro Twice { ($x:expr) => { $x + $x }; }\ni32 A() => Twice!(1);\ni32 B() => Twice!(2);";
        let declaration = text.find("Twice").unwrap();
        let call = text.rfind("Twice").unwrap();
        assert_eq!(references(path, text, call, false, &[], None).len(), 2);
        assert_eq!(
            references(path, text, declaration, true, &[], None).len(),
            3
        );
        let counts = reference_counts(path, text, &[], None, &|| false);
        assert!(
            counts
                .iter()
                .any(|(span, count)| span.start as usize == declaration && *count == 2)
        );
    }

    #[test]
    fn an_unreferenced_declaration_is_not_an_unresolved_use() {
        let path = std::env::temp_dir().join("not-written-declaration.ys");
        let path = path.to_str().unwrap();
        let text = "i32 Unused() => 0;\ni32 Broken() => Missing;";
        let declaration = text.find("Unused").unwrap();
        assert_eq!(
            references(path, text, declaration, true, &[], None).len(),
            1
        );
        assert!(references(path, text, declaration, false, &[], None).is_empty());
        assert!(references(path, text, text.find("Missing").unwrap(), true, &[], None).is_empty());
    }
}
