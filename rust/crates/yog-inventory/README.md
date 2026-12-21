# yog-inventory

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-inventory.svg)](https://crates.io/crates/yog-inventory) [![docs.rs](https://docs.rs/yog-inventory/badge.svg)](https://docs.rs/yog-inventory)

yog-inventory — real Minecraft Container/Menu screens for Yog mods.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-inventory@0.29.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-inventory
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md).

Documentation: [docs.rs](https://docs.rs/yog-inventory), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
