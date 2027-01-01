//! Project-aware Yog Script analysis shared by the language server and build
//! tools. Open buffers override disk contents in immutable project snapshots.

mod cache;
#[cfg(feature = "lsp")]
pub(crate) mod call_hierarchy;
mod game_indexes;
pub(crate) use cache::ProjectCache;
pub mod jvm;
#[cfg(feature = "lsp")]
mod references;
#[cfg(feature = "lsp")]
mod rename;
#[cfg(feature = "lsp")]
mod type_hierarchy;
#[cfg(feature = "lsp")]
pub(crate) use references::{reference_counts, references};
#[cfg(feature = "lsp")]
pub(crate) use rename::{
    BaseMove, FileRefactor, ProjectEdit, prepare_project_rename, pull_base_member, rename_project,
};
#[cfg(feature = "lsp")]
pub(crate) use type_hierarchy::{HierarchyLocation, HierarchySnapshot, LocatedHierarchy};

use cache::ObservedFiles;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use yog_script_analyze::EditorAnalysis;

use yog_ids::Format;

/// Where a mod's code is: its scripts beside its Rust.
pub const SOURCES: &str = "src";
use yog_ids::file::MANIFEST;

/// What every source of a mod's Yog Script is checked with, read once:
/// what its `yog.toml` says it does (sending to the server), its files (for
/// `include_str!`), and every `.ys` source's declarations (the generated
/// ones too) — the types each source reaches of the others.
pub struct ScriptProject {
    to_server: bool,
    files: ObservedFiles,
    analyses: Mutex<HashMap<String, CachedAnalysis>>,
    game_indexes: Arc<game_indexes::GameIndexes>,
    decls: Vec<(String, Arc<Vec<yog_script_analyze::ast::Decl>>)>,
}

#[derive(Clone)]
struct CachedAnalysis {
    path: String,
    text: String,
    value: Arc<OnceLock<EditorAnalysis>>,
    game: Option<Arc<yog_script_analyze::index::ClassIndex>>,
    target: Option<&'static str>,
}

/// Unsaved documents (absolute path and current text) in a server session.
pub type OpenSources<'a> = [(PathBuf, &'a str)];

pub(crate) fn project_sources(root: &Path, opened: &OpenSources<'_>) -> Vec<(String, String)> {
    let mut sources = jvm::sources(root).unwrap_or_default();
    if let Ok(imports) = yog_script_build::native::ProjectImports::read_manifest(root) {
        sources.extend(imports.editor_sources());
    }
    for (path, text) in opened {
        if Format::of_path(path) != Some(Format::Script)
            || mod_root(path) != Some(root)
            || !(path.starts_with(root.join(SOURCES))
                || path.starts_with(root.join(yog_ids::project::GENERATED)))
        {
            continue;
        }
        let name = crate::shown_path(root, path);
        if let Some((_, source)) = sources.iter_mut().find(|(other, _)| *other == name) {
            *source = (*text).to_owned();
        } else {
            sources.push((name, (*text).to_owned()));
        }
    }
    sources
}

impl ScriptProject {
    #[cfg(feature = "lsp")]
    pub(crate) fn with_opened(root: &Path, opened: &OpenSources<'_>) -> Self {
        Self::from_sources(root, &project_sources(root, opened))
    }

    #[cfg(feature = "lsp")]
    pub(crate) fn diagnostics(
        &self,
        path: &str,
        relative: &str,
        text: &str,
    ) -> Vec<yog_data::Diagnostic> {
        self.editor_analysis(path, relative, text).diagnostics
    }

