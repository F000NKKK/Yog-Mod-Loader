# Dependency injection

Use a composition root to build an application and pass dependencies through its
constructors. Do not locate services inside tick loops, UI drawing, or simulation
code. This is local composition, not the mod service bus: Rust and JVM objects
stay in their own execution environment; `[Service]` / `[Provide]` and Rust's
existing typed exports remain the cross-language contract.

## Yog Script (JVM)

`System.DependencyInjection` provides explicit typed factories and three
lifetimes. A singleton belongs to one built container, scoped activations to one
scope, and transient factories run at each resolution. Dependencies use
`Dependencies.Of<T>()` and typed pairs composed by `Dependencies.Pair`.
Factories receive the declared typed `Shared<T>` handles, not a resolver.

```ys
using System.DependencyInjection;

public readonly interface IClock {
    readonly i32 Ticks();
}

public readonly sealed class FixedClock : IClock {
    public readonly i32 Ticks() => 42;
}

public readonly sealed class WorkbenchViewModel(Shared<IClock> clock) {
    public readonly i32 Calculate() => clock.Value.Ticks() * 2;
}

i32 Run() {
    let mut builder = new ContainerBuilder();
    builder.Register<IClock>(Lifetime.Singleton, () => new Shared<IClock>(new FixedClock()));
    builder.Register<WorkbenchViewModel, Shared<IClock>>(
        Lifetime.Scoped, Dependencies.Of<IClock>(),
        clock => new Shared<WorkbenchViewModel>(new WorkbenchViewModel(clock)));
    using (let root = builder.Build()) {
        using (let scope = root.CreateScope()) {
            let model = scope.Resolve<WorkbenchViewModel>();
            return model.Value.Calculate();
        }
    }
}
```

Registration keys are local `System.Type` values (including closed generic
types), not strings or ABI identifiers. Missing/duplicate registrations, graph
cycles, and singleton factories capturing scoped services, even indirectly,
raise a diagnostic panic during composition. Successful cached activation uses
the existing thread-safe `Once<T>`; a factory which panics has not populated
its slot. Failed registrations are not silently replaced.

### Feature modules

Group registrations into an Autofac-style `Module` or implement `IModule`
directly. A readonly module may carry configuration; it only receives a
temporary composition builder by mutable reference.

```ys
using System.DependencyInjection;

public readonly sealed class ClockModule : Module {
    public override readonly void Load(ref ContainerBuilder builder) {
        builder.Register<IClock>(Lifetime.Singleton,
            () => new Shared<IClock>(new FixedClock()));
    }
}
```

At the composition root, call `builder.RegisterModule(new ClockModule())`.
Other modules can register the ViewModel which depends on IClock, in either
order. A module can register nested modules, synchronous or async factories,
and typed cleanup callbacks for its own cached registrations. Each load
stages descriptors separately. If loading fails, or any of its keys would
collide with the parent, no descriptors merge. External effects from a
user-authored Load are not a transaction. Builder composition is exclusive,
not a concurrent service-activation API. Dependencies across all modules
are validated in Build; no module object is walked during resolving or
releasing services.

Rust's `yog-di::Module` trait is the same composition contract, with
`ContainerBuilder::register_module(&module)`. The first loaded module can
transfer its entire descriptor storage directly into an empty builder.
The resulting graph, lifetimes, activation and disposal routes are
unchanged. This is native Rust host support and actual authored JVM
support, not yet native lowering of arbitrary Yog Script DI objects.

Cross-module tests compose nested modules in reverse dependency order,
share a pending asynchronous singleton across scopes, verify reverse
cleanup, reject duplicate/failed/nested merges without partial entries,
and detect a cycle crossing two modules. The JVM fixture also uses a
direct IModule implementation.

Local AMD EPYC 9V45/Rust 1.100 release benchmark (CPU 3, 32 services,
4096 build/drop operations and 1,048,576 cached resolutions, median of
nine). The initial module merge took 8.078 µs/build vs 7.167 direct.
Transferring the first module's descriptor storage reduced it to 7.244 µs
vs 7.186 direct. Repeated ABBA measurements: initial merge 8.438 / 8.463
µs, transfer 7.650 / 7.304 µs; cached resolutions 49–55 ns across both
forms. This is composition/cache timing, not an overall mod speedup.

### Asynchronous activation

Register suspending factories with `RegisterAsync<T>` (or the typed dependency
form `RegisterAsync<T,TInput>`), returning a `Task<Shared<T>>`. The existing
`Dependencies.Of` and `Dependencies.Pair` can resolve async dependencies as well.
`await scope.ResolveAsync<T>()` activates the graph; `Resolve<T>()` rejects any
transitively asynchronous registration before invoking a factory. Sync-only
registrations retain their existing synchronous `Once<T>` path.

