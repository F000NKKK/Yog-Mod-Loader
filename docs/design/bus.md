# The Yog bus — one channel instead of a function per feature

## Why

Today every feature crosses the boundary as its own function, several times:

| Where | Count (ABI 3.10, MC 26.2) |
|---|---|
| `YogServer` function pointers (actions on the world) | 116 |
| `YogApi` function pointers (subscriptions, registrations) | 82 |
| `#[repr(C)]` event structs | ~20 |
| `NativeBridge.java` public statics (per MC version, ×3) | 216 |
| `NativeBridge.java` natives (per MC version, ×3) | 87 |
| JNI entry points in `yog-runtime` | ~90 |

A new event or action means: an ABI field (an ABI bump), a runtime
function, a JNI export, a Java static in every host version, a `yog-api`
wrapper, and a `bridge_methods` test entry. Mods talk to each other through
a third mechanism (`interop_export`/`import`, raw pointers + rkyv), and to
Java mods through a fourth (`java_call`, strings). None of these can be
used by a Java mod to reach a Yog mod.

## The idea

Everything that crosses a boundary is a **message**: an **address** (an id,
`namespace:path`, open vocabulary — anyone declares their own) and a
**payload** in `yog-data` (the binary form both Rust and Java already read
and write: `YogData.encode`/`decode`, `yog_data::binary`). Three verbs
cover every case we have:

| Verb | Shape | Covers |
|---|---|---|
| **call** | `call(address, payload) -> reply` | world actions and queries (`YogServer`), Java calls, a mod's exported functions |
| **emit** / **on** | `emit(address, payload) -> reply`, `on(address, handler, priority)` | events (`on_block_break` …); a pre-event's reply cancels or changes it |
| **provide** | `provide(address, handler)` | who answers a call: the host (Java, per MC version), the runtime, a Yog mod, a Java mod |

Nothing is special about the host: `yog:world/set_block` is a service the
Java host *provides*, `yog:event/block_break` an event it *emits*, exactly
as a mod would. So a Yog mod can call a Java mod's service, a Java mod can
subscribe to a Yog mod's event, and two Yog mods share functions — through
the same three verbs, with no ABI change, ever, for a new feature.

## The ABI that's left

```rust
#[repr(C)]
pub struct YogBus {
    pub abi_version: u32,
    pub size: u32,
    pub ctx: *mut c_void,
    /// An address's handle — resolved once, so hot calls don't hash strings.
    pub resolve: unsafe extern "C" fn(ctx, address: YogStr) -> YogAddress,
    pub call: unsafe extern "C" fn(ctx, to: YogAddress, payload: YogBytes, reply: *mut YogBytesSink) -> YogStatus,
    pub emit: unsafe extern "C" fn(ctx, event: YogAddress, payload: YogBytes, reply: *mut YogBytesSink) -> YogStatus,
    pub on: unsafe extern "C" fn(ctx, event: YogAddress, priority: i32, ud: *mut c_void, handler: YogHandlerFn),
    pub provide: unsafe extern "C" fn(ctx, address: YogAddress, ud: *mut c_void, handler: YogHandlerFn) -> YogStatus,
    pub log: unsafe extern "C" fn(ctx, level: u32, message: YogStr),
    /// Direct tables for what can't afford a message per call (see below).
    pub gfx: *const YogGfx,
}
pub type YogHandlerFn = unsafe extern "C" fn(ud: *mut c_void, payload: YogBytes, reply: *mut YogBytesSink) -> YogStatus;
```

Seven entries instead of ~200. Java's side is the same: one native
`YogBus.nativeDispatch(int address, byte[] payload) -> byte[]` and one
static `YogBus.dispatch(int address, byte[] payload) -> byte[]` the runtime
calls; the per-version host code becomes a table of handlers
(`provide("yog:world/set_block", p -> …)`), not JNI signatures.

**What stays direct.** The low-level GPU pipeline (`YogGfx`, ABI 14) and
other per-frame paths keep their function tables — a message per vertex
buffer bind would cost too much, and capabilities never shrink
(redesigns never drop a capability). They hang off the bus as `gfx` and are
reached only by the code that needs them.

## Typed on top

The generic channel is for the boundary; nobody writes payloads by hand.
Each action is described once (`actions!`, below) and becomes:

- a **function** of its domain — `world::get_block(dim, pos)`,
  `player::give_item(name, item, count)`; what no one answers reads as the
  reply's default (`false`, `None`, empty);
- a **method on a handle** when its first field binds one — `uuid` an
  `Entity`, `player` a `Player`, `dim` a `World`. A handle only holds its
  key; its methods are the functions with the key put in first:

```rust
let me = Player::new(&e.player_name);          // or player::give_item(&e.player_name, …)
me.give_item("minecraft:diamond", 1u32);
if let Some(body) = me.entity() {               // its uuid, asked of the server
    body.teleport((0.5, 100.0, 0.5));
}
World::new(&e.dimension).set_block(pos, "minecraft:torch");
r.before::<Break, _>(|e, _| Flow::Continue);    // events the same way
```

