# yog-media

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-media.svg)](https://crates.io/crates/yog-media) [![docs.rs](https://docs.rs/yog-media/badge.svg)](https://docs.rs/yog-media)

yog-media — media as the game takes it, whatever it was made as: the build and the IDE read a mod's sources through here, so both see the same picture. Pictures: any format `image::EXTENSIONS` lists, decoded to RGBA, written as PNG; SVG documents rasterized. Video: AV1 packets decoded into RGBA frames.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-media@0.12.1
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-media
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-graphics`](../yog-graphics/README.md), [`yog-ids`](../yog-ids/README.md).

Documentation: [docs.rs](https://docs.rs/yog-media), [Yog](../../../README.md), [design/video.md](../../../docs/design/video.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
