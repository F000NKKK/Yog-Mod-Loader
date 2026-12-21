# yog-registry

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-registry.svg)](https://crates.io/crates/yog-registry) [![docs.rs](https://docs.rs/yog-registry/badge.svg)](https://docs.rs/yog-registry)

Content registration — declare custom items and blocks from Rust.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-registry@0.46.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Example from the API documentation

```rust
# use yog_registry::{ItemDef, BlockDef, FoodDef};
ItemDef::new("mymod:ruby").name("Ruby").tooltip("A shiny gem.").max_stack(16);
ItemDef::new("mymod:pie").food(FoodDef::new(4, 0.3));
BlockDef::new("mymod:lamp").light_level(15).sound("stone");
```

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-registry
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-graphics`](../yog-graphics/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-sync`](../yog-sync/README.md).

Documentation: [docs.rs](https://docs.rs/yog-registry), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
