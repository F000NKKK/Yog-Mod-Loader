//! One immutable project snapshot for the checked call graph.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, OnceLock};

use yog_script_analyze::{CallDocument, CallTarget, Callable, Env, checked_calls, token::Span};

use super::{OpenSources, SOURCES, ScriptProject, mod_root, project_sources};

#[derive(Clone)]
pub(crate) struct CallNode {
    pub(crate) path: PathBuf,
    pub(crate) text: Arc<str>,
    pub(crate) callable: Callable,
    pub(crate) snapshot: Arc<Snapshot>,
}

pub(crate) struct Relation {
    pub(crate) node: CallNode,
    pub(crate) sites: Vec<Span>,
}

pub(crate) struct Related {
    pub(crate) origin: CallNode,
    pub(crate) relations: Vec<Relation>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity {
    source: usize,
    selection: Span,
}

struct Source {
    name: String,
    path: PathBuf,
    text: Arc<str>,
    document: OnceLock<CallDocument>,
}

/// One exact source snapshot, with each document's checked graph computed
/// at most once. Preparing a root or showing its outgoing relations is not
/// a whole-project crawl; incoming relations check only possible callers.
pub(crate) struct Snapshot {
    sources: Vec<Source>,
    root: Option<PathBuf>,
    manifest: Option<Vec<u8>>,
    project: Option<ScriptProject>,
}

impl Snapshot {
    fn new(path: &Path, text: &str, opened: &OpenSources<'_>) -> Option<Self> {
        let Some(root) = mod_root(path) else {
            return Some(Self {
                sources: vec![Source {
                    name: path.to_str()?.to_owned(),
                    path: path.to_owned(),
                    text: Arc::from(text),
                    document: OnceLock::new(),
                }],
                root: None,
                manifest: None,
                project: None,
            });
        };
        let relative = crate::shown_path(root, path);
        let mut sources = project_sources(root, opened);
        sources.sort_by(|(left, _), (right, _)| left.cmp(right));
        let current = sources.iter().position(|(name, _)| *name == relative)?;
        sources[current].1 = text.to_owned();
        if sources.windows(2).any(|pair| pair[0].0 == pair[1].0) {
            return None;
        }
        let manifest_path = root.join(yog_ids::file::MANIFEST);
        let manifest = std::fs::read(&manifest_path).ok()?;
        let project = ScriptProject::from_sources(root, &sources);
        if std::fs::read(&manifest_path).ok()? != manifest {
            return None;
        }
        Some(Self {
            sources: sources
                .into_iter()
                .map(|(name, text)| Source {
                    path: root.join(&name),
                    name,
                    text: Arc::from(text),
                    document: OnceLock::new(),
                })
                .collect(),
            root: Some(root.to_owned()),
            manifest: Some(manifest),
            project: Some(project),
        })
    }

    fn source_index(&self, path: &Path) -> Option<usize> {
        self.sources.iter().position(|source| source.path == path)
    }

    fn document(&self, index: usize) -> Option<&CallDocument> {
        let source = self.sources.get(index)?;
        Some(
            source
                .document
                .get_or_init(|| match (&self.root, &self.project) {
                    (Some(root), Some(project)) => {
                        project_document(root, &source.name, &source.text, project)
                    }
                    _ => checked_calls(&source.name, &source.text, Env::default()),
                }),
        )
    }

    /// Check the exact input files and observed macro reads without
    /// reconstructing semantic declarations or call documents.
    fn unchanged(&self, opened: &OpenSources<'_>) -> bool {
        let Some(root) = &self.root else {
            let Some(source) = self.sources.first() else {
                return false;
            };
            return mod_root(&source.path).is_none()
                && opened
                    .iter()
                    .any(|(path, text)| *path == source.path && *text == source.text.as_ref());
        };
        let manifest = || std::fs::read(root.join(yog_ids::file::MANIFEST)).ok();
        if manifest() != self.manifest {
            return false;
        }
        let mut sources = project_sources(root, opened);
        sources.sort_by(|(left, _), (right, _)| left.cmp(right));
        sources.len() == self.sources.len()
            && sources
                .iter()
                .zip(&self.sources)
                .all(|((name, text), source)| {
                    root.join(name) == source.path && text == source.text.as_ref()
                })
            && self
                .project
                .as_ref()
                .is_some_and(|project| project.files.fresh())
            && manifest() == self.manifest
    }

