# yog-data

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-data.svg)](https://crates.io/crates/yog-data) [![docs.rs](https://docs.rs/yog-data/badge.svg)](https://docs.rs/yog-data)

Yog Data: Substrate Data (one model, text, binary, frames and schemas) with Yog's domain declared over it — the kinds of content, tags, mod resources, translation keys, texts players read, images and colours. See `docs/design/yog-data.md`.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-data@0.15.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-data
```

Direct workspace dependencies: [`yog-codegen`](../yog-codegen/README.md), [`yog-codegen-typescript`](../yog-codegen-typescript/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-logging`](../yog-logging/README.md).

Documentation: [docs.rs](https://docs.rs/yog-data), [Yog](../../../README.md), [design/yog-data.md](../../../docs/design/yog-data.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
