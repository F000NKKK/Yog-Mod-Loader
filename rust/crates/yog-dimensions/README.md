# yog-dimensions

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-dimensions.svg)](https://crates.io/crates/yog-dimensions) [![docs.rs](https://docs.rs/yog-dimensions/badge.svg)](https://docs.rs/yog-dimensions)

yog-dimensions — custom Minecraft dimension definitions for Yog mods.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-dimensions@0.22.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-dimensions
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-ids`](../yog-ids/README.md).

Documentation: [docs.rs](https://docs.rs/yog-dimensions), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
