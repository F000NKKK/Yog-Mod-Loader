# yog-media

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-media.svg)](https://crates.io/crates/yog-media) [![docs.rs](https://docs.rs/yog-media/badge.svg)](https://docs.rs/yog-media)

游戏和编辑器共用的媒体处理：图片解码为 RGBA/PNG、SVG 栅格化、AV1 解码为 RGBA 帧。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-media@0.12.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-media
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-graphics`](../yog-graphics/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-media), [Yog](../../../README.zh-CN.md), [design/video.md](../../../docs/design/video.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
