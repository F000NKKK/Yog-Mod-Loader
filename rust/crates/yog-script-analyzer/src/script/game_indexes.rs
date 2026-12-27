//! Cached-only game class metadata for exact single-version Nanites sources.
//! Editor requests never download jars or build indexes.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

use yog_script_analyze::index::ClassIndex;
use yog_script_build::index;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Revision {
    length: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
}

impl Revision {
    fn read(path: &Path) -> Option<Self> {
        let metadata = std::fs::metadata(path).ok()?;
        metadata.is_file().then_some(Self {
            length: metadata.len(),
            modified: metadata.modified().ok()?,
            created: metadata.created().ok(),
        })
    }
}

struct CachedIndex {
    revision: Revision,
    index: Option<Arc<ClassIndex>>,
}

#[derive(Default)]
pub(super) struct GameIndexes {
    entries: Mutex<HashMap<PathBuf, CachedIndex>>,
}

pub(super) fn exact_target(name: &str, text: &str) -> Option<&'static str> {
    if !yog_script_analyze::is_nanites(name) {
        return None;
    }
    let parsed = yog_script_analyze::parse(name, text);
    let mut targets = parsed
        .file
        .decls
        .iter()
        .filter_map(|decl| match &decl.kind {
            yog_script_analyze::ast::DeclKind::Targets(target) => Some(target),
            _ => None,
        });
    let target = targets.next()?;
    if targets.next().is_some() {
        return None;
    }
    let versions = yog_script_analyze::versions::targeted(target);
    // A multi-version editor view requires an explicit policy; never
    // substitute a convenient cached version for the requested one.
    match versions.as_slice() {
        [version] => Some(*version),
        _ => None,
    }
}

impl GameIndexes {
    pub(super) fn get(&self, version: &str) -> Option<Arc<ClassIndex>> {
        let path = index::cache_path(version).ok()?;
        self.cached(version, path)
    }

    fn cached(&self, version: &str, path: PathBuf) -> Option<Arc<ClassIndex>> {
        let mut entries = self.entries.lock().ok()?;
        let Some(revision) = Revision::read(&path) else {
            entries.remove(&path);
            return None;
        };
        if let Some(entry) = entries.get(&path)
            && entry.revision == revision
        {
            return entry.index.clone();
        }
        let loaded = index::read_cached(version).ok().flatten().map(Arc::new);
        // Do not remember bytes read during a concurrent cache replacement.
        if Revision::read(&path) != Some(revision) {
            entries.remove(&path);
            return None;
        }
        entries.insert(
            path,
            CachedIndex {
                revision,
                index: loaded.clone(),
            },
        );
        loaded
    }
}

pub(super) fn same_index(a: &Option<Arc<ClassIndex>>, b: &Option<Arc<ClassIndex>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}