There is no `Server` trait: the functions reach the bus through the caller
`yog-api` (in a mod) or the runtime (in itself) sets once
(`yog_event::set_caller`). Replies are typed records (`EntityInfo`,
`BlockHit`, `Stack`…, Yog Data schemas in `yog-core`) the host builds as
`YogTypes` records — no tab-separated lines anywhere.

The address constants live in `yog-ids` (one source; Java and TypeScript get
them generated), the payload schemas in Rust (`yog-data` `Schema`); Java
gets a typed record per message generated from the same schema, so a Java
mod writes `new YogServices.World.GetBlock(dim, pos).call()`.

### Network broadcasts and ownership

A broadcast is a single service request, not a series of per-player calls:

```ys
Net.BroadcastToPlayers(channel, in payload);
```

```rust
yog_api::net::broadcast_to_players(channel, payload);
```

The host enumerates its own live players at dispatch time on the server
thread. The decoded payload is shared for the fan-out; an off-thread caller
queues one server job without waiting. The boolean means accepted, not
acknowledged by clients. Work queued for a server that has stopped or been
replaced is discarded. There is no player-name snapshot or per-recipient
SDK request. A game handle is not an owned disposable resource; the current
key-based `Player`, `Entity` and `World` handles do not own game objects.

## Actions: services the host provides (stage 3)