    fn editor_analysis(&self, path: &str, relative: &str, text: &str) -> EditorAnalysis {
        let target = self.game_target(path, relative, text);
        let game = target.and_then(|version| self.game_indexes.get(version));
        let check = || {
            let others = self.other_declarations(relative);
            yog_script_analyze::editor_analysis(
                path,
                text,
                yog_script_analyze::Env {
                    game: game.as_deref(),
                    files: Some(&self.files),
                    to_server: self.to_server,
                    others: &others,
                    ..Default::default()
                },
            )
        };
        let Ok(mut entries) = self.analyses.lock() else {
            return check();
        };
        let entry = entries
            .entry(relative.to_owned())
            .or_insert_with(|| CachedAnalysis {
                path: path.to_owned(),
                text: text.to_owned(),
                value: Arc::new(OnceLock::new()),
                game: game.clone(),
                target,
            });
        if entry.path != path || entry.text != text || !game_indexes::same_index(&entry.game, &game)
        {
            *entry = CachedAnalysis {
                path: path.to_owned(),
                text: text.to_owned(),
                value: Arc::new(OnceLock::new()),
                game: game.clone(),
                target,
            };
        }
        let value = Arc::clone(&entry.value);
        drop(entries);
        value.get_or_init(check).clone()
    }

    fn game_target(&self, path: &str, relative: &str, text: &str) -> Option<&'static str> {
        if !yog_script_analyze::is_nanites(path) {
            return None;
        }
        let cached = self.analyses.lock().ok().and_then(|entries| {
            entries
                .get(relative)
                .filter(|entry| entry.path == path && entry.text == text)
                .map(|entry| entry.target)
        });
        cached.unwrap_or_else(|| game_indexes::exact_target(path, text))
    }

    /// The JVM mod builder has no external procedural macro library. Only
    /// consider actual resolver-proven ordinary attribute spans, and remain
    /// conservative if this source set declares a procedural macro marker.
    #[cfg(feature = "lsp")]
    pub(crate) fn formatting_attributes(
        &self,
        path: &str,
        relative: &str,
        text: &str,
    ) -> Vec<yog_script_analyze::token::Span> {
        if self
            .decls
            .iter()
            .any(|(_, decls)| yog_script_analyze::has_procedural_markers(decls))
        {
            return Vec::new();
        }
        self.editor_analysis(path, relative, text)
            .tokens
            .into_iter()
            .filter(|token| {
                token.kind == yog_script_analyze::SemanticKind::Decorator && !token.is_declaration
            })
            .map(|token| token.span)
            .collect()
    }

    /// The project of the mod at `root`.
    pub fn read(root: &Path) -> Self {
        Self::from_sources(root, &project_sources(root, &[]))
    }

    /// An explicit source partition, for example the JVM side of a mixed build.
    pub fn from_sources(root: &Path, sources: &[(String, String)]) -> Self {
        Self::from_sources_reusing(root, sources, None)
    }

    fn from_sources_reusing(
        root: &Path,
        sources: &[(String, String)],
        previous: Option<&cache::ProjectSnapshot>,
    ) -> Self {
        let to_server = std::fs::read_to_string(root.join(MANIFEST))
            .ok()
            .and_then(|text| {
                yog_data::schema::from_toml::<yog_formats::manifest::ManifestFile>(&text).ok()
            })
            .is_some_and(|manifest| {
                manifest
                    .value
                    .network
                    .is_some_and(|network| network.to_server)
            });
        let files = ObservedFiles::new(root);
        let env = yog_script_analyze::Env {
            files: Some(&files),
            to_server,
            ..Default::default()
        };
        let decls: Vec<_> = sources
            .iter()
            .map(|(name, text)| {
                let reused = previous.and_then(|old| {
                    if old.project.files.has_reads_from(name) {
                        return None;
                    }
                    let (index, _) = old
                        .sources
                        .iter()
                        .enumerate()
                        .find(|(_, (old_name, old_text))| old_name == name && old_text == text)?;
                    old.project
                        .decls
                        .get(index)
                        .map(|(_, decls)| Arc::clone(decls))
                });
                (
                    name.clone(),
                    reused.unwrap_or_else(|| {
                        Arc::new(yog_script_analyze::declarations(name, text, env))
                    }),
                )
            })
            .collect();
        // Changes outside any declaration (e.g. trailing comments) cannot
        // change a sibling's binding. Exact AST equality and no observed
        // external files are required; changed source text still misses its
        // own cache entry, and any change to declaration spans invalidates all.
        let analyses = previous
            .filter(|old| old.project.decls == decls)
            .and_then(|old| {
                let ready: HashMap<_, _> = old
                    .project
                    .analyses
                    .lock()
                    .ok()?
                    .iter()
                    .filter(|(_, entry)| entry.value.get().is_some())
                    .map(|(name, entry)| (name.clone(), entry.clone()))
                    .collect();
                // Check after selecting completed entries. In-flight checks may
                // still discover include_str inputs; never inherit those cells.
                old.project.files.no_reads().then_some(ready)
            })
            .unwrap_or_default();
        ScriptProject {
            to_server,
            files,
            decls,
            analyses: Mutex::new(analyses),
            game_indexes: previous.map_or_else(
                || Arc::new(game_indexes::GameIndexes::default()),
                |old| Arc::clone(&old.project.game_indexes),
            ),
        }
    }

    fn other_declarations(&self, name: &str) -> Vec<&[yog_script_analyze::ast::Decl]> {
        self.decls
            .iter()
            .filter(|(other, _)| other != name)
            .map(|(_, d)| d.as_slice())
            .collect()
    }

    fn highlight(
        &self,
        path: &str,
        relative: &str,
        text: &str,
    ) -> (
        Vec<yog_data::Diagnostic>,
        Vec<yog_script_analyze::SemanticToken>,
    ) {
        let analysis = self.editor_analysis(path, relative, text);
        (analysis.diagnostics, analysis.tokens)
    }

    /// Source `name`'s `text` checked in the project, its content files
    /// (`content`: each (kind, id)) known when they are.
    pub fn check(
        &self,
        name: &str,
        text: &str,
        content: Option<&[(String, String)]>,
    ) -> Vec<yog_data::Diagnostic> {
        let others = self.other_declarations(name);
        let project = yog_script_build::Project {
            to_server: self.to_server,
            files: Some(&self.files),
            content,
            others: &others,
            ..Default::default()
        };
        yog_script_build::check_source_using(name, text, yog_script_build::index::load, project)
    }
}

