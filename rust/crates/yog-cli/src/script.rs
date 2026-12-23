//! A mod's Yog Script (`src/**/*.ys`, `*.yns`): each source checked by the
//! compiler (`yog-script-build`), what's wrong reported at its file, line
//! and column; errors stop the build.

pub(crate) mod call_hierarchy;
pub mod jvm;
mod references;
mod rename;
mod targets;
mod type_hierarchy;
pub(crate) use references::{reference_counts, references};
pub(crate) use rename::{
    BaseMove, FileRefactor, ProjectEdit, prepare_project_rename, pull_base_member, rename_project,
};
pub use targets::validate_targets;
pub(crate) use type_hierarchy::{HierarchyLocation, HierarchySnapshot};

use std::path::{Path, PathBuf};

use yog_ids::Format;

use crate::diagnostics;

/// Where a mod's code is: its scripts beside its Rust.
use crate::project::manifest::SOURCES_DIR as SOURCES;

/// What every source of a mod's Yog Script is checked with, read once:
/// what its `yog.toml` says it does (sending to the server), its files (for
/// `include_str!`), and every `.ys` source's declarations (the generated
/// ones too) — the types each source reaches of the others.
pub(crate) struct ScriptProject {
    to_server: bool,
    files: yog_script_build::FilesBeside,
    decls: Vec<(String, Vec<yog_script_analyze::ast::Decl>)>,
}

pub(crate) type OpenSources<'a> = [(PathBuf, &'a str)];

