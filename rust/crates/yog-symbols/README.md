# yog-symbols

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-symbols.svg)](https://crates.io/crates/yog-symbols) [![docs.rs](https://docs.rs/yog-symbols/badge.svg)](https://docs.rs/yog-symbols)

DWARF-backed symbol resolution for a mod's compiled native library.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-symbols
```

Direct workspace dependencies: [`yog-ids`](../yog-ids/README.md).

Documentation: [docs.rs](https://docs.rs/yog-symbols), [Yog](../../../README.md).

## License

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).

### Native Yog Script source maps

A `yog compile build debug` native can carry a framed version-1 JSON
source-map set in its own object section. `SymbolTable::script_source_map()`
returns the map read from the **same native object bytes** as its symbols
and unwind tables. `native_script_source_map(path)` reads that section
without loading DWARF. An older or ordinary build returns `None`.
Malformed framing is rejected. This is debug metadata, not an
authentication mechanism, and it contains no authored source text.

Consumers must load the actual mapped module (the runtime's unique
extracted native, not a mutable build output path), keep its map with that
module generation, and check its source/generated fingerprints before
navigating the current workspace. A `yog check` may rewrite workspace
sidecars but cannot replace the map inside a loaded module.
