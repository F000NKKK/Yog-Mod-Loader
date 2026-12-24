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
    let scope = builder.Build().CreateScope();
    let model = scope.Resolve<WorkbenchViewModel>();
    return model.Value.Calculate();
}
```

Registration keys are local `System.Type` values (including closed generic
types), not strings or ABI identifiers. Missing/duplicate registrations, graph
cycles, and singleton factories capturing scoped services, even indirectly,
raise a diagnostic panic during composition. Successful cached activation uses
the existing thread-safe `Once<T>`; a factory which panics has not populated
its slot. Failed registrations are not silently replaced.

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
waiters. Later calls may retry. The native Rust `yog-di` contract follows the
same rules, but the object-based Yog Script library is currently JVM-only.

Disposing a scope releases its scoped cache and forbids subsequent resolution.
A caller can still intentionally retain a returned `Shared<T>`: the object's
lifetime follows existing Yog Script ownership/GC rules, not a forced destructor.
Complete active work before disposing its scope. The container does not invoke
arbitrary resource disposal on escaped handles; that belongs to the owner.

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

The authored Yog Script JVM container currently has asynchronous activation
and synchronous scope release. Implementing its corresponding
`IAsyncDisposable` lifetime protocol (including in-flight activations,
closed-root handling and dependency order) is the next layer; this native
step does not claim that cross-backend disposal parity is complete.
