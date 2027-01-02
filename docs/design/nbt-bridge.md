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
