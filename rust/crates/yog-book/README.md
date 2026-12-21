# yog-book

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-book.svg)](https://crates.io/crates/yog-book) [![docs.rs](https://docs.rs/yog-book/badge.svg)](https://docs.rs/yog-book)

yog-book — the renderer guide books (the `.ybook` format, `yog_formats::book`) are drawn with, in the game and in Yog-IDLE (`BookRenderer`, `draw2d` alone).

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-book@0.78.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-book
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-formats`](../yog-formats/README.md), [`yog-gfx`](../yog-gfx/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-registry`](../yog-registry/README.md), [`yog-sync`](../yog-sync/README.md), [`yog-ui`](../yog-ui/README.md).

Documentation: [docs.rs](https://docs.rs/yog-book), [Yog](../../../README.md), [design/ybook.md](../../../docs/design/ybook.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
