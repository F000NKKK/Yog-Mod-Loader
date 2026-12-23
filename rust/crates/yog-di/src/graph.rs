//! Immutable activation plan, validated once before resolving any service.

use std::any::Any;
use std::collections::HashMap;

use yog_sync::Mutex;

use crate::{Arc, Error, Lifetime, Scope, ServiceKey};

pub(crate) type Erased = Arc<dyn Any + Send + Sync>;
type Factory = Box<dyn Fn(&Scope) -> Result<Erased, Error> + Send + Sync>;

pub(crate) struct Entry {
    pub(crate) key: ServiceKey,
    pub(crate) lifetime: Lifetime,
    pub(crate) dependencies: Vec<ServiceKey>,
    pub(crate) create: Factory,
}

/// A fallible activation is retried and only a successful handle is cached.
pub(crate) type Slot = Mutex<Option<Erased>>;

pub(crate) struct Graph {
    pub(crate) entries: Vec<Entry>,
    indexes: HashMap<ServiceKey, usize>,
    pub(crate) singletons: Vec<Option<Slot>>,
    // Dependencies precede their consumers, making release deterministic.
    pub(crate) order: Vec<usize>,
}

impl Graph {
    pub(crate) fn new(
        entries: Vec<Entry>,
        indexes: HashMap<ServiceKey, usize>,
    ) -> Result<Self, Error> {
        let edges = dependency_indexes(&entries, &indexes)?;
        let order = topological_order(&entries, &edges)?;
        check_captive(&entries, &edges, &order)?;
        let singletons = slots(&entries, Lifetime::Singleton);
        Ok(Self {
            entries,
            indexes,
            singletons,
            order,
        })
    }

    pub(crate) fn index(&self, key: ServiceKey) -> Result<usize, Error> {
        self.indexes
            .get(&key)
            .copied()
            .ok_or(Error::MissingService {
                service: key,
                required_by: None,
            })
    }
}

/// Allocates a cache slot only for each entry of the specified lifetime.
pub(crate) fn slots(entries: &[Entry], lifetime: Lifetime) -> Vec<Option<Slot>> {
    entries
        .iter()
        .map(|entry| (entry.lifetime == lifetime).then(|| Mutex::new(None)))
        .collect()
}

pub(crate) fn release(slots: &mut [Option<Slot>], order: &[usize]) {
    // Drop consumers first; escaped Arc handles still obey Rust ownership.
    for index in order.iter().rev().copied() {
        if let Some(slot) = slots[index].as_mut() {
            drop(slot.get_mut().take());
        }
    }
}

impl Drop for Graph {
    fn drop(&mut self) {
        release(&mut self.singletons, &self.order);
    }
}

fn dependency_indexes(
    entries: &[Entry],
    indexes: &HashMap<ServiceKey, usize>,
) -> Result<Vec<Vec<usize>>, Error> {
    entries
        .iter()
        .map(|entry| {
            entry
                .dependencies
                .iter()
                .map(|service| {
                    indexes.get(service).copied().ok_or(Error::MissingService {
                        service: *service,
                        required_by: Some(entry.key),
                    })
                })
                .collect()
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Visit {
    New,
    Active,
    Done,
}

struct Frame {
    node: usize,
    edge: usize,
}

fn topological_order(entries: &[Entry], edges: &[Vec<usize>]) -> Result<Vec<usize>, Error> {
    let mut visit = vec![Visit::New; entries.len()];
    let mut order = Vec::with_capacity(entries.len());
    let mut stack = Vec::new();
    for root in 0..entries.len() {
        if visit[root] != Visit::New {
            continue;
        }
        enter(root, &mut visit, &mut stack);
        while let Some(frame) = stack.last_mut() {
            let node = frame.node;
            let Some(dependency) = edges[node].get(frame.edge).copied() else {
                visit[node] = Visit::Done;
                order.push(node);
                stack.pop();
                continue;
            };
            frame.edge += 1;
            match visit[dependency] {
                Visit::New => enter(dependency, &mut visit, &mut stack),
                Visit::Active => return Err(cycle(entries, &stack, dependency)),
                Visit::Done => {}
            }
        }
    }
    Ok(order)
}

fn enter(node: usize, visit: &mut [Visit], stack: &mut Vec<Frame>) {
    visit[node] = Visit::Active;
    stack.push(Frame { node, edge: 0 });
}

fn cycle(entries: &[Entry], stack: &[Frame], repeated: usize) -> Error {
    let mut path: Vec<ServiceKey> = stack
        .iter()
        .skip_while(|frame| frame.node != repeated)
        .map(|frame| entries[frame.node].key)
        .collect();
    path.push(entries[repeated].key);
    Error::Cycle(path)
}

/// With postorder already known, each node can record the first edge which
/// leads to a scoped dependency, including through transient intermediates.
fn check_captive(entries: &[Entry], edges: &[Vec<usize>], order: &[usize]) -> Result<(), Error> {
    let mut scoped = vec![None; entries.len()];
    for node in order.iter().copied() {
        if entries[node].lifetime == Lifetime::Scoped {
            scoped[node] = Some(node);
            continue;
        }
        let next = edges[node]
            .iter()
            .copied()
            .find(|dependency| scoped[*dependency].is_some());
        scoped[node] = next;
        if entries[node].lifetime == Lifetime::Singleton && next.is_some() {
            return Err(Error::CaptiveDependency(scoped_path(
                entries, &scoped, node,
            )));
        }
    }
    Ok(())
}

fn scoped_path(entries: &[Entry], scoped: &[Option<usize>], mut node: usize) -> Vec<ServiceKey> {
    let mut path = vec![entries[node].key];
    while let Some(next) = scoped[node] {
        if node == next {
            break;
        }
        path.push(entries[next].key);
        node = next;
    }
    path
}