Every action on the game (`YogServer`'s ~116 functions) is a service the
**Java host** provides — described **once**, in Rust, one line each:

```rust
actions! {
    world::SetBlock { dim: String, pos: BlockPos, block: String } -> bool = "setBlock";
    entity::Health { uuid: String } -> Option<f64> = "entityHealth";
}
```

From that line come the request struct and its `Service` impl (address in
`yog-ids`), the reply type, Java's record (`YogServices`) and the host
method that answers it (`"setBlock"`: a `NativeBridge` method;
`"YogQueries.entityInfo"`: another class's). The host answers **every** action with one generic
provider (`YogHostServices`): the request read as its record, its
components laid out in order (a nested record or a list spreads into its
parts: a `BlockPos` is `x, y, z`), each converted to the type of the host
method's parameter (found by `MethodHandle` — `float` or `double` is the
method's own business), the method called, its result encoded as the
reply (a `YogTypes` record or a list of them as its data; `NaN`,
`Long.MIN_VALUE`, `Integer.MIN_VALUE` and `null` read as "none" for an `Option`).
No per-action code in the runtime or in Java; the runtime's `YogServer`
table and its ~116 functions go. A Java mod calls the same actions through
`YogServices`. The same machinery — typed message → reflective call — is
what nanite reflection is built on.

## Describing the bus

Every address carries a **descriptor**: whether it's a service or an
event, the shape of its payload and reply (`yog-data` `Shape`, the schemas
the formats already use), docs, provider, the interfaces it implements.
The bus answers about them — itself through bus calls, so no ABI:

| Address | Does |
|---|---|
| `yog:bus/declare` | adds a descriptor (done by the derives / `YogBus.declare`) |
| `yog:bus/describe` | an address's descriptor |
| `yog:bus/list` | every address (a prefix narrows it: `pipes:`) |
| `yog:bus/find` | the addresses implementing an interface (`yog:energy/storage`) |

It buys discovery (who stores energy? — a Yog mod's or a Java mod's,
called through one typed interface), checking (a payload against its
declared shape, at the boundary), and bindings (Rust, Java records, the
IDE's TypeScript and a live browser of a running game's addresses and
nanites).

An imported mod's wire contracts can also be inspected **offline**. Each
`import!` module (including a generated exports crate) exposes a hidden
`__yog_import_contracts()` hook for binding tools, with the ordered names
of the wire parameters and their exact request and reply descriptor.
The preceding `__yog_import_descriptors()` hook remains available for
consumers needing only descriptors. A single record parameter cannot be
mistaken for several independent parameters. Only a leading mutable
borrow of the loader's Registry is injected; an owned payload named
`PipeRegistry`, for example, is an ordinary argument. The descriptors use
the same `Schema::shape().describe()` calls as the provider: a single
argument is its own shape, zero or several arguments are a record, and
the reply is the exported return type, not the caller's outer
`Option` for an absent provider. Provider documentation and implemented
interfaces remain the live bus's responsibility. Generated argument records
use a non-metadata shape name, so their definitions survive serialization.
The hook supplies metadata for generating bindings; it does not itself
generate a Yog Script or JVM call adapter. Types currently described as
`Shape::Any` (including `Result<T, E>`) need a richer shared schema before
tools can generate checked bindings for those values. An explicitly
authored JVM import can use scalar `Result<T,E>` without guessing from
offline metadata, because the two scalar types are declared in the source.

### Live object references (provider runtime)

A record or a collection copied as a value is a snapshot, not an object
reference. An interface with evolving state (such as an enumerator) needs
a provider-local implementation that remains alive across calls. The bus
uses one shared `ObjectLease` schema: a process-unique object space, an
instance ID, a separate lease ID, and the fully qualified closed contract.
The provider's address comes from its import metadata. The runtime
allocates object spaces for both native and JVM providers; it never
recycles one after exhaustion. No native pointer, Java class or Rust
`TypeId` crosses the bus.

Each provider generation owns its own store. Publishing introduces an
owned implementation; retaining a lease creates a separately releasable
reference to that same instance. Concurrent exports of the same Java object
or native concrete shared allocation have one instance ID across explicitly
published interface contracts. Distinct equal objects never share IDs.
The index exists only while exported leases exist; after the last lease
is released, a later export obtains a fresh ID. The contract is validated
per lease, so a caller cannot invent another interface view. Dispatch checks
all identifiers and the expected closed contract before invoking a typed implementation outside
the store lock. Releasing is idempotent. Retirement removes the provider's
routes and closes its store, so a replacement generation cannot accept an
old reference even if its local IDs happen to match. An admitted native
call holds the existing module guard until it returns, and the active
invocation keeps the entry alive. JVM retirement releases the generation's
store through its lifecycle cleanup hook.

The SDK registers three provider-namespaced lifetime routes, with shared
generated names: `object/lease/retain` takes a lease and returns an
optional independently owned lease of the same contract;
`object/lease/release` returns whether that exact lease was released;
`object/lease/view` takes an `ObjectCall<string>` (the receiver lease
and requested closed contract) and returns an optional independently
owned lease of that contract. The provider explicitly supplies the
allowed closed views when exporting an instance. A new view inherits
those permissions, retains the same space and instance ID, and has its
own lease ID. Other exports of the same instance do not expand those
permissions. A forged, stale or unauthorized reference cannot acquire
another view. These handlers are independent of the closed interface
or collection type.
The consumer can adopt a transferred lease using the provider namespace
rather than an authored per-interface release address. Local aliases share one owner:
Rust drops the lease with the last reference, JVM uses a Cleaner and
explicit close, and both revoke remaining leases on consumer-generation
retirement. Each independent transfer is released separately. A release
routes through the existing bus and a stale provider may reject it.
Neither side assigns a different protocol to each collection or infers
identity from serialized contents. A typed member request is one record
containing the receiver lease and the ordinary typed argument value.
Its address is provider-namespaced: the shared `object/member` prefix
followed by separately encoded UTF-8 hex segments for the closed contract
and canonical member signature (including overload types). Case, generic
arguments and overloads do not collapse into the same address.
Native and JVM provider helpers decode the same record, admit the receiver
under the declared closed contract, and encode the declared result.
A successful optional null result is distinct from NO_HANDLER for a stale
or wrong-interface receiver; malformed requests are BAD_PAYLOAD and
exceptions in an admitted method are FAILED. Consumer helpers issue
typed member calls through the same lease and refuse closed references.
The checked closed interface identity, member kinds, declaration owner,
parameter order and result now use the same Schema type in the language
analyzer and the dependency's offline `ImportMetadata`. A compiled package
can carry its closed views alongside its existing value contracts. The
optional field is omitted for ordinary function-only metadata, keeping
its existing binary and text representation. Dependency discovery indexes
only the exact provider, receiver view and fully qualified declaring slot;
identical inherited slots are shared, conflicting or duplicate declarations
are rejected. The index comes from the same package-resolved snapshot and
manifest/lock-validated cache as value imports. Open generic declarations
are represented separately as optional interface templates: the actual
declaration's namespace, direct bases, own members, variance and type
constraints are extracted by the same checker. Type parameters use
canonical positional placeholders, not author-specific names. Method-local
parameters follow the owning interface's parameters within each member's
independent scope. Declaration-only metadata preserves generic method
bounds, parameter passing modes, variadic parameters and readonly/async
modifiers without assigning an open call address. A template
can be cached and indexed for source generation, but neither a template
nor any open type can be used as a live dispatch view. Old function-only
packages still omit both optional fields. This does not grant live
reference permissions or yet emit source declarations.

A live argument is not an independently owned result. Its shared
`ObjectArgument` record contains the original provider namespace and the
sender's exact lease. The sender pins that authority until dispatch
returns. A receiver within the original provider generation admits the
lease and obtains the same local allocation with the same allowed views,
without calling back through the bus. A receiver in another generation
retains a new lease on the original provider, not an alias of the
sender's lease. Releasing the sender's pin does not release the receiver.
Forwarding does not publish an imported object under a new identity.

Rust's `ObjectInstance` and the JVM's `YogObjectInstance` distinguish local
allocation from remote ownership and cache exact views on the same
remote instance. The native generated dispatch API separates local
argument types from their Schema wire types through composable codecs.
A value codec preserves the existing ABI; live arguments, nullable values,
pairs and lists compose recursively without serializing the object itself.
Local calls admit the typed slot without encoding; remote calls keep all
argument pins through the reply. The receiver and typed slot are checked
before obtaining authority for any live argument. Invalid or stale
references are not turned into default objects. Independently generated
native provider and consumer facades share the same structural local
argument tuple; the private named Schema request retains the existing
wire field names and order. The same facade can dispatch an admitted
local or remote owner without converting local arguments into a wire
record. Dependency factory acquisition still checks the exact provider
set; an already acquired owner is selected by its closed view.

Native proxy adoption and provider export discovery support selected
closed interfaces. A borrowed interface argument can now use an existing
shared object owner directly from authored Yog Script, for example:

```csharp
public interface ITarget { readonly i32 Read(); }
public interface IUse { i32 Add(in ITarget target, i32 seed); }

public sealed class Receiver : IUse {
    private i32 total = 0;
    public i32 Add(in ITarget target, i32 seed) {
        total += target.Read() + seed;
        return total;
    }
}
```

A checked call such as `receiver.Add(in target, seed)` uses the generated
native proxy and exact borrowed contract. A contract referenced only in an
argument can generate a view from verified dependency metadata, but does
not become an independently obtainable factory. No user-authored wrapper
is needed. The current native fixture separately generates provider and
consumer code and runs both local dispatch and the SDK transport in one
host, preserving the original target owner. Automatic promotion of an
ordinary unshared class instance, arbitrary nested authored live values,
live results and JVM proxy/provider lowering remain separate work. An
argument without a shared owner fails at the adapter boundary rather than
being silently copied.
Releasing a transport lease is not an implicit call to a user-defined
`Dispose()` method.

### Calling a Rust export from native Yog Script

The same authored class declaration works on the JVM and in the supported
native partition. For example, a Rust mod `probe` may export
`#[yog_export] fn level(channel: u8) -> u8`. A separate Yog Script mod
declares the exact wire signature in a native class:

```csharp
using Yog.Native;

public class PipeImports {
    [Import("probe:level")]
    public static extern u8 Level(u8 channel);
}
```

Its stateless native mod source can call the checked method:

```csharp
mod SignalReader {
    public static u8 Read(u8 channel) => PipeImports.Level(channel);
}
```

The native compiler generates the existing `yog_api::call_export` call,
not a new service or JNI function. One argument crosses directly; zero
or multiple arguments form a positional request record. The current native
subset is i32, i64, u8, u32, u64, f32, f64 and bool in both directions, string
parameters, and void results. A missing, failed, malformed or incompatible
reply fails the call instead of returning a fabricated default.
Native calls from stateful mod/class methods remain rejected until their
synchronous cross-mod effects can be proven safe with instance locks.
A plain positional record with at least one string component and the same
supported scalar components may be passed as a freshly constructed argument.
For example, the Rust provider can accept a position with a dimension string
and three signed coordinates, and the Yog Script caller can declare:

```csharp
public record ImportPosition(string Dimension, i32 X, i32 Y, i32 Z);
```

```csharp
using Yog.Native;

public class PositionImports {
    [Import("probe:position")]
    public static extern i32 Position(ImportPosition pos);
}
```

```csharp
mod SignalReader {
    public static i32 Read(string dim, i32 x, i32 y, i32 z)
        => PositionImports.Position(new ImportPosition(dim, x, y, z));
}
```

Field names need not match Rust; order and wire types must match.
This record is a non-escaping wire value, not a general native Copy
record: arbitrary local storage, nested records, custom bodies and record
returns remain unsupported. The generated request owns its text for
encoding and moves the record into a multi-argument frame without another
clone.

A stateless native import can now return `Result<T, string>` for one of
the supported Copy scalar successes, a nullable Copy scalar success, or unit (`Void`). Use the checked
intrinsic's `IsOk()`, `IsErr()`, `Unwrap()`, `Expect(message)`, scalar
`UnwrapOr(fallback)` or `ErrorOrNull()` directly or on an immutable local
initialized by the import. It reads the same canonical tagged map as the
JVM and does not need an extra owned value tree. `ErrorOrNull()` preserves
even empty or Unicode errors; success returns null. A direct reply or terminal native return
moves its error, while a non-consuming local access clones only an actual
error. The checked nullable text can leave a stateless native function as
owned text, but the Result itself cannot be aliased, mutated, returned or
stored in a collection.

For optional native providers use `[TryImport("mod:method")]` on a
nullable `Result<T, string>?` return. A missing, failed or malformed
transport reply is null, distinct from an authored `Err`. Narrow that
immutable reply before invoking its methods:

```ys
let reply = OptionalProvider.Emit(...);
if (reply == null) { return "Provider unavailable"; }
return reply.ErrorOrNull();
```

This function returns nullable owned text: null on successful delivery,
the original error on a business failure, or an explicit application
message on transport failure. For native `Result<u8?, string>?`, the
outer null means no valid reply, `Err` is the provider's error, and
`Ok(null)` is a successful query with no value. A present zero is distinct
from all three. The inner value can be narrowed or coalesced, or read with
an exact nullable fallback. Compound Result payloads are not yet lowered
from Yog Script.

The native API now has a checked record-reply boundary,
`call_export_record_result<A, T, E>`, where `T` is a Schema record or an
optional Schema record and `E` is a checked scalar error. It validates the
borrowed tagged reply using the actual provider-derived `Schema::shape()`:
wire field names (including renamed fields), required fields, unique keys,
nested records and lists, scalar tags and nullable values. The existing
Schema then reads the exact widths and range constraints, so a valid
`u64::MAX` survives while a float masquerading as an integer, an unknown
field or an overflowing byte is rejected. There is no separate dynamic
owned value tree. Unsupported encountered shapes fail closed. Positional
packed requests, the original scalar Result API and the export ABI are
unchanged. An optional record's successful absence is not a missing
transport reply.

This is the runtime boundary for later compiler and shared descriptor
integration, not yet support for authored compound import declarations.
The generated Rust import module exposes `__yog_import_result_contracts()`
alongside its unchanged `__yog_import_contracts()`. It describes both
payloads independently from the compiled success and error schemas. Rust
trait resolution selects the actual standard Result, even through type
aliases; unrelated custom return types retain their ordinary descriptor.
For the actual Pipes `network_info` signature this exposes the nullable `NetworkInfo` record with its nested
`Stack` and `Resource` definitions and the String error; it does not
replace the existing tagged or packed transport schema. ShapeDoc gives
the schema's named fields and constraints; the Rust scalar type remains
authoritative where its range description alone cannot distinguish widths.

The generated module also exposes `__yog_import_result_layouts()`.
This is an additional offline contract for supported finite Rust layouts:
scalar identity (including distinct `u64` and `usize`), optional values,
vectors and concrete exported named records. Rust trait resolution follows
aliases and the actual field types; canonical field keys and requiredness
come from the compiled record Schema. Skipped fields are omitted, and
custom codecs, unsupported field types, generic or conditional records,
and recursive layouts are not guessed. The original Result shape and live
bus descriptor remain unchanged. The typed layout describes source types,
not a new wire encoding.

`__yog_import_request_layouts()` provides the same exact type information
for request parameters in declaration order, excluding the injected registry.
The shared `yog-codegen-ys::interop::result_binding` generator combines the
request and Result schemas and layouts, rejects mismatches, and emits one
Yog Script declaration per file alongside serializable wire-key metadata.
For example, Pipes `network_info` produces `PipePos`, `NetworkInfo`, `Stack`,
`Resource`, and a `TryImport` declaration with `Result<NetworkInfo?, string>?`.
The generated types preserve integer widths and distinguish a missing
transport reply from an optional successful payload. The generator does not
change the bus transport. Native and JVM compound import lowering and
CLI integration must consume this verified metadata before such a declaration
can be executed; generating and analyzing it does not prove runtime support.

A compiled import module exposes `__yog_import_metadata()` as one Schema
snapshot of these four contract lists. Its binary (`yog_data::to_bytes`) or
Yog Data text (`yog_data::to_text`) can be given to the existing supervised
generator via `yog generate imports <metadata.ydata> <address> <class>
[--required]`. The standalone generator accepts `imports` with the same
arguments. The output is one Yog Data document containing the verified
`binding` and its separate source `files`; it is printed only after every
contract matches, and does not overwrite authored files. Default transport
is `TryImport`; `--required` uses `Import`. The editor and CLI can read the
same document, without reconstructing the wire types. Runtime lowering of
compound calls remains separate.

The checked binding also retains the exact Rust layouts, rather than asking
backends to parse the authored type strings. The native compiler's
`NativeImportPlan::from_metadata` renders an adapter with generated Schema
wire records (canonical field renames, nested records, vectors and exact
scalar widths). Text-bearing shapes share a generic storage type: requests
borrow text via `Cow<str>`, while decoded replies own `String` values. Wire
bytes are identical to the provider’s original owned records. Its `invoke` calls the existing checked Result
transport, including the record decoder for optional named successes.
Unsupported provider defaults, range constraints and non-scalar error
payloads are rejected rather than inferred. This is a compiler backend
component. `native::lower_project_with_imports` takes authored files and
selected `NativeImportSpec` snapshots; it checks the exact generated
declarations alongside the authored sources, rejects colliding source or
record contracts, then links the adapter without emitting a duplicate
value record. Checked stateless calls can pass exact scalars and direct
positional records. A compound `Result` stays in an immutable local; a
nullable record extracted via `Unwrap` is borrowed from that owner, and
only after non-null narrowing are exact scalar and text fields projected.
Nested named records and verified lists/byte arrays are traversed as
borrowed places. Count/Length and a single exact i32 index are supported;
index expressions are evaluated once, negative and out-of-range indices
fail rather than wrap or alias another element. Nested fields retain their
provider wire layout, and terminal strings borrow the original owner.
The outer transport absence, business error and optional success remain
distinct, and integer widths come from the verified layout. Escaping or
mutating decoded records/lists, unproved nested nullable access, and
unsupported request shapes are refused. The project generator now resolves
`[dependencies.exports]` through Cargo and captures compiled metadata from
the exact package. New `yog publish exports` packages include the snapshot;
older packages are captured by a host-only probe against the resolved SDK.
Compatible methods share a provider class, and only referenced native adapters
are emitted. Other signatures are diagnosed, not reconstructed from source.
The same manifest/lock-validated generated cache serves the editor.
JVM compound lowering remains a separate stage.

## Shared memory between Rust and Java

Rust and Java live in one process, so a message needn't be copied into a
`byte[]`, boxed into a `Map`, or dispatched by reflection.

* **An arena per thread.** The runtime owns it (64 KB to start, grown with
  a version number in its header); Java sees it once per thread as a direct
  `ByteBuffer` (a `MemorySegment` on Java 22+). A call writes its payload
  there and crosses with primitives only — address id, offset, length —
  the cheapest JNI call there is; the reply is written in place and read
  in place (views, see *The format* below). Nested calls (Java → Rust →
  Java) take frames like a stack, its top in the header: no region is
  written while someone still reads it.
* **Generated dispatch.** Java answers through a generated `switch` on the
  address id calling the host method directly — no `MethodHandle`, no
  record spread by reflection, and javac checks every host method.
* **JNI natives with primitives** on every version. (FFM critical
  downcalls were considered and dropped: a critical call may not call back
  into Java, and a Rust handler calls the host's actions all the time; a
  plain FFM call costs what the JNI one does.)
* **Atoms.** Names that repeat (`minecraft:stone`, a dimension, an entity
  type) go as `u32` through one table a process — the runtime's, which
  every mod's `yog-data` and the host's `YogAtoms` share; Java keeps one
  `String` per atom. Addresses are atoms too: a message type resolves its
  address once and keeps the number (no string looked up per call). Live
  entities' uuids aren't atoms: unbounded, and atoms are never freed.
* **No allocation on the hot path**: reused buffers; SPSC rings between
  the render, client and server threads.
* **Batches.** Changes (`set_block`, particles, effects) go into a ring the
  host drains once a tick — `ChunkWriter`'s way, for every kind.

### Mirrors: hot data, declared

Data read every tick (entities' positions, a mod's pipe flows) needn't be
asked for at all: a **mirror** keeps it in shared memory, written by its
provider at the rate asked, read by anyone in a few nanoseconds. Nothing is
written that no one declared.

```rust
#[yog_mirror(keys = EntityKeys)]            // yog:mirror/<mod>/threat
pub struct Threat {
    #[fact(yog_ids::fact::ENTITY_POS)]      // the host writes it already: linked, not copied
    pos: Point,
    level: f32,                             // its own
}

registry.provide_mirror::<Threat>(|w| for e in hostiles() { w.row(e.id).level(|| e.threat()); });

let near = Threat::declare(ThreatFields::POS | ThreatFields::LEVEL, Rate::Ticks(1));
for t in near.iter() { draw(t.pos(), t.level()); }   // drop(near) stops what only it asked for
```

* **Columns are inodes.** A column is one fact (`yog_ids::fact::*`, one
  source) in one key space (entities by network id, players, blocks): one
  buffer, one writer, a reference count. A mirror is a directory — field →
  column, plus its rows (a bitmap its writer keeps). Declaring links each
  field to the column of its fact if there is one, else makes it; the last
  release frees it and stops its writing. However many mods look at a fact,
  it's stored and written once.
* **One writer a column**: the host first, then the first provider; a
  provider's writer isn't called for a field someone else writes or no one
  asked for (its values are closures). A provider leaving hands its columns
  on or leaves them waiting; a declaration made before its provider loads
  waits too (optional integrations).
* **Demand is merged per column**: fields OR, the most frequent rate, the
  scopes listed (a mirror's own `scope` type; the provider decides what to
  write). Rate: every tick, every *n*, or on change (a changed-since bitmap).
* **Layout**: columns, a shared key → row index per key space, a seqlock
  (small) or two buffers flipped (big); readers never block the writer.
* **Generated** by `#[yog_mirror]`: layout, lazy writer, field flags, view,
  handle released on `drop`, bus descriptor, yog-exports entry (other mods
  `import!` it typed), Java record, writer and view. The host's mirrors
  are declared the same way: one mechanism for host, mods and Java mods.
* Key spaces inherit (a player is an entity): `player.pos` links to
  `entity.pos` through the player → entity map.
* **Families** (done in F3): a key that fills 64 bits (a block's packed
  position) can't carry its dimension, so such spaces are families — a
  member a parameter (`yog:keys/block/<dimension>`), made when first
  named, a family's mirrors (the host's block mirror, a mod's `family`
  mirror) provided in each member as `<name>/<parameter>`.
* **Scopes** (done in F3): a declaration carries its mirror's scope type
  (`BlockScope`: a box); its provider gets every declaration's scope with
  its turn and covers their union.
* **Measured** (F3, one machine): a value from a mirror by row 0.92 ns, by
  key 2.7 ns, a player's position through its entity 13 ns, 1000 entities
  walked 1.1 µs, a tick's writing 0.83 ns a row; the same point asked over
  the bus Rust → Java 249 ns (over the F2 estimate: worth its own pass).

### The format on the bus

Yog Data's binary form, made for the bus (see the `versus` and `messages`
benches in `yog-data`): records positional and untagged (both sides are
generated from one schema; fields only appended, a shape fingerprint
catches reordering; files keep tagged self-describing records), frames
without the `YOGD` header, a string table on the stack, `Arc<str>` /
`Box<str>` reused by table index, int lists bit-packed in AVX2-sized
blocks (`frame::lanes`), float lists in `f32` when exact, other lists with
their byte length (stepped over), repeated names as atoms, zero-copy views
(`XxxView<'a>`, lazy lists) derived next to `Schema`, typed Java codecs and
views per record. The goal: beat rkyv, postcard and
serde_json in size and speed.

