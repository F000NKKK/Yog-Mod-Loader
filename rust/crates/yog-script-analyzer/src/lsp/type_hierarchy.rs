//! LSP type hierarchy with opaque, session-local item identity.
use std::collections::BTreeMap;

use crate::script::{HierarchyLocation, HierarchySnapshot, LocatedHierarchy, OpenSources};
use lsp_types::{Position, SymbolKind, Uri};
use serde_json::{Value, json};
use yog_script_analyze::OutlineKind;

#[derive(Default)]
pub(super) struct State {
    generation: u64,
    active: Option<Active>,
}
struct Active {
    snapshot: HierarchySnapshot,
    items: Vec<HierarchyLocation>,
    graphs: BTreeMap<usize, LocatedHierarchy>,
}

impl State {
    pub(super) fn prepare(
        &mut self,
        uri: &Uri,
        text: &str,
        position: Position,
        opened: &OpenSources<'_>,
    ) -> Option<Vec<Value>> {
        self.active = None;
        self.generation = self.generation.checked_add(1)?;
        let path = super::uri::file_path(uri)?;
        let offset = super::document::offset(text, position)?;
        let snapshot = HierarchySnapshot::capture(&path, opened)?;
        if snapshot.text(&snapshot.current)? != text {
            return None;
        }
        let query = snapshot.query(&snapshot.current, offset)?;
        if !snapshot.unchanged(opened) {
            return None;
        }
        let mut active = Active {
            snapshot,
            items: Vec::new(),
            graphs: BTreeMap::new(),
        };
        let item = active.register(query.target.clone(), self.generation)?;
        active.graphs.insert(0, query);
        self.active = Some(active);
        Some(vec![item])
    }

    pub(super) fn expand(
        &mut self,
        item: &Value,
        parents: bool,
        opened: &OpenSources<'_>,
    ) -> Option<Vec<Value>> {
        let active = self.active.as_mut()?;
        if item.pointer("/data/generation")?.as_str()? != self.generation.to_string() {
            return None;
        }
        let id = usize::try_from(item.pointer("/data/id")?.as_u64()?).ok()?;
        let location = active.items.get(id)?.clone();
        let expected = active.item(&location, id, self.generation)?;
        // Clients may omit optional presentation fields, but cannot replace
        // the immutable semantic identity or range associated with this token.
        if ["name", "kind", "uri", "range", "selectionRange"]
            .iter()
            .any(|key| item.get(*key) != expected.get(*key))
            || !active.snapshot.unchanged(opened)
        {
            return None;
        }
        let graph = match active.graphs.entry(id) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                let graph = active
                    .snapshot
                    .query(&location.source, location.selection.start as usize)?;
                if graph.target != location {
                    return None;
                }
                entry.insert(graph)
            }
        };
        if !active.snapshot.unchanged(opened) {
            return None;
        }
        let next = if parents {
            graph.supertypes.clone()
        } else {
            graph.subtypes.clone()
        };
        Some(
            next.into_iter()
                .filter_map(|location| active.register(location, self.generation))
                .collect(),
        )
    }
}

impl Active {
    fn register(&mut self, location: HierarchyLocation, generation: u64) -> Option<Value> {
        let id = self
            .items
            .iter()
            .position(|old| *old == location)
            .unwrap_or(self.items.len());
        let item = self.item(&location, id, generation)?;
        if id == self.items.len() {
            self.items.push(location);
        }
        Some(item)
    }

    fn item(&self, location: &HierarchyLocation, id: usize, generation: u64) -> Option<Value> {
        let text = self.snapshot.text(&location.source)?;
        let uri = super::uri::file_uri(&self.snapshot.path(&location.source)?)?;
        let kind = match location.kind {
            OutlineKind::Class => SymbolKind::CLASS,
            OutlineKind::Struct => SymbolKind::STRUCT,
            OutlineKind::Interface => SymbolKind::INTERFACE,
            OutlineKind::Enum => SymbolKind::ENUM,
            _ => return None,
        };
        let mut item = json!({
            "name": location.name, "kind": kind, "uri": uri,
            "range": super::document::range(text, location.span.start, location.span.end)?,
            "selectionRange": super::document::range(text, location.selection.start, location.selection.end)?,
            "data": { "generation": generation.to_string(), "id": id },
        });
        if location.arity != 0 {
            item["detail"] = json!(format!("arity {}", location.arity));
        }
        Some(item)
    }
}
