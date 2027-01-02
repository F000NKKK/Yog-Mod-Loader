# Minecraft compound data boundary

The public value model is Yog Data's typed NBT tree, not the syntax of a
particular version of Minecraft. Old item tags and the modern
`minecraft:custom_data` component are storage adapters. Mod-owned `saved`
and `synced` records continue to use Yog Data; a compound snapshot must not
replace their schema or storage protocol.

The shared binary boundary is an uncompressed, big-endian compound.
Minecraft's `NbtIo.write(CompoundTag, DataOutput)` and
`NbtIo.read(DataInput, NbtAccounter)` use a named root (empty name for this
boundary). Yog Data's `read_named` / `write_named` and the JVM SDK's
`NbtBinary.readNamed` / `writeNamed` distinguish it from the anonymous
network root. No SNBT dialect selection is needed when transporting this
binary snapshot. Compound field ordering is canonicalized by Yog Data.

The read budget is version-adapted: 1.19.2 and 1.20.1 construct
`NbtAccounter(long)`; 1.21.1 and 26.2 use `NbtAccounter.create(long)`.
Both signatures were verified against the actual Mojang server classes.

## Oracle regression

`java-api/tests/VanillaNbtBridgeProbe.java` is an opt-in test using real
Minecraft NBT I/O, not a game launch or mock. It takes the 96 successful
entries from `rust/crates/yog-data/tests/fixtures/snbt_1_21_5.tsv`, converts
each to the named-root boundary, reads and writes through vanilla's codec,
then compares the canonical anonymous payload exactly. Each of the four
supported Minecraft versions returned 96/96 identical payloads.

Build the SDK test classes as usual; run the probe with the compiled test
and SDK classes, the server JAR extracted from the official bundler, and
its bundled library JARs on the classpath. Use Java 21 for the first three
rows (Java 17 is enough for 1.19.2/1.20.1) and Java 25 for 26.2.

| Minecraft | Probe arguments (before the fixture path) |
| --- | --- |
| 1.19.2 | `pt pj ps a a ctor` |
| 1.20.1 | `rb qr ra a a ctor` |
| 1.21.1 | `uo ub uk a a a` |
| 26.2 | `net.minecraft.nbt.NbtIo net.minecraft.nbt.CompoundTag net.minecraft.nbt.NbtAccounter read write create` |

For obfuscated servers, these are the official server mapping names of
NbtIo, CompoundTag, NbtAccounter, read, write and the budget constructor or
factory respectively. They are test configuration, never runtime mappings.

```sh
java -cp "<SDK and test classes>:<server.jar>:<server-libs>/*" \
  dev.yog.VanillaNbtBridgeProbe <row's arguments> \
  rust/crates/yog-data/tests/fixtures/snbt_1_21_5.tsv
```

This proves the binary format boundary, not the correctness of item,
entity or block state mutation or the language bindings.

## Item storage

`YogItemTag` is the host entry for both typed and explicit-text item data.
It delegates storage to the legacy stack tag or the modern custom-data
component, and the typed path uses `YogNbtBridge` instead of formatting
or parsing SNBT. The existing stack/held-item text services also use the
same storage adapters. Text is still permitted for explicitly textual
interchange. The legacy tag is the whole item tag (including any vanilla
fields stored there); modern replacement touches only `CUSTOM_DATA`.
An absent/empty stack is distinct from a present stack with an empty
compound. Invalid typed or textual input is rejected before replacement.
The schema-based `YogItemData` storage service keeps its existing wire
contract and nested `yog` byte-array records; its three version-specific
implementations have been replaced by one host shared by server and client.
Typed field access converts only the requested value, not the whole stack's
tag. A write materializes the new field before replacing the detached
storage, preserving sibling keys, unrelated namespaces and components.

`java-common/tests/item-data/ItemTagProbe.java` runs the same shared
corpus on real ItemStack instances using bootstrapped vanilla registries.
For the older obfuscated servers, use a local Mojang-mapped server JAR
(e.g. NeoForged AutoRenamingTool with the official server mappings in
reverse direction), with the original bundled dependencies. The remapped
test JAR is not part of the project or distribution. Compile the SDK
NBT classes, the common YogItemTag/YogNbtBridge sources, and the matching
MinecraftNbt/ItemTagStorage sources from the normal host source set.
Run the probe with the fixture path as the first argument and the
presence of item components as the second argument. On the newest
version use ItemTagProbe26, which binds registry-backed default components
after vanilla bootstrap.

The item test verifies exact typed replacement, item identity and count,
empty-stack/empty-compound distinction, failed replacement atomicity,
detached snapshots, explicit SNBT interoperability, and retention of
an unrelated damage component on modern versions. It does not start a
client or server world and does not yet test a mod-facing generated
service across the Rust/Yog Script boundary.

Verified: 96/96 exact replacement/readback cases on each of Minecraft
1.19.2, 1.20.1, 1.21.1 and 26.2 (384 total), plus all mutation checks.
The legacy test uses a non-damageable stack because vanilla can normalize
its own fields in the whole legacy tag. The modern test uses a pickaxe
and confirms its separate damage component is unchanged.

The saved-record regression exercises the actual shared `YogItemData.of`
and `put` entry points with vanilla stacks. It checks legacy stored bytes,
missing/wrong-type fields, detached bytes, sibling and unrelated namespace
preservation, empty and missing stacks, malformed namespace replacement,
and atomic rejection of malformed input. Compile the shared host action
and service annotation against the Java SDK alongside the item probe.
An isolated server-jar test can provide a failing player lookup stub:
these stack-level entry points never look up a player. It does not prove
player routing or the generated service's live Minecraft dispatch.

The existing Yog Data format (`.ydata`) remains the one application data
format. NBT, SNBT and Minecraft component storage are external adapters;
the typed NBT tree currently preserves widths and list element kinds for
these conversions. The public cross-language generic typed compound API
and its Yog Data schema are follow-up work; no separate mod file format
is introduced here.