## Versions without ABI bumps

A payload is a `yog-data` map: a new optional field is a minor change no
one notices, an address no one provides answers `YogStatus::NO_HANDLER`
(the caller decides: a feature not on this host / this MC version). The
ABI major bumps once, for this; after it, features are data.

## Performance

Estimates on paper (±50 %), to be replaced by the benches at each step
(`yog-data/benches/{messages,versus}.rs`, `yog-runtime/benches/{jni_calls,dispatch}.rs`):

| Path | Before | Format (F1) | + transport (F2) | + mirrors, batches (F3) |
|---|---|---|---|---|
| Host action, Rust → Java → reply | 1.5–2 µs | 0.6–0.8 µs | 100–130 ns | same |
| Event, Java → Rust | ~1 µs | ~0.4 µs | 30–50 ns (26.2), 45–60 ns | same |
| Hot read (a position) | 1.5–2 µs | ~0.7 µs | ~110 ns | 1–5 ns |
| Bulk changes | 1.5 µs × N | 0.7 µs × N | 110 ns × N | 10–20 ns × N + one call |
| Allocations a call | 4–6 | 2–3 | 0 | 0 |

A mod making 1000 queries and getting 200 events a tick: ~3.9 % of the
tick before, ~0.26 % after F2, ~0.03 % with mirrors.