    fn callable(&self, id: Identity) -> Option<&Callable> {
        let all = &self.document(id.source)?.callables;
        let key = (id.selection.start, id.selection.end);
        let index = all.partition_point(|item| (item.selection.start, item.selection.end) < key);
        let item = all.get(index)?;
        (item.selection == id.selection
            && !all
                .get(index + 1)
                .is_some_and(|next| next.selection == id.selection))
        .then_some(item)
    }

    fn node(self: &Arc<Self>, id: Identity) -> Option<CallNode> {
        let source = self.sources.get(id.source)?;
        Some(CallNode {
            path: source.path.clone(),
            text: source.text.clone(),
            callable: self.callable(id)?.clone(),
            snapshot: Arc::clone(self),
        })
    }

    fn target(&self, source: usize, target: &CallTarget) -> Option<Identity> {
        let source = target
            .source
            .map_or(source, |index| index + usize::from(index >= source));
        let id = Identity {
            source,
            selection: target.selection,
        };
        (self.callable(id)?.name == target.spelling).then_some(id)
    }

    fn hit(&self, source: usize, offset: usize) -> Option<Identity> {
        let document = self.document(source)?;
        let contains = |span: Span| (span.start as usize..span.end as usize).contains(&offset);
        if let Some(item) = document
            .callables
            .iter()
            .find(|item| contains(item.selection))
        {
            return Some(Identity {
                source,
                selection: item.selection,
            });
        }
        let site = document.calls.iter().find(|site| contains(site.span))?;
        self.target(source, &site.target)
    }

    fn relations(self: &Arc<Self>, origin: Identity, incoming: bool) -> Vec<Relation> {
        let Some(name) = self.callable(origin).map(|callable| callable.name.as_str()) else {
            return Vec::new();
        };
        let mut groups: BTreeMap<(usize, u32, u32), Vec<Span>> = BTreeMap::new();
        for (index, source) in self.sources.iter().enumerate() {
            // checked_calls accepts only a written callee whose exact spelling
            // matches the target's name (possibly prefixed by @). Absence of
            // those characters rules out an authored edge, not its semantics.
            if (incoming && !source.text.contains(name)) || (!incoming && index != origin.source) {
                continue;
            }
            let Some(document) = self.document(index) else {
                continue;
            };
            for call in &document.calls {
                let caller = Identity {
                    source: index,
                    selection: call.caller,
                };
                if (incoming && call.target.spelling != name)
                    || (!incoming && caller != origin)
                    || self.callable(caller).is_none()
                {
                    continue;
                }
                let Some(target) = self.target(index, &call.target) else {
                    continue;
                };
                let other = if incoming && target == origin {
                    caller
                } else if !incoming && caller == origin {
                    target
                } else {
                    continue;
                };
                groups
                    .entry((other.source, other.selection.start, other.selection.end))
                    .or_default()
                    .push(call.span);
            }
        }
        let mut result: Vec<_> = groups
            .into_iter()
            .filter_map(|((source, start, end), mut sites)| {
                sites.sort_by_key(|span| (span.start, span.end));
                sites.dedup();
                Some(Relation {
                    node: self.node(Identity {
                        source,
                        selection: Span { start, end },
                    })?,
                    sites,
                })
            })
            .collect();
        result.sort_by(|a, b| {
            (&a.node.path, a.node.callable.selection.start)
                .cmp(&(&b.node.path, b.node.callable.selection.start))
        });
        result
    }
}

fn project_document(root: &Path, name: &str, text: &str, project: &ScriptProject) -> CallDocument {
    let relative = Path::new(name);
    // Generated declarations remain visible for type checking, but are never
    // presented as authored hierarchy nodes or callers.
    if !relative.starts_with(SOURCES)
        || !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return CallDocument::default();
    }
    let others = project.other_declarations(name);
    checked_calls(
        &root.join(relative).to_string_lossy(),
        text,
        Env {
            files: Some(&project.files),
            to_server: project.to_server,
            others: &others,
            ..Env::default()
        },
    )
}

