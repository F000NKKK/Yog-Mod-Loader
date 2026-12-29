# yog-di

A typed dependency-injection container for Rust composition roots.

A service is a concrete type or trait object, registered once per unqualified or typed qualified identity. A factory
declares its dependency types and receives their typed handles, not the
container. The graph is validated before any factory runs. Resolve at the edge
of an application, inject what was resolved into constructors, and call the
objects themselves afterwards.

```rust
use yog_di::{Arc, ContainerBuilder, Lifetime, dependency};

trait Clock: Send + Sync {
    fn ticks(&self) -> u64;
}

struct FixedClock;
impl Clock for FixedClock {
    fn ticks(&self) -> u64 { 42 }
}

struct Application {
    clock: Arc<dyn Clock>,
}

fn main() -> Result<(), yog_di::Error> {
    let mut builder = ContainerBuilder::new();
    builder.register::<dyn Clock, _, _>(
        Lifetime::Singleton, (), |()| Arc::new(FixedClock),
    )?;
    builder.register::<Application, _, _>(
        Lifetime::Scoped, dependency::<dyn Clock>(),
        |clock| Arc::new(Application { clock }),
    )?;
    let container = builder.build()?;
    let scope = container.scope();
    let app = scope.resolve::<Application>()?;
    assert_eq!(app.clock.ticks(), 42);
    Ok(())
}
```

Native asynchronous activation keeps the concrete futures of typed dependency pairs inside the single erased outer activation, rather than allocating a future per pair or input. Dependencies still resolve in declared order; cancellation and errors retain the same retry semantics. The public boxed dependency-resolution method remains available. Each registration owns one typed factory in the immutable graph. Both sync and async activation borrow that registration, and the async future borrows the same lifetime as the scope. There is no separate per-activation factory reference count or duplicated sync/async closure storage.

Nested dependency pairs support any number of dependencies, e.g.
`(dependency::<A>(), (dependency::<B>(), dependency::<C>()))`.
`try_register` supports fallible activation; failures are not cached.

### Host-owned composition lifetime

For a host that supplies one application-lifetime scope to a component,
`CompositionRoot::build(builder)` validates the graph and owns both its
container and the scope. The component borrows `root.scope()?` for typed
resolution; each root has independent singletons. The host awaits
`root.dispose_async()` before releasing the component: scoped services
finish before singletons, both phases report their failures, and interrupted
waits resume without running completed callbacks again. This is a general
DI primitive, not a game registry or a global service locator.

### Qualified services

Register multiple implementations of the same interface using marker types
(e.g. `Primary` and `Replica`), not string names. Each exact pair has its
own lifetime and participates in the same graph.

```rust,ignore
builder.register_keyed::<dyn Clock, Primary, _, _>(
    Lifetime::Singleton, (), |()| Arc::new(FixedClock),
)?;
builder.register::<Application, _, _>(
    Lifetime::Scoped, keyed_dependency::<dyn Clock, Primary>(),
    |clock| Arc::new(Application { clock }),
)?;
let scoped = builder.build()?.scope();
let clock = scoped.resolve_keyed::<dyn Clock, Primary>()?;
```

Also supported: `keyed_instance`, `try_register_keyed`,
`register_keyed_async`, `try_register_keyed_async`,
`resolve_keyed_async`, and `on_dispose_keyed_async`. Qualifiers can be
arbitrarily nested types; missing qualifiers never fall back to another
implementation. Module merge, dependency cycles and disposal ordering
are checked per exact identity. Keys use a private composite TypeId,
with no diagnostic-string hashing, no extra allocation or lookup table.

### Registration checks

`container.is_registered::<T>()` and `scope.is_registered::<T>()` query
immutable registration metadata without invoking factories. Use
`is_registered_keyed::<T, Key>()` for an exact qualifier. Async services
are reported as registered, with no default fallback. These queries remain
valid after disposal; resolution still requires an open lifetime and the
correct activation mode.

### Feature modules

Implement `Module::load(&self, builder: &mut ContainerBuilder)` to describe a
feature's typed services. `builder.register_module(&module)?` accepts a
concrete module or trait object, including nested modules. Configuration
can be captured by each module's factories:

```rust
use yog_di::{Arc, ContainerBuilder, Error, Lifetime, Module};

struct Clock(u64);
struct ClockModule { ticks: u64 }

impl Module for ClockModule {
    fn load(&self, builder: &mut ContainerBuilder) -> Result<(), Error> {
        let ticks = self.ticks;
        builder.register::<Clock, _, _>(Lifetime::Singleton, (), move |()| {
            Arc::new(Clock(ticks))
        })?;
        Ok(())
    }
}

let mut builder = ContainerBuilder::new();
builder.register_module(&ClockModule { ticks: 42 })?;
let container = builder.build()?;
assert_eq!(container.scope().resolve::<Clock>()?.0, 42);
# Ok::<(), Error>(())
```