## The plan

* **F0** (when builds are allowed): commit the bench and decoder work; take
  the baselines.
* **F1 — format**: positional untagged records; headerless frames; stack
  string table, `Arc<str>`/`Box<str>` reuse; bit-packed / raw int lists,
  `f32` float lists, `f32` bitmask; short-string hash and per-field cache;
  zero-copy views; Java typed codecs (with F2.1); a decoder by `Shape` for
  tools.
* **F2 — transport**: generated Java dispatch (done); per-thread arenas
  with stacked frames (done); no allocation on a call (done: frames packed
  by pooled packers straight into the arena and read there on both sides,
  replies sent to the caller's sink, a payload passed on read where it
  is); batches; atoms (`#[data(atom)]`
  fields: ids sent as numbers, one Java `String` each). SPSC rings between
  threads go with F3.
* **F2.7 — rkyv parity** (the goal: Rust ↔ Java as fast as rkyv's
  in-place access): number lists bit-packed in blocks of 256 (8 lanes of
  32-bit words, a row one AVX2 vector; packed and unpacked with AVX2 where
  the processor has it, the same bytes either way; item `i` in O(1)) and
  float lists narrowed / widened four at a time; lists carry their byte
  length, so views step over them and read them lazily (`List<'a, T>`, no
  `Vec`); Java records hold primitive arrays (`int[]`, `float[]`…), and
  each record has a generated `View` (fields read in place where the frame
  is; `serve` reads requests through it, `callView` replies); event
  dispatch enters a mod once for its handlers in a row (a borrowed guard,
  no reference count) and trades two reply buffers. Measured in `versus`
  (one value read, opening included, against rkyv) and `bus_calls` (whole
  calls on a real JVM: Rust → Java → reply, Java → Rust).