pub(crate) fn project_sources(root: &Path, opened: &OpenSources<'_>) -> Vec<(String, String)> {
    let mut sources = jvm::sources(root).unwrap_or_default();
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
    pub(crate) fn with_opened(root: &Path, opened: &OpenSources<'_>) -> Self {
        Self::from_sources(root, &project_sources(root, opened))
    }

    fn diagnostics(&self, path: &str, relative: &str, text: &str) -> Vec<yog_data::Diagnostic> {
        let others = self.other_declarations(relative);
        yog_script_analyze::check_in(
            path,
            text,
            yog_script_analyze::Env {
                files: Some(&self.files),
                to_server: self.to_server,
                others: &others,
                ..Default::default()
            },
        )
        .problems
    }

    /// The project of the mod at `root`.
    pub(crate) fn read(root: &Path) -> Self {
        Self::from_sources(root, &jvm::sources(root).unwrap_or_default())
    }

    fn from_sources(root: &Path, sources: &[(String, String)]) -> Self {
        let to_server =
            crate::project::manifest::YogToml::read(&root.join(crate::project::manifest::MANIFEST))
                .is_ok_and(|m| m.to_server);
        let files = yog_script_build::FilesBeside {
            base: root.to_path_buf(),
        };
        let env = yog_script_analyze::Env {
            files: Some(&files),
            to_server,
            ..Default::default()
        };
        let decls = sources
            .iter()
            .map(|(name, text)| {
                (
                    name.clone(),
                    yog_script_analyze::declarations(name, text, env),
                )
            })
            .collect();
        ScriptProject {
            to_server,
            files,
            decls,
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
        let others = self.other_declarations(relative);
        yog_script_analyze::check_with_semantics(
            path,
            text,
            yog_script_analyze::Env {
                files: Some(&self.files),
                to_server: self.to_server,
                others: &others,
                ..Default::default()
            },
        )
    }

    /// Source `name`'s `text` checked in the project, its content files
    /// (`content`: each (kind, id)) known when they are.
    pub(crate) fn check(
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
pub(crate) struct ScriptLocation {
    pub(crate) path: String,
    pub(crate) line: u32,
    pub(crate) column: u32,
    pub(crate) end_column: u32,
    pub(crate) line_text: String,
}

pub(crate) type Highlighted = (
    Vec<yog_data::Diagnostic>,
    Vec<(yog_script_analyze::SemanticToken, Option<ScriptLocation>)>,
);

/// A completion from the language analyzer, independent of editor transport.
pub(crate) fn complete(
    path: &str,
    text: &str,
    offset: usize,
    opened: &OpenSources<'_>,
) -> Option<yog_script_analyze::Completion> {
    complete_members(path, text, offset, opened).or_else(|| {
        in_script_scope(path, opened, |env, _| {
            yog_script_analyze::complete_expressions(path, text, offset, env)
        })
    })
}

/// Type-aware member completion in the same project context as diagnostics.
fn complete_members(
    path: &str,
    text: &str,
    offset: usize,
    opened: &OpenSources<'_>,
) -> Option<yog_script_analyze::Completion> {
    in_script_scope(path, opened, |env, siblings| {
        let mut result = yog_script_analyze::complete_members_in(path, text, offset, env)?;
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
pub(crate) fn signature_help(
    path: &str,
    text: &str,
    offset: usize,
    opened: &OpenSources<'_>,
) -> Option<yog_script_analyze::SignatureHelp> {
    in_script_scope(path, opened, |env, _| {
        yog_script_analyze::signature_help(path, text, offset, env)
    })
}

/// Inlay type and parameter hints in the same project scope as the other editor requests.
pub(crate) fn inlay_hints(
    path: &str,
    text: &str,
    opened: &OpenSources<'_>,
) -> yog_script_analyze::InlayHints {
    in_script_scope(path, opened, |env, _| {
        yog_script_analyze::inlay_hints(path, text, env)
    })
}

fn in_script_scope<T>(
    path: &str,
    opened: &OpenSources<'_>,
    inspect: impl FnOnce(yog_script_analyze::Env<'_>, &[&str]) -> T,
) -> T {
    let source = Path::new(path);
    let Some(root) = mod_root(source) else {
        return inspect(Default::default(), &[]);
    };
    let sources = project_sources(root, opened);
    let project = ScriptProject::from_sources(root, &sources);
    let relative = crate::shown_path(root, source);
    let others = project.other_declarations(&relative);
    let siblings: Vec<_> = sources
        .iter()
        .filter(|(name, _)| *name != relative)
        .map(|(_, text)| text.as_str())
        .collect();
    inspect(
        yog_script_analyze::Env {
            files: Some(&project.files),
            to_server: project.to_server,
            others: &others,
            ..Default::default()
        },
        &siblings,
    )
}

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

pub(crate) fn extract_interface_file(
    path: &str,
    text: &str,
    opened: &OpenSources<'_>,
    fix: &yog_script_analyze::ExtractInterface,
) -> Option<FileRefactor> {
    rename::project_extract_interface_file(path, text, opened, fix)
}

pub(crate) fn move_type_file(
    path: &str,
    text: &str,
    selection: yog_script_analyze::token::Span,
    opened: &OpenSources<'_>,
) -> Option<FileRefactor> {
    rename::project_move_type_file(path, text, selection, opened)
}

pub(crate) fn complete_imports(
    path: &str,
    text: &str,
    offset: usize,
    opened: &OpenSources<'_>,
) -> Vec<yog_script_analyze::ImportCompletion> {
    in_script_scope(path, opened, |env, siblings| {
        yog_script_analyze::complete_imports(path, text, offset, env, siblings)
    })
}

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

/// Navigate using the same project snapshot as semantic analysis.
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
pub(crate) fn highlight_text(path: &str, text: &str, opened: &OpenSources<'_>) -> Highlighted {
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
    let sources = project_sources(root, opened);
    let project = ScriptProject::from_sources(root, &sources);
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
pub(crate) fn check_text(
    name: &str,
    text: &str,
    root: &Path,
    content: Option<&[(String, String)]>,
) -> Vec<yog_data::Diagnostic> {
    ScriptProject::read(root).check(name, text, content)
}

/// The mod a file is in: the nearest folder up from it with a `yog.toml`.
pub(crate) fn mod_root(file: &Path) -> Option<&Path> {
    file.ancestors()
        .find(|dir| dir.join(crate::project::manifest::MANIFEST).is_file())
}

/// Checks every script of the mod at `root` (a `.yns` on each game version
/// it targets), its content files' (kind, id) `content`; an error when one
/// has errors.
pub fn check(root: &Path, content: &[(String, String)]) -> Result<(), String> {
    let dir = root.join(SOURCES);
    let files: Vec<_> = [Format::Script, Format::Nanites]
        .into_iter()
        .flat_map(|format| crate::files::of(&dir, format))
        .chain(
            crate::files::of(&root.join(yog_ids::project::GENERATED), Format::Script)
                .into_iter()
                .filter(|file| file.to_string_lossy().ends_with(crate::ui::yui::SCRIPT_EXT)),
        )
        .collect();
    if files.is_empty() {
        return Ok(());
    }
    // Every source's declarations once, not once a source.
    let project = ScriptProject::read(root);
    let mut errors = 0;
    for file in files {
        let text =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let name = crate::shown_path(root, &file);
        let problems = project.check(&name, &text, Some(content));
        errors += problems.iter().filter(|d| d.is_error()).count();
        diagnostics::report_all(&problems);
        for d in &problems {
            match d.is_error() {
                true => yog_logging::error!("{d}"),
                false => yog_logging::warn!("{d}"),
            }
        }
    }
    match errors {
        0 => Ok(()),
        n => Err(format!("{n} error(s) in the mod's Yog Script")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshots_overlay_disk_and_new_unsaved_script_files() {
        let root = std::env::temp_dir().join(format!("yog-script-overlay-{}", std::process::id()));
        let src = root.join(SOURCES);
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(root.join(crate::project::manifest::MANIFEST), "").unwrap();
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

    #[test]
    fn a_mods_scripts_are_checked() {
        let root = std::env::temp_dir().join(format!("yog-script-check-{}", std::process::id()));
        let src = root.join(SOURCES).join("power");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("Ok.ys"), "i32 Area(i32 w, i32 h) => w * h;\n").unwrap();
        assert_eq!(check(&root, &[]), Ok(()));
        // One source reaches another's types.
        std::fs::write(src.join("Size.ys"), "public record Size(i32 W, i32 H);\n").unwrap();
        std::fs::write(src.join("Use.ys"), "i32 W(Size s) => s.W;\n").unwrap();
        assert_eq!(check(&root, &[]), Ok(()));
        std::fs::write(src.join("Bad.ys"), "void F() {\n    break;\n}\n").unwrap();
        assert!(check(&root, &[]).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
