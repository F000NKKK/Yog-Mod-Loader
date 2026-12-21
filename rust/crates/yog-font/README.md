# yog-font

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-font.svg)](https://crates.io/crates/yog-font) [![docs.rs](https://docs.rs/yog-font/badge.svg)](https://docs.rs/yog-font)

yog-font — the one kind of font in Yog: what `.yui` screens, books, textures, the IDE and the game's own text (chat, signs, tooltips) all draw text with.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-font@0.12.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-font
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-graphics`](../yog-graphics/README.md).

Documentation: [docs.rs](https://docs.rs/yog-font), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
