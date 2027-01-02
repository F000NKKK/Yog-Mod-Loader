# Versioned Yog SDK selection

The project chooses one SDK release, not four unrelated `PATH` programs:

```toml
[sdk]
version = "<sdk release version>"
```

The project contract is independent of package separation. Each published
SDK release must provide one immutable
manifest mapping CLI, script generator, script compiler and script analyzer to
exact package versions, a compatible worker protocol, and the required Rust
and language/compiler versions. An installer resolves that manifest against
its generic versioned component catalog, without hard-coding tool versions.

A project build must resolve its SDK before starting a service or modifying
`obj/`. Missing or incompatible components produce an actionable error, never a
silent fallback to another available release. The selected SDK identity belongs
in the per-product supervisor runtime path, generated build metadata and editor
session identity. SDK releases may be installed side by side; two projects
using different SDK releases must not share workers or generated state. An
existing selected worker receipt must match the SDK manifest, rather than a
coincidentally matching executable name. The same selection applies to checks,
code generation, native compilation and the analyzer used by the IDE.

## Project declaration

All authored sources under `src/` are discovered as before. An SDK-style
project needs no source list; only exceptions to the default backend are named:

```toml
[mod]
id = "example"

[sdk]
version = "1.0.0"

[script]
target = "jvm"

[script.files]
"src/Simulation/Kernel.ys" = "rust"
"src/Models/CellRankColumn.ys" = "shared"
```

Versions are concrete release identities, not ranges. The example version is
illustrative, not a released SDK. The compiler backend selection remains
independent of the tooling SDK version. One authored-source snapshot is
partitioned before generation: Rust-selected files are lowered together, the
JVM-selected files and generated JVM bindings are compiled into Java jars,
and `.yns` remains JVM-only. Shared model files participate in both
compilation units from the same authored snapshot. Only one plain record, struct or
sealed model class per file is allowed, without lifecycle/provider attributes;
both backends must independently accept its types and bodies. The ordinary mod build links and packages both.

The native unit is a generated, non-publishable Cargo dependency under
`obj/yog-script-native/`. Its public Rust contract uses the existing native
lowerer's names. For example, with `src/Simulation/Kernel.ys` selected for Rust:

```ys
public record Kernel(i32 Value);
```

An authored `src/lib.rs` can directly use it:

```rust
use yog_script_native::YsKernel;
let cell = YsKernel::new(23);
assert_eq!(cell.ys_Value(), 23);
```

The generator writes a Cargo manifest and a `native.g.rs` crate root that
includes the authoritative per-source `.g.rs` inputs at crate scope; a build
with no Rust sources removes those outputs and the dependency. The SDK identity is recorded
in the generated source so that switching exact SDKs also invalidates it.
The JVM partition does not duplicate Rust-only classes. An explicit shared
model has separate JVM and native representations; it does not share state,
invoke a hidden conversion, or register a service twice. Direct calls inside
the JVM use Java, not JNI. Direct references to an opposite-target declaration are currently diagnosed
rather than silently ignored. For explicit cross-target services, Rust-selected
`[Provide]` methods with supported scalar or numeric-array signatures are
registered on the existing bus; JVM `[Service]` declarations use the same
positional request frame. A Script-only mod's generated native root registers
them automatically. When the project has its own `src/lib.rs`, call
`yog_script_native::register(registry)` from its `Mod::register`. Direct
cross-target calls without a service declaration and boolean-array service
frames are still unsupported.

### Authored native entry point: `src/Mod.ys`

A new native Yog Script mod can replace the authored Rust crate root with
the reserved project file `src/Mod.ys`. The toolchain discovers it by the
shared project symbol, selects its native compilation target, and generates
the SDK crate root. Both the build and IDE workspace preparation use this
same discovery. Do not also author `src/lib.rs`.

```ys
using Yog;
using System.DependencyInjection;

public sealed class Mod {
    public static void ConfigureServices(ref ContainerBuilder builder) {
        builder.Register<i32>(Lifetime.Singleton, () => new Shared<i32>(42));
    }

    public static void Register(ref Registry registry, in Scope services) {
        if (services.Resolve<i32>().Value == 42) {
            registry.RegisterMenuEntry("demo.menu", "demo:screen");
        }
    }
}
```

