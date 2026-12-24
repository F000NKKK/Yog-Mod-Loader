//! Immutable activation plan, validated once before resolving any service.

use std::any::Any;
use std::collections::HashMap;

use yog_sync::Mutex;

use crate::{
    Arc, Error, Lifetime, ResolveFuture, Scope, ServiceKey,
    async_slot::AsyncSlot,
    disposal::{Disposal, Disposer},
};

pub(crate) type Erased = Arc<dyn Any + Send + Sync>;
type Factory = Box<dyn Fn(&Scope) -> Result<Erased, Error> + Send + Sync>;
type AsyncFactory = Box<dyn for<'a> Fn(&'a Scope) -> ResolveFuture<'a, Erased> + Send + Sync>;

pub(crate) struct Entry {
    pub(crate) key: ServiceKey,
    pub(crate) lifetime: Lifetime,
    pub(crate) dependencies: Vec<ServiceKey>,
    pub(crate) create: Option<Factory>,
    pub(crate) create_async: AsyncFactory,
    pub(crate) dispose: Option<Disposer>,
}

/// A fallible activation is retried and only a successful handle is cached.
pub(crate) enum Slot {
    Sync(Mutex<Option<Erased>>),
    Async(Box<AsyncSlot>),
}

impl Slot {
    fn new(requires_async: bool) -> Self {
        if requires_async {
            Self::Async(Box::default())
        } else {
            Self::Sync(Mutex::new(None))
        }
    }

    pub(crate) fn take(&mut self) -> Option<Erased> {
        match self {
            Self::Sync(slot) => slot.get_mut().take(),
            Self::Async(slot) => slot.take(),
        }
    }
}

pub(crate) struct Graph {
    pub(crate) entries: Vec<Entry>,
    indexes: HashMap<ServiceKey, usize>,
    pub(crate) singletons: Vec<Option<Slot>>,
    pub(crate) requires_async: Vec<bool>,
    // Dependencies precede their consumers, making release deterministic.
    pub(crate) order: Vec<usize>,
    pub(crate) closed: bool,
    // Pending disposer futures are Send, not necessarily Sync; exclusive
    // disposal uses get_mut and never holds this lock across await.
    disposal: Mutex<Option<Box<Disposal>>>,
}

impl Graph {
    pub(crate) fn new(
        entries: Vec<Entry>,
        indexes: HashMap<ServiceKey, usize>,
    ) -> Result<Self, Error> {
        let edges = dependency_indexes(&entries, &indexes)?;
        let order = topological_order(&entries, &edges)?;
        check_captive(&entries, &edges, &order)?;
        let requires_async = async_requirements(&entries, &edges, &order);
        let singletons = slots(&entries, &requires_async, Lifetime::Singleton);
        Ok(Self {
            entries,
            indexes,
            singletons,
            requires_async,
            order,
            closed: false,
            disposal: Mutex::new(None),
        })
    }

    pub(crate) async fn dispose_async(&mut self) -> Result<(), Error> {
        self.closed = true;
        let disposal = self
            .disposal
            .get_mut()
            .get_or_insert_with(|| Box::new(Disposal::new(self.order.len())));
        disposal
            .drain(&mut self.singletons, &self.entries, &self.order)
            .await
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
pub(crate) fn slots(
    entries: &[Entry],
    requires_async: &[bool],
    lifetime: Lifetime,
) -> Vec<Option<Slot>> {
    entries
        .iter()
        .zip(requires_async)
        .map(|(entry, requires_async)| {
            (entry.lifetime == lifetime).then(|| Slot::new(*requires_async))
        })
        .collect()
}

pub(crate) fn release(slots: &mut [Option<Slot>], order: &[usize]) {
    // Drop consumers first; escaped Arc handles still obey Rust ownership.
    for index in order.iter().rev().copied() {
        if let Some(slot) = slots[index].as_mut() {
            drop(slot.take());
        }
    }
}

impl Drop for Graph {
    fn drop(&mut self) {
        drop(self.disposal.get_mut().take());
        release(&mut self.singletons, &self.order);
    }
}

/// A synchronous entry may consume async dependencies, but then it must
/// itself be resolved asynchronously. The validated postorder propagates
/// that requirement before any user factory executes.
fn async_requirements(entries: &[Entry], edges: &[Vec<usize>], order: &[usize]) -> Vec<bool> {
    let mut required = vec![false; entries.len()];
    for node in order.iter().copied() {
        required[node] =
            entries[node].create.is_none() || edges[node].iter().any(|dep| required[*dep]);
    }
    required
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