#[derive(Debug, yog_data::Schema)]
/// A resolved source declaration, using one-based UTF-16 columns.
pub struct ScriptLocation {
    /// Absolute source file path.
    pub path: String,
    /// One-based line number.
    pub line: u32,
    /// One-based UTF-16 column of the declaration start.
    pub column: u32,
    /// One-based exclusive UTF-16 column of the declaration end.
    pub end_column: u32,
    /// Original source line for a location preview.
    pub line_text: String,
}

/// Diagnostics and semantic tokens, each with its optional resolved location.
pub type Highlighted = (
    Vec<yog_data::Diagnostic>,
    Vec<(yog_script_analyze::SemanticToken, Option<ScriptLocation>)>,
);

/// A completion from the language analyzer, independent of editor transport.
pub fn complete(
    path: &str,
    text: &str,
    offset: usize,
    opened: &OpenSources<'_>,
) -> Option<yog_script_analyze::Completion> {
    complete_cached(path, text, offset, opened, None)
}

pub(crate) fn complete_cached(
    path: &str,
    text: &str,
    offset: usize,
    opened: &OpenSources<'_>,
    cache: Option<&ProjectCache>,
) -> Option<yog_script_analyze::Completion> {
    let game_text = yog_script_analyze::is_nanites(path).then_some(text);
    in_script_scope_cached(path, game_text, opened, cache, |env, siblings| {
        let result = yog_script_analyze::complete_members_in(path, text, offset, env)
            .or_else(|| yog_script_analyze::complete_expressions(path, text, offset, env));
        let mut result = result?;
        for name in &mut result.names {
            if let Some(source) = name
                .declaration
                .and_then(|decl| decl.source)
                .and_then(|i| siblings.get(i))
            {
                name.resolve_detail(source);
            }
        }
        Some(result)
    })
}