The two methods are mandatory public static void methods with these exact
borrowed parameter types. The SDK supplies a fresh native DI builder and
validates its graph before registration. The read-only scope used in
`Register` is the actual SDK scope, not a second Script service table; Rust
and native Yog Script resolve the same registrations. Registry is a
separate, exclusive host borrow. The native lowering currently supports
`RegisterMenuEntry` and `AddBiomeFeature` through the real SDK Registry.
It rejects escaping, aliasing or retaining host borrows. Both phases can
forward their borrowed parameters to checked static native Script helpers
(for example a lifecycle class); select the Rust target for those helper
files. Generated providers, event subscriptions and Script-backed views
are registered once before the authored Register phase.

#### Calling local Rust services

A mixed-language mod may expose its remaining native implementations from
`src/native/exports.rs`. Public and crate-public free functions in that
file are the explicit local export surface; private helpers remain private.
The build and editor derive `NativeExports.g.ys` from the saved Rust
signatures. Do not copy those signatures into Yog Script or add a
`script.imports` entry for the same project.

For example, the Rust implementation can register a service in the actual
composition root and supply a game-SDK operation:

```rust
use yog_api::{Registry, di::{Arc, ContainerBuilder, Lifetime, Scope}};

pub(crate) fn configure_native(builder: &mut ContainerBuilder) {
    builder.register::<u64, _, _>(Lifetime::Singleton, (), |()| Arc::new(73)).unwrap();
}

pub(crate) fn register_native(registry: &mut Registry, services: &Scope) {
    assert_eq!(*services.resolve::<u64>().unwrap(), 73);
    registry.register_menu_entry("demo.menu", "demo:screen");
}
```

The authored entry point then calls `NativeExports.ConfigureNative(ref builder)`
during configuration and `NativeExports.RegisterNative(ref registry, in services)`
during registration. Exact Rust function pointer types are bound by the
generated root before configuration. No serialization, service-bus dispatch,
dynamic symbol lookup, or extra DI graph is involved. The first supported
contracts are synchronous safe free functions, scalar values, borrowed
strings and the exact SDK Registry/ContainerBuilder/Scope borrows. Returned
references, generics, conditional signatures and unsafe functions are not
supported. This is native-only and is distinct from imports of other mods'
public wire contracts.

The native composition phase supports the same explicit typed dependency
descriptors as the JVM DI API. For example, a service with a constructor
that accepts an owned `Shared<Clock>` can be registered before its dependency:

```ys
builder.Register<Reader, Shared<Clock>>(Lifetime.Singleton,
    Dependencies.Of<Clock>(),
    clock => new Shared<Reader>(new Reader(move clock)));
builder.Register<Clock>(Lifetime.Singleton, () => new Shared<Clock>(new Clock(42)));
```

`Dependencies.Keyed<T, TKey>()` selects an exact qualified dependency.
The factory receives the host's resolved shared handle, not a scope or a
service locator; missing, cyclic and captive dependencies are rejected by
the existing graph validation before the mod registers with the game.
`Dependencies.Pair(a, b)` composes descriptors recursively, including keyed
leaves; the typed input mirrors the pair tree. For example:

```csharp
builder.Register<Reader, (Shared<Clock>, Shared<Settings>)>(
    Lifetime.Scoped,
    Dependencies.Pair(Dependencies.Of<Clock>(), Dependencies.Of<Settings>()),
    values => new Shared<Reader>(new Reader(move values.Item1, move values.Item2)));
```

The native factory receives the same owned handles as the Rust graph, with
no intermediate service locator or clones. Asynchronous factory declarations
still require additional native lowering.

