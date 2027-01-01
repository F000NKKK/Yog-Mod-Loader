//! Immutable project text for type hierarchy navigation.
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use super::{OpenSources, ScriptProject, mod_root, project_sources};
use yog_script_analyze::{Env, HierarchyNode, OutlineKind, token::Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HierarchyLocation {
    pub source: String,
    pub name: String,
    pub arity: usize,
    pub kind: OutlineKind,
    pub span: Span,
    pub selection: Span,
}

pub(crate) struct LocatedHierarchy {
    pub target: HierarchyLocation,
    pub supertypes: Vec<HierarchyLocation>,
    pub subtypes: Vec<HierarchyLocation>,
}

pub(crate) struct HierarchySnapshot {
    anchor: PathBuf,
    root: Option<PathBuf>,
    manifest: Option<Vec<u8>>,
    pub current: String,
    sources: Vec<(String, String)>,
    project: OnceLock<ScriptProject>,
}

impl HierarchySnapshot {
    pub(crate) fn capture(anchor: &Path, opened: &OpenSources<'_>) -> Option<Self> {
        let root = mod_root(anchor);
        let (current, sources, manifest) = if let Some(root) = root {
            let current = crate::shown_path(root, anchor);
            let mut sources = project_sources(root, opened);
            sources.sort_by(|(left, _), (right, _)| left.cmp(right));
            if sources.windows(2).any(|pair| pair[0].0 == pair[1].0)
                || sources
                    .iter()
                    .any(|(name, _)| !normal_relative(Path::new(name)))
                || !sources.iter().any(|(name, _)| *name == current)
            {
                return None;
            }
            let manifest = std::fs::read(root.join(yog_ids::file::MANIFEST)).ok()?;
            (current, sources, Some(manifest))
        } else {
            let (_, text) = opened.iter().find(|(path, _)| path == anchor)?;
            let current = anchor.to_str()?.to_owned();
            (current.clone(), vec![(current, (*text).to_owned())], None)
        };
        Some(Self {
            anchor: anchor.to_path_buf(),
            root: root.map(Path::to_path_buf),
            manifest,
            current,
            sources,
            project: OnceLock::new(),
        })
    }

    pub(crate) fn unchanged(&self, opened: &OpenSources<'_>) -> bool {
        Self::capture(&self.anchor, opened).is_some_and(|latest| {
            latest.root == self.root
                && latest.current == self.current
                && latest.manifest == self.manifest
                && latest.sources == self.sources
                && self
                    .project
                    .get()
                    .is_none_or(|project| project.files.fresh())
        })
    }

    pub(crate) fn text(&self, name: &str) -> Option<&str> {
        self.sources
            .iter()
            .find(|(source, _)| source == name)
            .map(|(_, text)| text.as_str())
    }

    pub(crate) fn path(&self, name: &str) -> Option<PathBuf> {
        self.text(name)?;
        if let Some(root) = &self.root {
            normal_relative(Path::new(name)).then(|| root.join(name))
        } else {
            (name == self.current).then(|| self.anchor.clone())
        }
    }

    pub(crate) fn query(&self, name: &str, offset: usize) -> Option<LocatedHierarchy> {
        let text = self.text(name)?;
        let graph = if let Some(root) = &self.root {
            let project = self
                .project
                .get_or_init(|| ScriptProject::from_sources(root, &self.sources));
            let others = project.other_declarations(name);
            yog_script_analyze::type_hierarchy(
                name,
                text,
                offset,
                Env {
                    files: Some(&project.files),
                    to_server: project.to_server,
                    others: &others,
                    ..Env::default()
                },
            )?
        } else {
            yog_script_analyze::type_hierarchy(name, text, offset, Env::default())?
        };
        let locate = |node: HierarchyNode| self.locate(name, node);
        Some(LocatedHierarchy {
            target: locate(graph.target)?,
            supertypes: graph.supertypes.into_iter().filter_map(locate).collect(),
            subtypes: graph.subtypes.into_iter().filter_map(locate).collect(),
        })
    }

    fn locate(&self, current: &str, node: HierarchyNode) -> Option<HierarchyLocation> {
        let declaration = node.declaration;
        let source = if let Some(index) = declaration.source {
            self.sources
                .iter()
                .filter(|(name, _)| name != current)
                .nth(index)?
                .0
                .as_str()
        } else {
            current
        };
        if self.root.is_some() && !Path::new(source).starts_with(super::SOURCES) {
            return None;
        }
        let outline = yog_script_analyze::hierarchy_outline(
            source,
            self.text(source)?,
            declaration.span,
            &declaration.spelling,
        )?;
        Some(HierarchyLocation {
            source: source.to_owned(),
            name: outline.name,
            arity: node.arity,
            kind: outline.kind,
            span: outline.span,
            selection: outline.selection,
        })
    }
}

fn normal_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}
