# yog-graphics

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-graphics.svg)](https://crates.io/crates/yog-graphics) [![docs.rs](https://docs.rs/yog-graphics/badge.svg)](https://docs.rs/yog-graphics)

yog-graphics — the graphics primitives every Yog crate shares, so a color, a rectangle or a picture is one type everywhere: `Color`, `Vec2`/`Vec3`/`Mat4`, `Rect`, vector `Seg` paths, RGBA `Image`s, drawings (`Op`: paths filled and stroked, images) and a `Canvas` that paints them to pixels.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-graphics@0.12.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-graphics
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md).

Documentation: [docs.rs](https://docs.rs/yog-graphics), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
