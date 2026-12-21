# yog-body

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-body.svg)](https://crates.io/crates/yog-body) [![docs.rs](https://docs.rs/yog-body/badge.svg)](https://docs.rs/yog-body)

Bodies for Yog mods (see `docs/design/yog-body.md`).

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-body@0.13.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-body
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-graphics`](../yog-graphics/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-sync`](../yog-sync/README.md).

Documentation: [docs.rs](https://docs.rs/yog-body), [Yog](../../../README.md), [design/yog-body.md](../../../docs/design/yog-body.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