pub(crate) fn prepare(
    path: &Path,
    text: &str,
    offset: usize,
    opened: &OpenSources<'_>,
    previous: Option<&Arc<Snapshot>>,
) -> Option<CallNode> {
    let snapshot = if let Some(previous) = previous.filter(|snapshot| {
        snapshot.root.as_deref() == mod_root(path)
            && snapshot
                .source_index(path)
                .is_some_and(|index| snapshot.sources[index].text.as_ref() == text)
            && snapshot.unchanged(opened)
    }) {
        Arc::clone(previous)
    } else {
        Arc::new(Snapshot::new(path, text, opened)?)
    };
    let source = snapshot.source_index(path)?;
    let node = snapshot.node(snapshot.hit(source, offset)?)?;
    snapshot.unchanged(opened).then_some(node)
}

pub(crate) fn related(
    path: &Path,
    selection: Span,
    snapshot: &Arc<Snapshot>,
    incoming: bool,
    opened: &OpenSources<'_>,
) -> Option<Related> {
    if mod_root(path) != snapshot.root.as_deref() || !snapshot.unchanged(opened) {
        return None;
    }
    let id = Identity {
        source: snapshot.source_index(path)?,
        selection,
    };
    let origin = snapshot.node(id)?;
    let relations = snapshot.relations(id, incoming);
    snapshot
        .unchanged(opened)
        .then_some(Related { origin, relations })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn checking_is_lazy_per_source_and_reused_for_an_unchanged_project() {
        let root = std::env::temp_dir().join(format!("yog-lazy-call-graph-{}", std::process::id()));
        let src = root.join(SOURCES);
        fs::create_dir_all(&src).unwrap();
        fs::write(root.join(yog_ids::file::MANIFEST), "").unwrap();
        let a = src.join("A.ys");
        let b = src.join("B.ys");
        let c = src.join("C.ys");
        let start = "i32 Start() => Reader.Get(); i32 Unrelated() => Spare.Measure();";
        let reader = "class Reader { public static i32 Get() => 3; }";
        fs::write(&a, start).unwrap();
        fs::write(&b, reader).unwrap();
        fs::write(&c, "i32 Other() => Reader.@Get();").unwrap();
        fs::write(
            src.join("D.ys"),
            "class Spare { public static i32 Measure() => 5; }",
        )
        .unwrap();
        let opened = [(a.clone(), start)];
        let node = prepare(&a, start, start.find("Start").unwrap(), &opened, None).unwrap();
        let snapshot = &node.snapshot;
        let checked = || {
            snapshot
                .sources
                .iter()
                .filter(|source| source.document.get().is_some())
                .count()
        };
        assert_eq!(checked(), 1);
        let outgoing = related(&a, node.callable.selection, snapshot, false, &opened).unwrap();
        assert_eq!(outgoing.relations.len(), 1);
        assert_eq!(checked(), 2);
        let reader_node = &outgoing.relations[0].node;
        assert_eq!(reader_node.callable.name, "Get");
        let incoming =
            related(&b, reader_node.callable.selection, snapshot, true, &opened).unwrap();
        assert_eq!(incoming.relations.len(), 2);
        assert_eq!(checked(), 3);
        let same = prepare(
            &a,
            start,
            start.find("Start").unwrap(),
            &opened,
            Some(snapshot),
        )
        .unwrap();
        assert!(Arc::ptr_eq(&same.snapshot, snapshot));
        fs::write(&c, "i32 Other() => 1;").unwrap();
        assert!(related(&b, reader_node.callable.selection, snapshot, true, &opened).is_none());
        let next = prepare(
            &a,
            start,
            start.find("Start").unwrap(),
            &opened,
            Some(snapshot),
        )
        .unwrap();
        assert!(!Arc::ptr_eq(&next.snapshot, snapshot));
        fs::remove_dir_all(root).unwrap();
    }
}
