//! Workspace symbol search over the same source snapshots as references.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
};

use lsp_types::Uri;
use serde_json::Value;
use yog_ids::Format;

use crate::script::{OpenSources, mod_root, project_sources};

/// Only declared, local workspace roots are accepted; do not walk arbitrary
/// folders to discover additional projects.
pub(super) fn roots(params: &Value) -> Vec<PathBuf> {
    let folders = params["workspaceFolders"].as_array();
    let uris = folders
        .into_iter()
        .flatten()
        .filter_map(|folder| folder["uri"].as_str())
        .chain(params["rootUri"].as_str());
    uris.filter_map(|uri| {
        let uri = uri.parse::<Uri>().ok()?;
        super::uri::file_path(&uri)
    })
    .collect()
}

fn sources(roots: &[PathBuf], opened: &OpenSources<'_>) -> BTreeMap<PathBuf, String> {
    let projects: BTreeSet<_> = roots
        .iter()
        .chain(opened.iter().map(|(path, _)| path))
        .filter_map(|path| mod_root(path))
        .collect();
    let mut files = BTreeMap::new();
    for root in projects {
        for (name, text) in project_sources(root, opened) {
            let path = Path::new(&name);
            if path
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
            {
                let path = root.join(path);
                if mod_root(&path) == Some(root) {
                    files.insert(path, text);
                }
            }
        }
    }
    for (path, text) in opened {
        if Format::of_path(path) == Some(Format::Script) {
            files.insert(path.clone(), (*text).to_owned());
        }
    }
    files
}

pub(super) fn symbols(roots: &[PathBuf], opened: &OpenSources<'_>, query: &str) -> Vec<Value> {
    let query = query.trim().to_lowercase();
    sources(roots, opened)
        .into_iter()
        .filter_map(|(path, text)| {
            let uri = super::uri::file_uri(&path)?;
            let symbols = yog_script_analyze::document_outline(path.to_str()?, &text);
            Some(super::outline::flat_symbols(&uri, &text, &symbols))
        })
        .flatten()
        .filter(|item| matches(item, &query))
        .collect()
}

fn matches(item: &Value, query: &str) -> bool {
    let name = item["name"].as_str().unwrap_or_default();
    let container = item["containerName"].as_str().unwrap_or_default();
    let qualified = format!("{container}.{name}").to_lowercase();
    let mut remaining = qualified.chars();
    // Case-insensitive subsequence matching, like an editor's symbol picker.
    query.chars().all(|wanted| remaining.any(|ch| ch == wanted))
}
