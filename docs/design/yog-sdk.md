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
```

Versions are concrete release identities, not ranges. The example version is
illustrative, not a released SDK. The compiler backend selection remains
independent of the tooling SDK version. One authored-source snapshot is
partitioned before generation: Rust-selected files are lowered together, the
remaining `.ys` files and generated JVM bindings are compiled into Java jars,
and `.yns` remains JVM-only. The ordinary mod build links and packages both.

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

The generator writes `native.g.rs` and a Cargo manifest; a build with no Rust
sources removes those outputs and the dependency. The SDK identity is recorded
in the generated source so that switching exact SDKs also invalidates it.
The JVM partition does not duplicate native classes. Direct calls inside it
use Java, not JNI. Direct references to an opposite-target declaration and
native `[Provide]` exports are currently diagnosed rather than silently
ignored; runtime bus registration and compiler-generated cross-target bindings
are a separate, unfinished step.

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