* **F3 — mirrors** (done): facts in `yog-ids`; the column store
  (`yog-mirror`: inodes, key spaces, directories, merged demand, writer
  hand-over, families, scopes); `#[yog_mirror]`; its Java side
  (`YogColumn`, `YogHostMirrors`, generated `YogMirrors`); the host's
  mirrors (entities, players, block areas); Pipes' `Flow` as the first mod
  mirror; key-space inheritance.
* **F4** — the mods move: VLSI, Pipes (`bridge.rs`), Hex, Modlist, Argus;
  their hot data into mirrors.
* **F5** — stage 5 below (nanites); **F6** — stage 6; **F7** — stage 7, with
  the mods' weight and loading first: `yimage` (a palette and bit-packed
  pixels for pixel art, handed to the game in memory, no PNG on disk), each
  player getting only their platform's native, a release's debug symbols
  as an installer component. (A release `.yog` is 0.4–2.4 MB a platform
  today; assets are over half of the biggest.)
  (Done: `yimage` — a picture of up to 256 colors as a palette and packed
  indices, kept under its `.png` name; the host's pack hands the game its
  PNG made in memory (`YogImagePack`, `yog:media/png`): Hexcasting's 365
  pictures 312 → 178 KB zipped. One `.yog` a platform beside the whole
  one (natives are 1.4 of its 2.9 MB). `yog build release` / `build.sh
  publish` split the debug info out (`artifacts/symbols/`, the runtime's
  as Yog Installer's `yog.symbols.runtime`). Editors' files stay out.)

## Migration (one major release, staged on master)

1. **Core.** `YogBus` in `yog-abi`; the router in `yog-runtime`
   (addresses, providers, subscribers by priority, Java bridge);
   `YogBus.java` in `java-common/src` with the dispatch native.
   Bus addresses in `yog-ids` (`bus` group).
2. **Events.** Each Java hook emits its event; `RuntimeHandlers`' per-event
   lists, the event structs, the `nativeOnX` exports and `api_on_X` go.
3. **Actions.** Each `YogServer` function becomes a host-provided service;
   the `NativeBridge` statics become handlers; `YogServer` goes.
4. **Interop.** `interop_export`/`import` and `java_call` become `provide`
   and `call`; `#[yog_export]` generates a provider. Bus descriptors.
5. **Nanites.** Mapping-driven generation, reflection (`call`/`get`/`set`),
   then injections (manifest → generated Mixin config → bus events).
6. **Java mods.** A public `dev.yog.api.YogBus` with typed messages.
   (Done: every generated event has typed `on` / `onPre`, every service
   `provide`; `dev.yog.api.YogBus` takes a Java mod's own records — packed
   to the frame a Rust struct with the same fields in the same order packs
   to, so Java and Yog mods share messages by declaring them alike;
   tested on a real JVM, `api_jvm`.)
   Alongside it, fonts brought to full quality:
   - the designers shape whole runs with `yog_font` (ligatures, kerning,
     contextual forms) instead of drawing a `.yfont` char by char;
   - a compact glyph form for pixel fonts (a 1-bit mask, not RGBA images),
     so copies of `yog:font/default` stay small and the whole of Unifont
     (`yog:font/uniform`) can be copied without `--chars`;
   - import, load and shaping profiled and benchmarked.
   (Done: the designers draw a Yog font's style runs shaped whole, as the
   runtime does; one-color glyphs are `Op::Mask` — 114 B a 16 × 16 glyph
   against 1109 as RGBA, so `yog import font yog:font/uniform` copies
   Unifont whole; a font's tables sorted and searched by halves — 200
   glyphs found in 4.1 µs against 1.40 ms scanning, a 57k-glyph font
   loaded in 27.7 ms, a 200-character line shaped in 5.2 µs, drawn in
   1.12 ms; `cargo bench -p yog-font`.)
7. **Mods.** VLSI, Pipes, Modlist, Hex move to the new `yog-api`; release.

Each stage builds and passes its tests; the release is cut after 7.


The script analyzer's closed interface query derives member addresses from
the checker rather than spelling or handwritten import lists. It substitutes
the actual generic arguments through inherited interface declarations, uses
namespace-qualified nominal types (tuple labels are not identities), and
includes parameter and result types. Property and indexer accessors have an
independent signature category. Each slot also identifies its closed
declaring interface, separate from the receiver's contract. A diamond
inherits one slot from the same closed origin, while distinct interface
origins (including different generic arguments) retain separate routes,
even when the member signatures are identical. Inheritance ordering or
adding another origin cannot change an existing slot's address. This is a
semantic contract only: a
subsequent generator must select value codecs or reference leases for each
parameter and result, and emit the actual provider registration and consumer
proxy. Open generic interface declarations are available as templates;
open member dispatch, unspecialized generic methods and unverified passing
modes are refused for live calls rather than silently exported; these
can be captured as declarations separately from live views. Ambiguous
type declarations remain errors. The checker shares
immutable file directives by declaration identity, so aliases are resolved
in the declaration file, including inherited generic bases, rather than in
the consumer. Cyclic aliases and aliases that erase unsupported passing
modes are refused.