All module descriptors are staged before merging; a failed load or duplicate
service leaves the outer composition root unchanged. The first successful
module transfers its staging storage directly into an empty builder. Nested
modules share the same transaction boundary of their outer module. A module
may declare dependencies on services registered later, but can attach
disposers only to its own staged registrations. Build validates the resulting
graph exactly once, and activation/disposal use the ordinary compiled plan,
with no module objects retained in the runtime. Modules are composition-time
code, not an activation or service-locator API; their arbitrary external
side effects are not rolled back.

### Asynchronous activation

`register_async` and `try_register_async` register genuinely asynchronous
factories; `scope.resolve_async::<T>().await` resolves their declared dependency
graph, including synchronous consumers of async dependencies. Synchronous
`resolve` rejects such graphs before running any factory. Concurrent async
resolvers share one activation for a singleton or scope. The cache lock
is released before awaiting; cancelling or failing an activation releases its
reservation and wakes waiters to retry. Waiters that have themselves cancelled
are removed. Successful publication detaches the entire waiter buffer, wakes
its live registrations outside the lock and releases the peak allocation;
failed activation retains reusable slots for retries. Executor-specific waker cloning, replacement, cancellation and
notification never invoke callbacks while holding the cache lock. If the
activation changes while cloning a waker, the waiter rechecks the slot before
registering. In unwinding builds, a panic from one executor wake callback
does not skip the remaining notifications. The first wake panic is resumed
after notifying the waiters, unless activation was already unwinding: in
that case the original activation panic is preserved and the panic hook
still observes the executor panic. Suppressed panic payloads are disposed independently; even a payload destructor that panics cannot interrupt notifications or replace the original activation panic. Sync-only services keep their existing synchronous resolution path;
their factories execute on the caller, even when requested through `resolve_async`.
This API does not require a particular executor.

### Optional activation

Use `scope.try_resolve::<T>()` or
`scope.try_resolve_keyed::<T, Key>()` to receive
`Result<Option<Arc<T>>, Error>`. The async equivalents
`try_resolve_async` and `try_resolve_keyed_async` return the same
result when awaited. Only an absent exact registration yields
`Ok(None)`; a failed factory (including a reported missing dependency),
disposed scope or synchronous resolution of an async-only registration
remains an error. Optional and required requests share the same lifetime
slots, including pending asynchronous activations. No separate probe or
fallback to the unqualified service is performed.

### Asynchronous lifetime disposal

Register an explicit typed asynchronous disposer after registering a cached
(scoped or singleton) service:

```rust,ignore
builder.on_dispose_async::<Connection, _, _>(|connection| async move {
    connection.close().await.map_err(|e| yog_di::Error::disposer::<Connection>(e.to_string()))
})?;
let mut container = builder.build()?;
let mut scope = container.scope();
// Resolve and use the registered services.
scope.dispose_async().await?;
drop(scope);
container.dispose_async().await?;
```

Only successfully activated values are disposed; consumers precede their
dependencies. A scope rejects further resolution once disposal starts. The
root requires exclusive ownership (drop all scopes and cloned roots before
disposing its singleton cache). Disposal callbacks use the original typed
`Arc<T>`; they may release logical resources but do not forcibly destroy
escaped handles. Transient services remain caller-owned.

A cancelled wait retains the pinned callback in the scope or root. A later
call resumes it exactly once; reported failures are aggregated, including
callback creation, polling and destruction panics in unwinding builds,
including destruction of a cached value without a callback. The remaining
services still drain, and a failure before destruction is retained. Captured payloads are disposed independently: a second panic in a payload destructor cannot replace the original diagnostic or prevent the remaining teardown.
In unwinding builds, implicit lifetime release drains the remaining cached handles in reverse dependency order even when a user destructor or an abandoned disposer panics. The first panic resumes after release unless an outer unwind is already active. Synchronous `Drop` still only releases handles: it never secretly blocks,
starts an executor or runs async callbacks. Explicitly await disposal before
dropping the owner to guarantee teardown. DI reuses the caller's executor;
the existing `yog-script-runtime` scheduler is covered by an
integration test, without adding it as a production dependency.

- **Transient:** each resolve constructs a new service handle.
- **Scoped:** one service for the lifetime of a particular scope.
- **Singleton:** shared by scopes that belong to one container, not process-wide.

Cycles, missing registrations, duplicates and a singleton that depends on a
scoped service (including indirectly) are errors. Scopes release their cached
handles with consumers before dependencies. All returned handles follow normal
`Arc` ownership: retaining a handle beyond a scope deliberately keeps the
service alive.

This crate does not extend the Yog ABI, replace the service bus, or transfer
Rust/JVM objects across language boundaries. The container has no global
registry and performs no lookup in a service's own methods.

### A shared native host scope

With the experimental runtime-linked generator, a checked Yog Script member
can expose a typed lookup without building a second container:

```csharp
using System.DependencyInjection;

public sealed class HostServices {
    public static Shared<Clock> Clock(in Scope scope) => scope.Resolve<Clock>();

    public readonly i32 Read(in Scope scope, i32 delta) {
        let clock = scope.Resolve<Clock>();
        return ReadShared(in clock, delta);
    }

    public readonly i32 ReadShared(in Shared<Clock> clock, i32 delta) {
        return clock.Value.Read(delta) + clock.Value.Ticks;
    }
}
```

