//! Standard LSP call hierarchy with one server-issued snapshot generation.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

use lsp_types::{Position, Range, Uri};
use serde::Deserialize;
use serde_json::{Value, json};

use super::document::{offset, range};
use crate::script::{
    OpenSources,
    call_hierarchy::{self, CallNode},
};

#[derive(Default)]
pub(super) struct Registry {
    handles: RefCell<Handles>,
}

#[derive(Default)]
struct Handles {
    next: u64,
    by_id: BTreeMap<u64, CallNode>,
    by_selection: BTreeMap<(PathBuf, u32, u32), u64>,
}

#[derive(Deserialize)]
pub(super) struct RelationsParams {
    item: IncomingItem,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IncomingItem {
    uri: Uri,
    name: String,
    range: Range,
    selection_range: Range,
    data: GraphData,
}

#[derive(Deserialize)]
struct GraphData {
    handle: String,
}

impl Handles {
    fn clear_generation(&mut self) {
        self.by_id.clear();
        self.by_selection.clear();
        // Never reuse an earlier generation's handle.
    }

    fn register(&mut self, node: CallNode) -> Option<Value> {
        let selection = node.callable.selection;
        let key = (node.path.clone(), selection.start, selection.end);
        if let Some(id) = self.by_selection.get(&key) {
            return item(&node, *id);
        }
        let id = self.next.checked_add(1)?;
        let output = item(&node, id)?;
        self.next = id;
        self.by_selection.insert(key, id);
        self.by_id.insert(id, node);
        Some(output)
    }
}

fn item(node: &CallNode, id: u64) -> Option<Value> {
    let declaration = &node.callable;
    Some(json!({
        "name": declaration.name,
        "kind": if declaration.member { 6 } else { 12 },
        "detail": declaration.detail,
        "uri": super::uri::file_uri(&node.path)?,
        "range": range(&node.text, declaration.span.start, declaration.span.end)?,
        "selectionRange": range(&node.text, declaration.selection.start, declaration.selection.end)?,
        "data": { "handle": id.to_string() }
    }))
}

fn matches_requested(node: &CallNode, requested: &IncomingItem) -> bool {
    let call = &node.callable;
    super::uri::file_uri(&node.path).as_ref() == Some(&requested.uri)
        && call.name == requested.name
        && range(&node.text, call.span.start, call.span.end) == Some(requested.range)
        && range(&node.text, call.selection.start, call.selection.end)
            == Some(requested.selection_range)
}

impl Registry {
    pub(super) fn prepare(
        &self,
        uri: &Uri,
        text: &str,
        position: Position,
        opened: &OpenSources<'_>,
    ) -> Option<Vec<Value>> {
        let mut handles = self.handles.borrow_mut();
        let previous = handles
            .by_id
            .values()
            .next()
            .map(|node| node.snapshot.clone());
        handles.clear_generation();
        let path = super::uri::file_path(uri)?;
        let target = call_hierarchy::prepare(
            &path,
            text,
            offset(text, position)?,
            opened,
            previous.as_ref(),
        )?;
        Some(vec![handles.register(target)?])
    }

    pub(super) fn relations(
        &self,
        request: RelationsParams,
        incoming: bool,
        opened: &OpenSources<'_>,
    ) -> Option<Vec<Value>> {
        let requested = request.item;
        let mut handles = self.handles.borrow_mut();
        let id = requested.data.handle.parse::<u64>().ok()?;
        let node = handles.by_id.get(&id)?.clone();
        if !matches_requested(&node, &requested) {
            return None;
        }
        // Only a previously-issued trusted path can be read; current source
        // and manifest must exactly match the snapshot shared by all handles.
        let found = call_hierarchy::related(
            &node.path,
            node.callable.selection,
            &node.snapshot,
            incoming,
            opened,
        )?;
        found
            .relations
            .into_iter()
            .map(|relation| {
                let source = if incoming {
                    &relation.node.text
                } else {
                    &found.origin.text
                };
                let ranges = relation
                    .sites
                    .into_iter()
                    .map(|span| range(source, span.start, span.end))
                    .collect::<Option<Vec<_>>>()?;
                let other = handles.register(relation.node)?;
                Some(if incoming {
                    json!({"from":other,"fromRanges":ranges})
                } else {
                    json!({"to":other,"fromRanges":ranges})
                })
            })
            .collect()
    }
}
