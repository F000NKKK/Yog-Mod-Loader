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
use Java, not JNI. Direct references to an opposite-target declaration are currently diagnosed
rather than silently ignored. For explicit cross-target services, Rust-selected
`[Provide]` methods with supported scalar or numeric-array signatures are
registered on the existing bus; JVM `[Service]` declarations use the same
positional request frame. A Script-only mod's generated native root registers
them automatically. When the project has its own `src/lib.rs`, call
`yog_script_native::register(registry)` from its `Mod::register`. Direct
cross-target calls without a service declaration and boolean-array service
frames are still unsupported.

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

A successful project generation publishes read-only inspection copies under
`obj/script-generated/rust/` and `obj/script-generated/jvm/`, preserving the
Yog Script source-relative directory structure and using the suffixes
`.g.rs` and `.g.java`. Project Explorer groups these under their original
`.ys` files. They are not additional compiler inputs: Rust links the actual
`obj/yog-script-native/native.g.rs` unit, and javac receives the original Java
class filenames. The inspection copies contain the corresponding exact
generated source bytes. Successful regeneration removes obsolete copies and
does not rewrite unchanged files; generation failure does not fabricate a new
source view. Source-level debugger mapping and selectable generated-code
stepping are separate from these inspection artifacts.

### Authored completion sources

Runtime-linked scalar async methods support owned local `TaskCompletionSource`
and `TaskCompletionSource<T>` constructors with the bundled Task property,
successful completion and cancellation (including Try variants). The shared
completion authority is the existing runtime object, not a second scheduler or
an independent promise implementation. Unlike host producer leases, dropping
a source does not fault a published pending task. Generated code preserves
repeatable observations and checks duplicate terminal transitions. Arbitrary
escaping completion-source aliases and authored Error payloads remain unsupported
by the native compiler and are rejected rather than approximated.