Rust mods retain `src/lib.rs` with the equivalent
`Mod::configure_services(&mut ContainerBuilder)` and
`Mod::register_with_services(&mut Registry, &Scope)` hooks. Existing
`Mod::register` implementations are compatible through defaults.
The SDK owns teardown of the DI composition after admitted callbacks
finish. An optional private Rust module may still supply implementation
facilities while migrating, but does not independently register anything
in the authored Script-root convention. The legacy explicit
`src/native/entrypoint.rs` path below remains available to projects
transitioning from the previous host-owned registration order.

### A generated root with native adapters

A Yog Script mod need not author a Rust crate root merely because one
adapter still needs the native game SDK. With no `src/lib.rs`, the toolchain
automatically includes an optional **`src/native/mod.rs`** as the private
`crate::native` module, using Rust's ordinary directory-module resolution
for its children. No manifest flag or dependency-import declaration is
needed. The source module exposes the remaining native registration hook:

```rust
// src/native/mod.rs
mod adapter;
pub(super) use adapter::register;
```

```rust
// src/native/adapter.rs
pub(crate) fn register(_registry: &mut yog_api::Registry) {
    // Bridge only the facilities that still require the native host.
}
```

The hook needs visibility to the crate root, as above. Its
implementation can call the generated `yog_script_native` dependency, use
`crate::res` from the generated resource index and `crate::content` from
the generated content definitions. `obj/generated/mod.g.rs` owns the
entry point: generated Script registrations, then the native hook (once),
then generated Script-backed screens. Automatic content registration
continues to run through the SDK after `Mod::register`. This is a staged
host boundary, not a way to invoke arbitrary Rust code directly from YS.
The native hook must not independently register one of the Script-backed
screens already owned by the generated root.

The generated root also re-exports visible names of the native module.
A `pub(crate) mod board;` can therefore retain `crate::board` references,
and an explicitly `pub mod vm;` remains accessible as the mod crate's
`vm` API to existing Rust consumers. Private implementation modules
are not exposed.

#### Custom registration order

A mod with conditional screen ownership or an authored Script lifecycle
can additionally provide **`src/native/entrypoint.rs`**. This optional
adapter replaces the automatic native/view registration phase, not
the generated crate root. It receives the generated Script registration
as a typed callback:

```rust
pub(super) fn register(
    registry: &mut yog_api::Registry,
    mut register_script: impl FnMut(&mut yog_api::Registry),
) {
    // Invoke the generated provider registration at the required point.
    register_script(registry);
    // Register the remaining game-SDK adapters and owned screens here.
}
```

With a native Script registration unit, the generator checks that this
callback runs exactly once; skipping it or calling it twice fails the
mod's registration. With no generated registration it is a no-op.
The entrypoint is discovered by its reserved file path, not by inspecting
uncompiled Rust for guessed calls. It owns view registration: normal
YUI source generation still runs, but the root itself does not include
or register a second copy of the Script adapters. The entrypoint can
use the usual `yog_api::ui_include!` inside native screen modules, for
example to retain an existing conditional registration policy. Do not
also declare the entrypoint as a child of `native/mod.rs`; it is included
by the generated root. The root still owns the content/resource
bindings, SDK export and automatic content-registration phase.

Pure Script mods need no native module. Existing mods with an authored
`src/lib.rs` retain their exact crate root and own all registration;
the optional convention does not apply to them. Both build and IDE
workspace preparation use the same generator. A loose `src/native.rs`
does not opt into the convention: keeping the adapter in the directory
preserves ordinary Rust child-module lookup when the crate root is
generated in another directory.

For a real local mixed service check, build `yog-script-compiler` and
`yog-runtime` from this checkout, build the Java API, then run

```sh
python3 tools/native-service-smoke/run.py --compiler /path/to/yog-script-compiler \
  --runtime /path/to/libyog_runtime.so --jdk /path/to/jdk25 \
  --slf4j /path/to/slf4j-api.jar --platform linux-x86_64
```

The isolated fixture packages the existing VLSI fabrication quote for Rust,
compiles its JVM caller, and executes 1,000 calls over the real runtime bus,
including invalid inputs. It does not open a Minecraft world.

