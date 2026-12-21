# yog-formats

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-formats.svg)](https://crates.io/crates/yog-formats) [![docs.rs](https://docs.rs/yog-formats/badge.svg)](https://docs.rs/yog-formats)

The schemas of Yog's source formats (Yog Data, see `yog-data`): what `yog build` reads and checks, and what Yog-IDLE's editors are generated from (`shape`). Books too (`book`); `yog-book` draws them.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-formats
```

Direct workspace dependencies: [`yog-body`](../yog-body/README.md), [`yog-codegen`](../yog-codegen/README.md), [`yog-codegen-typescript`](../yog-codegen-typescript/README.md), [`yog-core`](../yog-core/README.md), [`yog-data`](../yog-data/README.md), [`yog-font`](../yog-font/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-registry`](../yog-registry/README.md), [`yog-sync`](../yog-sync/README.md), [`yog-worldgen`](../yog-worldgen/README.md).

Documentation: [docs.rs](https://docs.rs/yog-formats), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
