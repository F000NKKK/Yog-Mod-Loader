# yog-core

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-core.svg)](https://crates.io/crates/yog-core) [![docs.rs](https://docs.rs/yog-core/badge.svg)](https://docs.rs/yog-core)

Core Yog types and handles shared across all API modules.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-core@0.15.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-core
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-mirror`](../yog-mirror/README.md).

Documentation: [docs.rs](https://docs.rs/yog-core), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
