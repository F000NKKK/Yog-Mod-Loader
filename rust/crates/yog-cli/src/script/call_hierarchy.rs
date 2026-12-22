//! One immutable project snapshot for the checked call graph.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use yog_script_analyze::{CallDocument, CallTarget, Callable, Env, checked_calls, token::Span};

use super::{OpenSources, SOURCES, ScriptProject, mod_root, project_sources};

#[derive(PartialEq, Eq)]
pub(crate) struct SnapshotIdentity {
    root: Option<PathBuf>,
    to_server: bool,
    manifest: Option<Vec<u8>>,
    sources: Vec<(PathBuf, Arc<str>)>,
}

#[derive(Clone)]
pub(crate) struct CallNode {
    pub(crate) path: PathBuf,
    pub(crate) text: Arc<str>,
    pub(crate) callable: Callable,
    pub(crate) snapshot: Arc<SnapshotIdentity>,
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
    path: PathBuf,
    text: Arc<str>,
    document: CallDocument,
}

struct Snapshot {
    sources: Vec<Source>,
    current: usize,
    identity: Arc<SnapshotIdentity>,
}

impl Snapshot {
    fn from_sources(
        sources: Vec<Source>,
        current: usize,
        root: Option<PathBuf>,
        to_server: bool,
        manifest: Option<Vec<u8>>,
    ) -> Self {
        let identity = Arc::new(SnapshotIdentity {
            root,
            to_server,
            manifest,
            sources: sources
                .iter()
                .map(|source| (source.path.clone(), source.text.clone()))
                .collect(),
        });
        Self {
            sources,
            current,
            identity,
        }
    }

    fn new(path: &Path, text: Option<&str>, opened: &OpenSources<'_>) -> Option<Self> {
        let Some(root) = mod_root(path) else {
            let text = text.or_else(|| {
                opened
                    .iter()
                    .find(|(candidate, _)| candidate == path)
                    .map(|(_, text)| *text)
            })?;
            return Some(Self::from_sources(
                vec![Source {
                    path: path.to_owned(),
                    text: Arc::from(text),
                    document: checked_calls(path.to_str()?, text, Env::default()),
                }],
                0,
                None,
                false,
                None,
            ));
        };
        let relative = crate::shown_path(root, path);
        let mut sources = project_sources(root, opened);
        sources.sort_by(|(left, _), (right, _)| left.cmp(right));
        let current = sources.iter().position(|(name, _)| *name == relative)?;
        if let Some(text) = text {
            sources[current].1 = text.to_owned();
        }
        let manifest_path = root.join(crate::project::manifest::MANIFEST);
        let manifest = std::fs::read(&manifest_path).ok()?;
        let project = ScriptProject::from_sources(root, &sources);
        let documents: Vec<_> = sources
            .iter()
            .map(|(name, text)| project_document(root, name, text, &project))
            .collect();
        if std::fs::read(&manifest_path).ok()? != manifest {
            return None;
        }
        Some(Self::from_sources(
            sources
                .into_iter()
                .zip(documents)
                .map(|((name, text), document)| Source {
                    path: root.join(name),
                    text: Arc::from(text),
                    document,
                })
                .collect(),
            current,
            Some(root.to_owned()),
            project.to_server,
            Some(manifest),
        ))
    }

    fn callable(&self, id: Identity) -> Option<&Callable> {
        let all = &self.sources.get(id.source)?.document.callables;
        let key = (id.selection.start, id.selection.end);
        let index = all.partition_point(|item| (item.selection.start, item.selection.end) < key);
        let item = all.get(index)?;
        (item.selection == id.selection
            && !all
                .get(index + 1)
                .is_some_and(|next| next.selection == id.selection))
        .then_some(item)
    }

    fn node(&self, id: Identity) -> Option<CallNode> {
        let source = self.sources.get(id.source)?;
        Some(CallNode {
            path: source.path.clone(),
            text: source.text.clone(),
            callable: self.callable(id)?.clone(),
            snapshot: self.identity.clone(),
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

    fn hit(&self, offset: usize) -> Option<Identity> {
        let source = self.current;
        let document = &self.sources.get(source)?.document;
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

    fn relations(&self, origin: Identity, incoming: bool) -> Vec<Relation> {
        let mut groups: BTreeMap<(usize, u32, u32), Vec<Span>> = BTreeMap::new();
        for (index, source) in self.sources.iter().enumerate() {
            if !incoming && index != origin.source {
                continue;
            }
            for call in &source.document.calls {
                let caller = Identity {
                    source: index,
                    selection: call.caller,
                };
                if self.callable(caller).is_none() {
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
) -> Option<CallNode> {
    let snapshot = Snapshot::new(path, Some(text), opened)?;
    snapshot.node(snapshot.hit(offset)?)
}

pub(crate) fn related(
    path: &Path,
    selection: Span,
    expected: &Arc<SnapshotIdentity>,
    incoming: bool,
    opened: &OpenSources<'_>,
) -> Option<Related> {
    if mod_root(path) != expected.root.as_deref() {
        return None;
    }
    let mut snapshot = Snapshot::new(path, None, opened)?;
    if snapshot.identity.as_ref() != expected.as_ref() {
        return None;
    }
    snapshot.identity = expected.clone();
    for (source, (_, text)) in snapshot.sources.iter_mut().zip(&expected.sources) {
        source.text = text.clone();
    }
    let id = Identity {
        source: snapshot.current,
        selection,
    };
    let origin = snapshot.node(id)?;
    Some(Related {
        origin,
        relations: snapshot.relations(id, incoming),
    })
}
