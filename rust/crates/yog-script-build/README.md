# yog-script-build

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script-build.svg)](https://crates.io/crates/yog-script-build) [![docs.rs](https://docs.rs/yog-script-build/badge.svg)](https://docs.rs/yog-script-build)

Yog Script's compiler: a source checked (`check_source` — read, its names resolved, its types checked; with the generator, compiled). A `.ys` reaches Yog only; a `.yns` reaches the game too, and is checked on every version it targets against that version's class index (`index`, built from the game's jars, read with `classfile`). It knows sources, not projects: the Yog CLI hands it a mod's, the `yog-script` tool any.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

`native::lower_project` checks explicitly selected native `.ys` files together and returns one standalone Rust source unit. `native::lower` handles a single file. Native lowering is intentionally a bounded subset: numeric functions and owned numeric classes, immutable positional records (including nested scalar records), direct constructors, computed accessors, resolved same-class instance/static calls, public static calls and numeric constants from classes in the same checked unit, while/for loops with scoped break and continue. Read-only `in` flat arrays become borrowed Rust slices; selected sealed class instances become shared Rust references, with only public readonly methods and computed getters accessible on the borrowed instance; replacing an owned instance array requires a local move. The native backend rejects borrowed mutation, escape and unsupported `ref`/`out` parameters. Array-returning class methods may return a freshly allocated array or an owned local, never an instance field or borrowed input. Owned flat arrays can contain supported immutable records; uninitialized reference-array slots are rejected rather than changed to zero-valued records. Generated public types and signatures can be used by a separate Rust crate. Unsupported syntax is rejected with per-file diagnostics; no partial source or JVM fallback is returned. See [the tool](../yog-script/README.md) for command-line usage.

Plain positional records also accept computed getter-only properties with an expression body and an exact supported value result. They generate ordinary shared-receiver accessors without additional fields; positional layout, equality and hash remain unchanged. Backing storage, setters/init, static and explicit-interface properties remain unsupported.

Positional records also support static expression-bodied value factories, such as `public static Pixel Decode(u8 packed) => new Pixel(...);`. Exact scalar arguments/results (`i32`, `i64`, `u8`, `u32`, `u64`, `f32`, `f64`, `bool`) and supported positional records use native values; the factory compiles to an associated Rust function. Public factories may be called across selected files, while private helpers remain local to the record. Static methods cannot capture instance members. This does not widen record component layouts or add overloads, borrowed arguments, block bodies or mutable static storage.

Sealed native classes also support getter-only properties and single-i32 indexers with checked block bodies, local values and early returns. The same shared receiver and public Rust accessor names are retained; receiver mutation and calls to mutating instance methods are rejected. An exact checked scalar or generated Copy positional-record getter can be called using `this[i]` or a selected sealed class’s owned or borrowed instance, without new storage or runtime dispatch. Nested supported value records retain their inline layout; array and arbitrary object results remain rejected. Other classes require a public getter; setters, overloaded or multi-parameter indexers, and general reference semantics remain unsupported.

A private, fixed-length field declared as an explicitly nullable sealed-class array (for example `Cell?[]`) may own lazy object slots. Each slot is initialized to null, may receive null, a fresh exact-class instance or a moved local, and supports checked null tests, immediate public scalar getters and synchronous void calls with exact nonescaping arguments. Native lowering stores small arrays inline and constructs objects only on assignment; larger arrays retain checked indexing with heap storage. This does not support aliasing, general reference arrays, escaping objects or readonly mutation.

Explicit unchecked `u32`/`u64` to `i32`/`i64` casts use the same integer semantics as the JVM: widening u32 to i64 preserves its unsigned magnitude, narrowing retains the low 32 bits, and u64 to i64 retains the entire 64-bit word. Generated Rust uses primitive casts without allocation or a wire ABI change. Checked casts and the remaining signed-to-unsigned or unsigned arithmetic paths are not widened by this support.

`System.Math.Min`, `Max` and `Clamp` accept exact `u8`, `u32` and `u64` overloads in both native and JVM compilation. Bounds compare as unsigned magnitudes, and reversed clamp bounds fail on both backends. JVM calls use the existing normalized primitive carriers; native calls use integer `min`, `max` and `clamp` without allocation. This does not add native storage for other widths.


## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-script-build
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-home`](../yog-home/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-mappings`](../yog-mappings/README.md), [`yog-script-analyze`](../yog-script-analyze/README.md), [`yog-script-ids`](../yog-script-ids/README.md), [`yog-script-java`](../yog-script-java/README.md), [`yog-script-run`](../yog-script-run/README.md).

Documentation: [docs.rs](https://docs.rs/yog-script-build), [Yog](../../../README.md), [design/ys.md](../../../docs/design/ys.md).

## License

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).

### Native debug anchors

The ordinary checked native statement emitter records explicit original
UTF-8 byte spans on the exact generated Rust lines. Local declarations,
assignments, control-flow conditions, loop initialization/iteration steps,
calls and returns are anchored; synthetic code, constructors that are
lowered as a single struct literal, and experimental async frames are not
guessed. Anchors are comments and do not change Rust's executable semantics
or its exported signatures.

The project compiler emits `.g.rs.map.json` next to each authoritative
`.g.rs` fragment. Version 1 identifies the project-relative authored and
generated paths, deterministic FNV-1a 64-bit fingerprints of each file,
and the exact entries (`generatedLine`, `sourceLine`,
`sourceColumnUtf16`, `sourceStart`, `sourceEnd`). Lines and UTF-16
columns start at one; byte offsets start at zero and the end is exclusive.
Unmapped generated lines must remain generated lines; no nearest-line
guessing is valid. The fingerprints detect accidental revision mismatch,
not authenticate content. The debugger must use the map from the actual
build and reject stale/edited sources. The sidecar is removed when the
source is no longer in the native target.

This establishes the mapping contract, not yet the IDLE debugger's full
source stepping or the JVM's separate mapping.

### Checked nullable index queries
`ElementAtOrDefault` on proven primitive arrays or contiguous windows uses
direct indexing on the JVM and native backend. A safe filtered/projected
prefix can short-circuit using `nth` or a primitive stream; absent and
negative indices produce null, not a scalar zero. Native nullable results
are currently consumed inline by `??` or comparison with `null`; this
does not extend the native nullable storage or provider ABI. A fallback
is evaluated only when the item is missing. JVM queries with potentially
throwing/effectful callbacks or indices retain the ordinary LINQ path.

`FirstOrDefault`, `LastOrDefault`, and `SingleOrDefault` use the same
checked nullable plan. Contiguous windows select an endpoint (or check
cardinality) directly; a proven filter/map pipeline visits elements in
encounter order without intermediate collections. Native contiguous
`List<T>` and checked read-only primitive views use the same path.
JVM primitive streams box only the selected scalar. Empty sequences yield
null; `SingleOrDefault` still fails on a second match, before evaluating
a fallback. Potentially effectful/failing callbacks remain on the
general JVM path. No new native nullable storage/ABI is implied.

Concrete owned `List<u8>` locals and fields use native `Vec<u8>` storage. Indexed reads and writes, insertion, removal, search, unsigned sorting, reversal and clear preserve the full 0–255 domain. `AddRange(in u8[])` and `ToArray()` copy into independent storage. An exact flat `in List<u8>` parameter borrows `&[u8]`: Count, indexing, foreach, search and explicit forwarding do not allocate; ToArray deliberately detaches. Mutating or escaping the borrow is rejected. This does not extend borrowed byte-list interfaces, nested byte lists, general LINQ numeric specialization, or the provider wire ABI.

Authored static module methods now use the same checked readonly sequence
parameter lowering as instance and struct methods. For example, a method
receiving `in List<List<i32>>` can lend an indexed row to another method
receiving `in List<i32>` without creating another list. Exact record and
sealed-class elements use their original storage; the generator does not
clone the input or manufacture a new owner. The existing layout, mutation,
escape and provider-boundary restrictions still apply. This is a local
generated-code call, not a new cross-runtime collection wire format.

Ordinary string parameters on inline struct factories, readonly methods and
mutating methods use the same checked lexical loan as native module and
class methods: a borrowed `&str` is read in place. UTF-16 length, text equality
and forwarding preserve the JVM behavior for valid Unicode, without
allocating an owned string. This does not add string fields to inline
value layouts, escaping returns, or new provider wire parameters.