Async cached entries use one `AsyncOnce<T>` reservation. The factory starts
outside the cache lock, concurrent callers await the same activation, and a
fault releases the reservation and propagates the original failure to existing
waiters. Later calls may retry. On the JVM a logical recursive lookup is
rejected immediately. Independently initiated cached factories can also
form an asynchronous wait cycle: each actual suspended state machine,
reservation and DI lifetime forwarding task owns its pending dependency.
The short graph gate checks and inserts a wait edge atomically; it does
not run user callbacks or acquire Task monitors. Completion and resumption
retire the edge. A discarded lookup or child task is not treated as an
await by its parent; pending independent callers still share the cache.
The cycle faults the affected activations and releases their reservations.
This covers direct and generated async awaits in the activation flow,
including uncaptured DI observation and combinators with a single actual
pending dependency. A fail-fast JVM `Task.WhenAll` with independent pending
inputs does not initially require any one of them: another can still fail.
After the successful companions retire, the last actual pending input
(including repeated handles and ConfigureAwait views) becomes a necessary
wait edge. A closing cycle faults the join, retires its observers and
releases both failed activation reservations for retry. The ordinary
distinct-input path tracks two live witnesses without a per-join map;
two canonical alias groups also require no map; a distinct-target count
is allocated only for alias groups spanning more than two actual targets.
No graph gate is held while publishing the error. This is not a general
dynamic solver for arbitrary pre-existing tasks, multi-target cycles,
blocking waits, transient-only cycles or native cross-flow cycles. The native Rust `yog-di` cache contract retains
its own retry and shared-result behavior; the object-based Yog Script
library is currently JVM-only.

### Asynchronous scoped and singleton teardown (JVM)

Register an explicitly owned cleanup operation with
`builder.OnDisposeAsync<T>(handle => handle.Value.CloseAsync())` after a
scoped or singleton registration. `await scope.DisposeAsync()` closes
admission and drains only successfully activated scoped services;
`await container.DisposeAsync()` drains activated singletons. Both use a
reverse dependency plan built at container construction, containing
only registrations with cleanup callbacks. No factory is run during teardown. A caller must first quiesce its active resolutions;
disposal during activation fails without closing the scope, so a later
attempt may succeed. This is the JVM counterpart of the Rust exclusive
borrow requirement. The drain never holds the lifetime/cache lock across
a user callback or suspension, shares one terminal task with concurrent
disposal callers, and collects callback failures without skipping later
services. Disposers must not await their own lifetime's disposal.
`Dispose()` explicitly waits for the same drain; use async where blocking
is undesirable.

Close child scopes before closing the root. Root disposal fails without
closing admission while a live child is open or draining. A concurrent
scope creation either acquires a lifetime before closure (so root closure
must be retried) or is rejected; it cannot cross an accepted root close.
An already-terminal child disposal releases its root admission even when a
cleanup callback failed. The root keeps weak references to live child
gates, so an unreachable idle scope is not retained solely by the root.
Pending activation and disposal continuations retain their own gate until
completion. This is not implicit disposal by garbage collection: explicitly
close scopes for deterministic cleanup, using nested `await using` where
appropriate.

A returned `Shared<T>` remains an owner even after the scoped cache is
released. Explicit cleanup is logical resource teardown, not a forced
destructor. Transient services remain caller-owned; registering cleanup
on a transient is rejected.

This authored library currently requires the JVM compiler. The interpreter used
by `yog test` cannot evaluate `typeof(T)` yet; it is not claimed to support DI.
The scalar-only native Yog Script backend likewise cannot run this object-based
library. There is no automatic JNI fallback. Constructor reflection/autowiring
and integration with module hot-reload lifetimes are not part of this initial
local container.

## Native explicit asynchronous lifetime teardown

The Rust container now accepts a typed `on_dispose_async` callback for
scoped and singleton registrations. The scope or exclusive root owns a
resumable drain plan over the existing validated reverse dependency order.
Only activated cache entries are processed; same callback futures persist
across a dropped disposal wait, and errors are accumulated until the drain
finishes. Existing `Arc` ownership and synchronous Drop semantics are not
changed: logical teardown is opt-in and explicitly awaited. The integration
test runs this path on `yog-script-runtime` without coupling the published DI
crate to a particular executor.

The authored JVM container uses the same explicit scoped and singleton
teardown contract, with live-scope admission rather than a Rust exclusive
borrow. Full native Yog Script object lowering remains separate work; this
does not imply cross-backend object ABI parity.


## Qualified service identities

Marker types select distinct implementations in one graph, e.g.:

```ys
builder.RegisterKeyed<IClock, PrimaryClock>(Lifetime.Singleton,
    () => new Shared<IClock>(new FixedClock()));
builder.Register<WorkbenchViewModel, Shared<IClock>>(Lifetime.Scoped,
    Dependencies.Keyed<IClock, PrimaryClock>(),
    clock => new Shared<WorkbenchViewModel>(new WorkbenchViewModel(clock)));
let clock = scope.ResolveKeyed<IClock, PrimaryClock>();
```

The JVM uses its existing interned reified Type identity for a private
library composite marker; dependency declarations capture that exact key
once at composition. Rust uses a private composite TypeId in its existing
ServiceKey, so no additional graph, cache, dictionary or allocator is
introduced. Both provide keyed sync/async registration, exact resolution
and asynchronous disposal. Arbitrarily nested closed qualifier types are
supported by the type system. Missing qualifiers do not fall back;
duplicates, cycles, captive scopes and transactional module merges operate
on the exact pair. Explicit runtime value keys are not implemented.

Native Rust key equality and hashing use TypeId alone; diagnostic type names
do not participate. On AMD EPYC 9V45/Rust 1.100, pinned CPUs 3/4, local release
median of nine 262144 cached resolutions (alternating qualified and ordinary):
ordinary 57.647/58.890 → 39.122/40.389 ns; deeply nested qualified
91.670/95.565 → 39.296/40.163 ns. Baseline is the initial same keyed
implementation with derived name+TypeId hash, not a released product.
No JVM or full-application timing claim.

Rust and authored YS→JVM can each construct their own container today.
A shared Rust/YS→Rust container must lower to the existing yog-di graph;
a shared JVM↔Rust container requires an explicit inter-runtime ownership and
service identity contract. Neither shared cross-language route is claimed
by this phase.