/// Parameter information in the same project context as member completion.
#[cfg(feature = "lsp")]
pub(crate) fn signature_help(
    path: &str,
    text: &str,
    offset: usize,
    opened: &OpenSources<'_>,
    cache: Option<&ProjectCache>,
) -> Option<yog_script_analyze::SignatureHelp> {
    in_script_scope_cached(path, None, opened, cache, |env, _| {
        yog_script_analyze::signature_help(path, text, offset, env)
    })
}

/// Inlay type and parameter hints in the same project scope as the other editor requests.
#[cfg(feature = "lsp")]
pub(crate) fn inlay_hints(
    path: &str,
    text: &str,
    opened: &OpenSources<'_>,
    cache: Option<&ProjectCache>,
) -> yog_script_analyze::InlayHints {
    let source = Path::new(path);
    let Some(root) = mod_root(source) else {
        return yog_script_analyze::inlay_hints(path, text, Default::default());
    };
    let relative = crate::shown_path(root, source);
    let snapshot = cache::snapshot(root, opened, Some((&relative, text)), cache);
    snapshot
        .project
        .editor_analysis(path, &relative, text)
        .hints
}

#[cfg(feature = "lsp")]
fn in_script_scope<T>(
    path: &str,
    opened: &OpenSources<'_>,
    inspect: impl FnOnce(yog_script_analyze::Env<'_>, &[&str]) -> T,
) -> T {
    in_script_scope_cached(path, None, opened, None, inspect)
}

fn in_script_scope_cached<T>(
    path: &str,
    source_text: Option<&str>,
    opened: &OpenSources<'_>,
    cache: Option<&ProjectCache>,
    inspect: impl FnOnce(yog_script_analyze::Env<'_>, &[&str]) -> T,
) -> T {
    let source = Path::new(path);
    let Some(root) = mod_root(source) else {
        return inspect(Default::default(), &[]);
    };
    let relative = crate::shown_path(root, source);
    let snapshot = cache::snapshot(
        root,
        opened,
        source_text.map(|text| (relative.as_str(), text)),
        cache,
    );
    let sources = &snapshot.sources;
    let project = &snapshot.project;
    let game = source_text
        .and_then(|text| project.game_target(path, &relative, text))
        .and_then(|version| project.game_indexes.get(version));
    let others = project.other_declarations(&relative);
    let siblings: Vec<_> = sources
        .iter()
        .filter(|(name, _)| *name != relative)
        .map(|(_, text)| text.as_str())
        .collect();
    inspect(
        yog_script_analyze::Env {
            game: game.as_deref(),
            files: Some(&project.files),
            to_server: project.to_server,
            others: &others,
            ..Default::default()
        },
        &siblings,
    )
}

#[cfg(feature = "lsp")]
pub(crate) fn generate_interface(
    path: &str,
    text: &str,
    diagnostic: yog_script_analyze::token::Span,
    opened: &OpenSources<'_>,
) -> Option<yog_script_analyze::InterfaceFix> {
    if mod_root(Path::new(path)).is_some() {
        rename::project_interface_fix(path, text, diagnostic, opened)
    } else {
        yog_script_analyze::generate_interface(path, text, diagnostic, Default::default(), &[])
    }
}

#[cfg(feature = "lsp")]
pub(crate) fn pull_member_up(
    path: &str,
    text: &str,
    selection: yog_script_analyze::token::Span,
    opened: &OpenSources<'_>,
) -> Option<yog_script_analyze::InterfaceFix> {
    if mod_root(Path::new(path)).is_some() {
        rename::project_pull_member_up(path, text, selection, opened)
    } else {
        yog_script_analyze::pull_member_up(path, text, selection, Default::default(), &[])
    }
}

#[cfg(feature = "lsp")]
pub(crate) fn extract_interface(
    path: &str,
    text: &str,
    selection: yog_script_analyze::token::Span,
    opened: &OpenSources<'_>,
) -> Option<yog_script_analyze::ExtractInterface> {
    if mod_root(Path::new(path)).is_some() {
        rename::project_extract_interface(path, text, selection, opened)
    } else {
        yog_script_analyze::extract_interface(path, text, selection, Default::default(), &[])
    }
}

#[cfg(feature = "lsp")]
pub(crate) fn extract_interface_file(
    path: &str,
    text: &str,
    opened: &OpenSources<'_>,
    fix: &yog_script_analyze::ExtractInterface,
) -> Option<FileRefactor> {
    rename::project_extract_interface_file(path, text, opened, fix)
}

#[cfg(feature = "lsp")]
pub(crate) fn move_type_file(
    path: &str,
    text: &str,
    selection: yog_script_analyze::token::Span,
    opened: &OpenSources<'_>,
) -> Option<FileRefactor> {
    rename::project_move_type_file(path, text, selection, opened)
}

#[cfg(feature = "lsp")]
pub(crate) fn complete_imports(
    path: &str,
    text: &str,
    offset: usize,
    opened: &OpenSources<'_>,
    cache: Option<&ProjectCache>,
) -> Vec<yog_script_analyze::ImportCompletion> {
    in_script_scope_cached(path, None, opened, cache, |env, siblings| {
        yog_script_analyze::complete_imports(path, text, offset, env, siblings)
    })
}

#[cfg(feature = "lsp")]
pub(crate) fn missing_import(
    path: &str,
    text: &str,
    diagnostic: yog_script_analyze::token::Span,
    opened: &OpenSources<'_>,
) -> Option<yog_script_analyze::ImportFix> {
    in_script_scope(path, opened, |env, siblings| {
        yog_script_analyze::missing_import(path, text, diagnostic, env, siblings)
    })
}

/// Run lexical refactoring with the same project context as diagnostics.
#[cfg(feature = "lsp")]
pub(crate) fn with_refactor_env<T>(
    path: &str,
    opened: &OpenSources<'_>,
    action: impl FnOnce(yog_script_analyze::Env<'_>) -> T,
) -> T {
    let source = Path::new(path);
    let Some(root) = mod_root(source) else {
        return action(yog_script_analyze::Env::default());
    };
    let project = ScriptProject::with_opened(root, opened);
    let others = project.other_declarations(&crate::shown_path(root, source));
    action(yog_script_analyze::Env {
        files: Some(&project.files),
        to_server: project.to_server,
        others: &others,
        ..Default::default()
    })
}

/// Project-wide source cleanup reuses the synchronized immutable snapshot.
/// Each candidate still runs its own compiler proof against these declarations.
#[cfg(feature = "lsp")]
pub(crate) fn unused_usings(
    path: &str,
    text: &str,
    opened: &OpenSources<'_>,
    cache: &ProjectCache,
) -> Vec<yog_script_analyze::token::Span> {
    // A removable namespace import necessarily has the literal ASCII
    // `using` keyword: the lexer takes keyword text directly from source.
    // Avoid reading and comparing the whole project snapshot for the common
    // import-free file. Possible imports still go through the full proof.
    if !text.contains("using") {
        return Vec::new();
    }
    let source = Path::new(path);
    let Some(root) = mod_root(source) else {
        return yog_script_analyze::unused_usings(path, text, Default::default());
    };
    let relative = crate::shown_path(root, source);
    let snapshot = cache.snapshot(root, opened, Some((&relative, text)));
    let project = &snapshot.project;
    let others = project.other_declarations(&relative);
    let ordinary = if text.contains('[') {
        project.formatting_attributes(path, &relative, text)
    } else {
        Vec::new()
    };
    yog_script_analyze::unused_usings_with_attributes(
        path,
        text,
        yog_script_analyze::Env {
            files: Some(&project.files),
            to_server: project.to_server,
            others: &others,
            ..Default::default()
        },
        &ordinary,
    )
}

/// Navigate using the same project snapshot as semantic analysis.
#[cfg(feature = "lsp")]
pub(crate) fn type_definition(
    path: &str,
    text: &str,
    offset: usize,
    opened: &OpenSources<'_>,
) -> Option<ScriptLocation> {
    type_locations(path, text, opened, |env| {
        yog_script_analyze::type_definition(path, text, offset, env)
            .into_iter()
            .collect()
    })
    .into_iter()
    .next()
}

#[cfg(feature = "lsp")]
pub(crate) fn type_implementations(
    path: &str,
    text: &str,
    offset: usize,
    opened: &OpenSources<'_>,
) -> Vec<ScriptLocation> {
    type_locations(path, text, opened, |env| {
        yog_script_analyze::type_implementations(path, text, offset, env)
    })
}

#[cfg(feature = "lsp")]
fn type_locations(
    path: &str,
    text: &str,
    opened: &OpenSources<'_>,
    find: impl FnOnce(yog_script_analyze::Env<'_>) -> Vec<yog_script_analyze::TypeDefinition>,
) -> Vec<ScriptLocation> {
    let source = Path::new(path);
    let current = ScriptLocations::for_path(path.to_owned(), text);
    let Some(root) = mod_root(source) else {
        return find(Default::default())
            .into_iter()
            .filter_map(|target| current.locate_named_span(target.span, &target.spelling))
            .collect();
    };
    let relative = crate::shown_path(root, source);
    let sources = project_sources(root, opened);
    let project = ScriptProject::from_sources(root, &sources);
    let others = project.other_declarations(&relative);
    let siblings: Vec<_> = sources
        .iter()
        .filter(|(name, _)| *name != relative)
        .collect();
    find(yog_script_analyze::Env {
        files: Some(&project.files),
        to_server: project.to_server,
        others: &others,
        ..Default::default()
    })
    .into_iter()
    .filter_map(|target| {
        let Some(index) = target.source else {
            return current.locate_named_span(target.span, &target.spelling);
        };
        let (name, source) = siblings.get(index)?;
        ScriptLocations::new(root, name, source)?.locate_named_span(target.span, &target.spelling)
    })
    .collect()
}

/// The editor's unsaved .ys text and its siblings, in one analysis.
pub fn highlight_text(path: &str, text: &str, opened: &OpenSources<'_>) -> Highlighted {
    highlight_text_cached(path, text, opened, None)
}

pub(crate) fn highlight_text_cached(
    path: &str,
    text: &str,
    opened: &OpenSources<'_>,
    cache: Option<&ProjectCache>,
) -> Highlighted {
    let source = Path::new(path);
    let Some(root) = mod_root(source) else {
        let (diagnostics, tokens) =
            yog_script_analyze::check_with_semantics(path, text, Default::default());
        return (
            diagnostics,
            tokens.into_iter().map(|token| (token, None)).collect(),
        );
    };
    let relative = crate::shown_path(root, source);
    let snapshot = cache::snapshot(root, opened, Some((&relative, text)), cache);
    let sources = &snapshot.sources;
    let project = &snapshot.project;
    let (diagnostics, tokens) = project.highlight(path, &relative, text);
    let siblings: Vec<_> = sources
        .iter()
        .filter(|(name, _)| *name != relative)
        .collect();
    let mut locations = std::collections::HashMap::new();
    let tokens = tokens
        .into_iter()
        .map(|mut token| {
            let location = token.project_definition.as_mut().and_then(|target| {
                let (name, source) = siblings.get(target.source)?;
                let location = locations
                    .entry(target.source)
                    .or_insert_with(|| ScriptLocations::new(root, name, source))
                    .as_ref()?
                    .locate(target)?;
                if token.documentation.is_none() {
                    token.documentation = target.documentation.take();
                }
                if token.signature.is_none() {
                    token.signature = target.signature.and_then(|header| {
                        yog_script_analyze::method_signature(source, header, target.span)
                    });
                }
                Some(location)
            });
            (token, location)
        })
        .collect();
    (diagnostics, tokens)
}

/// A sibling's immutable source as read by this check. Build its line index
/// only if an actual checked call points there.
struct ScriptLocations<'a> {
    path: String,
    text: &'a str,
    lines: Vec<usize>,
}

impl<'a> ScriptLocations<'a> {
    fn new(root: &Path, name: &str, text: &'a str) -> Option<Self> {
        let relative = Path::new(name);
        if !relative
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return None;
        }
        let relative: std::path::PathBuf = relative.components().collect();
        Some(Self::for_path(
            root.join(relative).to_string_lossy().into_owned(),
            text,
        ))
    }

    fn for_path(path: String, text: &'a str) -> Self {
        let lines = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        Self { path, text, lines }
    }

    fn locate(&self, target: &yog_script_analyze::ProjectDefinition) -> Option<ScriptLocation> {
        self.locate_named_span(target.span, &target.spelling)
    }

    fn locate_named_span(
        &self,
        span: yog_script_analyze::token::Span,
        name: &str,
    ) -> Option<ScriptLocation> {
        let spelling = self.text.get(span.start as usize..span.end as usize)?;
        if spelling != name && spelling.strip_prefix('@') != Some(name) {
            return None;
        }
        self.locate_span(span)
    }

    fn locate_span(&self, span: yog_script_analyze::token::Span) -> Option<ScriptLocation> {
        let at = span.start as usize;
        let spelling = self.text.get(at..span.end as usize)?;
        if spelling.is_empty() || spelling.contains(['\n', '\r']) {
            return None;
        }
        let line = self.lines.partition_point(|&start| start <= at);
        let start = *self.lines.get(line.checked_sub(1)?)?;
        let column = u32::try_from(self.text.get(start..at)?.encode_utf16().count() + 1).ok()?;
        let line_text = self.text.get(start..)?.lines().next()?.to_owned();
        Some(ScriptLocation {
            path: self.path.clone(),
            line: u32::try_from(line).ok()?,
            column,
            end_column: column.checked_add(u32::try_from(spelling.encode_utf16().count()).ok()?)?,
            line_text,
        })
    }
}

#[cfg(feature = "lsp")]
pub(crate) fn diagnostic_text(
    path: &str,
    text: &str,
    project: Option<&ScriptProject>,
) -> Vec<yog_data::Diagnostic> {
    if let Some((project, root)) = project.zip(mod_root(Path::new(path))) {
        project.diagnostics(path, &crate::shown_path(root, Path::new(path)), text)
    } else {
        yog_script_analyze::check_in(path, text, Default::default()).problems
    }
}

/// A script's text checked in the mod at `root` (an editor's: one file,
/// the project read for it).
pub fn check_text(
    name: &str,
    text: &str,
    root: &Path,
    content: Option<&[(String, String)]>,
) -> Vec<yog_data::Diagnostic> {
    ScriptProject::read(root).check(name, text, content)
}

/// The mod a file is in: the nearest folder up from it with a `yog.toml`.
pub fn mod_root(file: &Path) -> Option<&Path> {
    file.ancestors().find(|dir| dir.join(MANIFEST).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshots_overlay_disk_and_new_unsaved_script_files() {
        let root = std::env::temp_dir().join(format!("yog-script-overlay-{}", std::process::id()));
        let src = root.join(SOURCES);
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(root.join(MANIFEST), "").unwrap();
        let disk = src.join("Reader.ys");
        let new = src.join("Added.ys");
        std::fs::write(&disk, "class Old {}").unwrap();
        let opened = [
            (disk, "class Reader {}"),
            (new.clone(), "class Added {}"),
            (src.join("NotScript.json"), "{}"),
        ];
        let sources = project_sources(&root, &opened);
        assert!(sources.contains(&("src/Reader.ys".into(), "class Reader {}".into())));
        assert!(sources.contains(&("src/Added.ys".into(), "class Added {}".into())));
        assert_eq!(sources.len(), 2);
        assert!(!new.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