The installed manifest is `$YOG_HOME/components/yog.sdk.toolchain/<version>/sdk.toml`.
The SDK archive is an ordinary parallel-version component, exactly like other
repository-owned archives. Its exact selected receipt and all dependency
receipts must exist; a loose TOML file cannot masquerade as an installed SDK. Schema 1 uses the following format (illustrative versions):

```toml
schema = 1
version = "1.0.0"
protocol = 1

[components]
"yog.cli" = "0.63.0"
"yog.script.generator" = "0.1.0"
"yog.script.compiler" = "0.1.0"
"yog.script.analyzer" = "0.1.2"
"rust.toolchain" = "1.100.0"
```

The selection reader, strict component receipt matching, project guard and
per-SDK worker endpoint isolation are implemented in source. Installer resolves
and tracks exact shared SDK archive members, and IDLE selects the project
analyzer and Rust toolchain from its SDK. Saving another SDK version restarts
the workspace language servers. These integrations require their matching
future releases. The launcher selects the exact
installed CLI executable and probes its reported version before delegating the
original arguments. On Unix this replaces the launcher process; on Windows
the selected CLI inherits the caller standard streams. A missing or falsely
labelled executable rejects the operation instead of falling back.

The read-only launcher command `yog tools sdk --json` returns the exact SDK
identity, worker protocol and selected component versions (or `null` for
projects without SDK selection). It never creates build outputs or starts a
worker. The installer lifecycle uses `yog services stop-all` to stop the
current product and exact CLI version's default and every SDK-specific
supervisor before changing shared files. The maintenance lease prevents
concurrent starts; SDK supervisors restart lazily on the next project request.

### Generated source inspection

A successful project generation publishes the authoritative compiler inputs
under `obj/script-generated/rust/` and `obj/script-generated/jvm/`, preserving
the Yog Script source-relative directory structure and the suffixes
`.g.rs` and `.g.java`. Project Explorer groups these under their original
`.ys` files and opens the actual files read-only, without another generated
source copy. The Rust crate root `obj/yog-script-native/native.g.rs` contains
only shared prelude/registration glue and `include!` of the per-source files;
items remain in the same crate namespace and Rust consumers' ABI is unchanged.
The JVM build uses the selected JDK's standard JavaCompiler API with logical
public Class.java URIs and actual `.g.java` paths. It refuses a changed
generation snapshot: the compiler compares the exact checked text streamed
through stdin with each physical file's bytes, then compiles those verified
file bytes. The manifest contains only names/paths. It emits each requested
Java release's classes directly. No per-release Java source
tree is written. Duplicate Java wrapper names are rejected rather than
overwritten. Successful regeneration removes obsolete files and preserves
unchanged timestamps. Source-level debugger mapping and selectable stepping
are separate work; actual Rust debug paths now refer to the included files.

### Authored completion sources

Runtime-linked copy-valued async methods support owned local `TaskCompletionSource`
and `TaskCompletionSource<T>` constructors with the bundled Task property,
successful completion, cancellation and SetException/TrySetException with
a checked bundled Error (literal or owned string parameter; optionally held
in an immutable local). The shared
completion authority is the existing runtime object, not a second scheduler or
an independent promise implementation. Unlike host producer leases, dropping
a source does not fault a published pending task. Generated code preserves
repeatable observations and checks duplicate terminal transitions. Arbitrary
escaping completion-source aliases, arbitrary Error object identity and general
string computation remain unsupported by the native compiler and are rejected
rather than approximated. A losing exception transition does not allocate
a message. The Rust host input for an owned message is String, so it remains
valid across suspension; no transient JVM/Rust string bridge is required.

### Native async method arguments

Resolved non-generic static async calls in the selected native project accept
exact positional scalar, generated immutable record, and void Task signatures,
checked bundled copy-valued channel roots and endpoints, local semaphores, and cancellation tokens. Passing a
named local channel, reader, writer, semaphore or token shares its existing
runtime handle; accessing a bundled Reader, Writer or Token property
already produces a shared handle.
The caller can reuse its local after the callee suspends, and cancellation
observed by the callee is the same cancellation as in the caller. The
semaphore's available permits are shared, including after a child completes
or cancels. A separate awaited task is not implicitly cancelled. The existing
eager callee task and scheduler are reused rather than creating a forwarding
worker. Unsupported
handle expressions, unrelated types, named arguments and implicit conversions
are rejected rather than approximated. General object and arbitrary generic task-value
arguments are not implied by this subset.