Generate the service and its consumer together and link `yog-di` and
`yog-script-runtime`. The generated Rust signature takes `&yog_di::Scope`
and returns `yog_di::Arc<YsClock>`. The host registers the same generated
`YsClock` type in its existing `ContainerBuilder`, then calls the generated
member with its own scope. `ResolveKeyed<Clock, Primary>()` similarly uses
the existing typed qualifier, cache, disposal and activation graph. Rust and
native YS receive the identical shared object, not copies or a secondary
registry.

The runtime-linked subset requires direct synchronous resolution of a
concrete generated sealed class, value record, or supported scalar and
a concrete qualifier. A readonly instance or static scalar consumer
may retain one immutable local handle and use its Value as a typed
read-only borrow (or read a scalar or value record). A method receiving
`in Shared<T>` borrows the existing host Arc directly as `&Arc<T>`,
without lookup, cloning, or reference-count traffic. The handle remains
the host Arc: no extra allocation/registry or duplicate resolution is
introduced.
A concrete sealed class can also store private readonly `Shared<T>` fields
initialized by a single explicit move from an owned constructor parameter.
The generated Rust constructor consumes the original `Arc<T>` from the
host's typed factory inputs, retaining no Scope or service locator.
Readonly methods and computed properties borrow that field directly.
For example:

```csharp
public sealed class Reader {
    private readonly Shared<Clock> _clock;

    public Reader(Shared<Clock> clock) {
        _clock = move clock;
    }

    public readonly i32 Ticks => _clock.Value.Ticks;
}
```

```rust,ignore
builder.register::<YsReader, _, _>(
    Lifetime::Scoped,
    dependency::<YsClock>(),
    |clock| Arc::new(YsReader::new(clock)),
)?;
```

The same constructor may be called directly from a native YS scalar consumer
with an in Scope parameter:

```csharp
public readonly i32 Read(in Scope scope) {
    let clock = scope.Resolve<Clock>();
    let reader = new Reader(move clock);
    return reader.Ticks;
}
```

The generated constructor consumes the already resolved, immutable local
handle without another lookup, clone or heap allocation for the reader.
Implicit copies, moves from borrowed handles, and uses after transfer are
rejected. General aliasing, mutable or escaping shared service values are
not supported yet. Missing/disposed/async-required services retain the
existing resolution failure; an authored adapter faults rather than
fabricating a value. JVM uses its existing independent YS container; sharing
objects between a JVM and Rust process or runtime is not supported by this
binding. General source-level registration and async native DI lowering
remain subsequent work.

### Native asynchronous scope lease

For an opt-in runtime-linked native adapter, an owned `Shared<Scope>`
keeps the existing Rust scope alive across suspension:

```csharp
public static async Task<Shared<Clock>> ResolveClock(Shared<Scope> scope)
    => await scope.Value.ResolveAsync<Clock>();
```

The generated Rust function consumes `Arc<yog_di::Scope>` and returns
`yog_script_runtime::Task<YsClock>`. The runtime Task already observes an
Arc result, so the existing service handle is published directly rather than
wrapping it in another Arc. On the host, create the scope with
`Arc::new(container.scope())`, enter the existing scheduler for pending
work, and pass an owned clone when retaining the scope locally.
`ResolveKeyedAsync<Clock, Primary>()` uses the same typed key and cache.
A synchronous registration can still complete on the invoking thread;
a suspending registration uses that same graph and scheduler.

The frame releases its scope lease on completion/failure or scheduler
cancellation. Scope disposal still requires exclusive ownership (for
example, `Arc::get_mut` after pending activations finish); escaped service
handles remain valid. Dropping an observer does not cancel the activation.
This checked slice supports direct awaits in static adapters returning
`Task<Shared<T>>` for the supported concrete scalar/class/record types.
Borrowed scopes cannot escape into a native task, and general authored
async DI composition/registration or JVM↔Rust object sharing remains
separate work.

Synchronous cached resolution clones the typed service handle directly under
the existing slot lock. It does not increment and decrement an intermediate
type-erased owner. The same guarantee applies to a sync-only graph reached
through async resolution; activation, lifetime identity and disposal are unchanged.

Already-activated asynchronous singleton and scoped slots now clone the typed
Arc directly as well, including trait objects and keyed services. The erased
wrapper stays in the slot; a type mismatch does not reactivate the service.
The activation/publication, waiter and disposal rules are unchanged. In a
local Rust 1.100 x86-64 release measurement (262144 resolutions per trial,
alternating order, median of nine trials), cached async singleton resolution
was 63.091/63.321 → 54.791/53.126 ns and keyed scoped async resolution
was 62.921/63.985 → 54.345/52.174 ns. This measures cached public API resolution,
not activation, scheduling or application throughput. Reproduce with
`cargo test -p yog-di --release --test async_cached_bench -- --ignored --nocapture`.
