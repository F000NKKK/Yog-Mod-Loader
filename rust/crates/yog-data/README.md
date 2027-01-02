# yog-data

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-data.svg)](https://crates.io/crates/yog-data) [![docs.rs](https://docs.rs/yog-data/badge.svg)](https://docs.rs/yog-data)

Yog Data: Substrate Data (one model, text, binary, frames and schemas) with Yog's domain declared over it — the kinds of content, tags, mod resources, translation keys, texts players read, images and colours. See `docs/design/yog-data.md`.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-data@0.15.2
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Minecraft NBT

The SDK exposes `yog_api::nbt` for uncompressed binary Java Edition NBT and
`yog_api::snbt::SnbtCompound` for structural, lossless editing of SNBT text.
The binary API distinguishes all twelve payload tags, homogeneous lists and
named file roots from anonymous network roots. Reads use configurable byte
and value budgets and enforce the format's nesting limit. Strings use canonical
Java modified UTF-8 (unpaired UTF-16 surrogates are rejected).

```rust
use yog_api::nbt::{NbtCompound, NbtReadLimits, NbtValue, read_named, write_named};

let fields = NbtCompound::from([("Count".into(), NbtValue::Int(42))]);
let bytes = write_named("", &fields).unwrap();
let (_, decoded) = read_named(&bytes, NbtReadLimits::default()).unwrap();
assert_eq!(decoded, fields);
```

Binary compound field ordering is canonical, not byte-preserving. The classic
SNBT codec (`yog_api::snbt::{read_value, write_value}`) shares the same
`NbtValue` representation with binary NBT. It preserves tag widths, arrays,
finite float bits and strings; it refuses mixed lists, and writing non-finite
numbers or binary typed empty lists to classic SNBT returns an explicit error
rather than silently changing the value. The explicit `read_modern_value`
reader supports Minecraft 1.21.5 numeric literals, typed arrays, mixed lists
and numeric Unicode escapes. Mixed lists are normalized to Minecraft’s
compound-wrapper binary representation. The matching `write_modern_value`
writer restores logical mixed lists and safely escapes control characters
without exposing wire wrappers. Noncanonical binary wrappers and reserved
empty keys are refused instead of changing the payload. Named Unicode
escapes, SNBT operations and compression remain separate work.

These are infrastructure codecs, not the normal mod authoring contract:
mod-owned state uses schema-based Yog Data (`saved`, `synced`, scoped stores
and typed item data). Host adapters own Minecraft-specific serialization,
including legacy NBT and modern item data components. Typed APIs for the
remaining game-owned data should likewise hide SNBT strings/bytes; the
Yog Script host binding and migration of legacy game-data calls are not
completed by these codecs.

At a transport boundary, `nbt::NbtCompoundEncoding` decodes and encodes the
same typed compound for anonymous network NBT, classic SNBT or modern SNBT.
The host selects the encoding explicitly; there is no fallback between
dialects. Encoding borrows the compound without cloning its tree. Named file
roots and compression remain separate. Existing raw game-service calls have
not yet been migrated to this boundary.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-data
```

Direct workspace dependencies: [`yog-codegen`](../yog-codegen/README.md), [`yog-codegen-typescript`](../yog-codegen-typescript/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-logging`](../yog-logging/README.md).

Documentation: [docs.rs](https://docs.rs/yog-data), [Yog](../../../README.md), [design/yog-data.md](../../../docs/design/yog-data.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