### Shared Rust host DI

The explicit runtime-linked native generator accepts a checked member with
one borrowed `in Scope` parameter, borrowed `in Shared<T>` parameters, or both,
plus optional ordinary scalar parameters.
A direct `Shared<T>` result from bundled `Resolve<T>()` or
`ResolveKeyed<T, TKey>()` is a `yog_di::Arc<T>`. A readonly instance or static
consumer returning a scalar can resolve an immutable local handle, read
`Shared<T>.Value` and call readonly members on the generated sealed service
or pass it by checked `in` borrow. The normal native expression and
statement emitter handles arithmetic, receiver fields and method calls;
there is no secondary interpreter or generated registry. Reusing the
local handle does not resolve a transient service twice. A direct property
read borrows the temporary Arc for the expression's duration. Unowned
objects, mutable aliases and escaping class values are rejected.

A borrowed `in Shared<T>` parameter maps to `&yog_di::Arc<T>`. The host or
authored caller that already holds the service can pass it directly,
with no lookup, clone or reference-count update on each call. A generated
value record is a Copy value and its fields retain exact scalar semantics.
The emitted signature takes the existing `&yog_di::Scope` for lookups;
generated class and record symbols are the same symbols which the Rust
host registers.
No secondary resolution table or lifetime authority exists. The normal
native mod generator rejects this opt-in host binding. This is a shared
Rust/native-YS graph, not an implicit JVM-to-Rust object bridge. Constructor
injection of Shared fields, registration, arbitrary generic services and
native async DI are still outside the checked subset.

The isolated local benchmark can be reproduced with
`cargo test -p yog-script-build --test native_di shared_di_generated_lookup_benchmark -- --ignored --nocapture`
from the Rust workspace (the fixture compiles the generated host in release
mode). On AMD EPYC 9V45 / Rust 1.100, pinned CPU 3/4, 18 ABBA samples of
262,144 cached resolutions each, direct vs generated were respectively
39.41/39.47 and 40.27/40.03 ns (singleton), 39.57/39.80 and 40.53/40.50 ns
(keyed scoped). No allocation occurred in either cached lookup.
The successful generated call and direct call use the same Rust resolution
routine in disassembly. These are isolated cached-lookups, not whole-mod
throughput or a cross-language roundtrip benchmark.

The borrowed-consumer fixture uses the same actual generated source. On
the same two pinned CPUs (18 ABBA samples, 262,144 calls/sample), a direct
Rust resolution plus read vs generated resolution plus read was
41.64/42.70 and 44.30/44.22 ns. Passing a pre-resolved handle to a readonly
consumer instead measured 0.888/0.888 and 0.898/0.961 ns for direct/generated
read. Both paths allocated zero. The linker merged direct and generated
borrowed functions at the same address: two loads, one LEA, one add, return
(x86-64), with no reference-count atomics or container lookup. This is
a measured distinction between resolution and pre-resolved service access,
not a speedup of the same operation or a whole-mod result.

### Restricted property setters

```csharp
public sealed class Account {
    public i32 Balance { get; private set; } = 0;
    public void Deposit(i32 amount) { Balance += amount; }
}
```

The checker resolves the property declaration before assignment, including
inherited and generic receivers, and enforces the lexical declaring class.
JVM code emits a private backing field and setter, a public getter, and
read-only external reflection metadata. The native scalar auto-property
subset emits private field storage and a typed getter; internal mutation
uses the existing checked field lowering, with no public Rust setter or
wrapper allocation. Custom setter bodies are supported by the JVM but
not yet by native lowering; unsupported shapes fail explicitly. The
interpreter executes checked internal property access, and the analyzer
marks the authored accessor modifier using its AST span.
