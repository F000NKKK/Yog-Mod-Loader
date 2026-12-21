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
