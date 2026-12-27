//! Immutable activation plan, validated once before resolving any service.

use std::any::Any;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use yog_sync::Mutex;

use crate::{
    Arc, Error, Lifetime, ResolveFuture, Scope, ServiceKey,
    async_slot::AsyncSlot,
    caught_panic::CaughtPanic,
    disposal::{Disposal, Disposer},
};

pub(crate) type Erased = Arc<dyn Any + Send + Sync>;
type Factory = Box<dyn Fn(&Scope) -> Result<Erased, Error> + Send + Sync>;
type AsyncFactory = Box<dyn for<'a> Fn(&'a Scope) -> ResolveFuture<'a, Erased> + Send + Sync>;

pub(crate) struct Entry {
    pub(crate) key: ServiceKey,
    pub(crate) lifetime: Lifetime,
    pub(crate) cache_index: usize,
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
    pub(crate) singletons: Vec<Slot>,
    pub(crate) requires_async: Vec<bool>,
    // Dense slot indices follow dependency order within each lifetime.
    singleton_order: Vec<usize>,
    pub(crate) scoped_order: Vec<usize>,
    pub(crate) closed: bool,
    // Pending disposer futures are Send, not necessarily Sync; exclusive
    // disposal uses get_mut and never holds this lock across await.
    disposal: Mutex<Option<Box<Disposal>>>,
}

impl Graph {
    pub(crate) fn new(
        mut entries: Vec<Entry>,
        indexes: HashMap<ServiceKey, usize>,
    ) -> Result<Self, Error> {
        let edges = dependency_indexes(&entries, &indexes)?;
        let order = topological_order(&entries, &edges)?;
        check_captive(&entries, &edges, &order)?;
        let requires_async = async_requirements(&entries, &edges, &order);
        let (singleton_order, scoped_order) = cache_orders(&mut entries, &order);
        let singletons = slots(&requires_async, &singleton_order);
        Ok(Self {
            entries,
            indexes,
            singletons,
            requires_async,
            singleton_order,
            scoped_order,
            closed: false,
            disposal: Mutex::new(None),
        })
    }

    pub(crate) async fn dispose_async(&mut self) -> Result<(), Error> {
        self.closed = true;
        let disposal = self
            .disposal
            .get_mut()
            .get_or_insert_with(|| Box::new(Disposal::new(self.singletons.len())));
        disposal
            .drain(&mut self.singletons, &self.entries, &self.singleton_order)
            .await
    }

    pub(crate) fn contains(&self, key: ServiceKey) -> bool {
        self.indexes.contains_key(&key)
    }

    pub(crate) fn index(&self, key: ServiceKey) -> Result<usize, Error> {
        self.find_index(key).ok_or(Error::MissingService {
            service: key,
            required_by: None,
        })
    }

    pub(crate) fn find_index(&self, key: ServiceKey) -> Option<usize> {
        self.indexes.get(&key).copied()
    }
}

/// Compile each cached entry's dense slot index once. Keeping the original
/// dependency order within each lifetime preserves reverse teardown through
/// transient dependencies without storing their unused slots.
fn cache_orders(entries: &mut [Entry], order: &[usize]) -> (Vec<usize>, Vec<usize>) {
    let mut singleton = Vec::new();
    let mut scoped = Vec::new();
    for index in order.iter().copied() {
        let entry = &mut entries[index];
        let lifetime_order = match entry.lifetime {
            Lifetime::Singleton => &mut singleton,
            Lifetime::Scoped => &mut scoped,
            Lifetime::Transient => continue,
        };
        entry.cache_index = lifetime_order.len();
        lifetime_order.push(index);
    }
    (singleton, scoped)
}

/// Allocate exactly the slots owned by this lifetime, including zero.
pub(crate) fn slots(requires_async: &[bool], order: &[usize]) -> Vec<Slot> {
    order
        .iter()
        .map(|&index| Slot::new(requires_async[index]))
        .collect()
}

pub(crate) fn release(disposal: Option<Box<Disposal>>, slots: &mut [Slot]) {
    // Abandon an unfinished disposer before releasing the corresponding
    // dependency slots. A panicking user destructor must not skip the
    // remaining reverse-order releases, including during an outer unwind.
    let mut first_panic = catch_unwind(AssertUnwindSafe(|| drop(disposal)))
        .err()
        .map(CaughtPanic::new);
    for slot in slots.iter_mut().rev() {
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| drop(slot.take()))) {
            let panic = CaughtPanic::new(payload);
            if first_panic.is_none() {
                first_panic = Some(panic);
            }
        }
    }
    // Never replace an already-unwinding factory/user panic.
    if let Some(payload) = first_panic
        && !std::thread::panicking()
    {
        payload.resume();
    }
}

impl Drop for Graph {
    fn drop(&mut self) {
        release(self.disposal.get_mut().take(), &mut self.singletons);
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
