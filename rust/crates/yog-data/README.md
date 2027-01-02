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

Binary compound field ordering is canonical, not byte-preserving; compression
and version-specific SNBT type interpretation are separate concerns.
The Yog Script binding is not part of this Rust API yet.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-data
```

Direct workspace dependencies: [`yog-codegen`](../yog-codegen/README.md), [`yog-codegen-typescript`](../yog-codegen-typescript/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-logging`](../yog-logging/README.md).

Documentation: [docs.rs](https://docs.rs/yog-data), [Yog](../../../README.md), [design/yog-data.md](../../../docs/design/yog-data.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
