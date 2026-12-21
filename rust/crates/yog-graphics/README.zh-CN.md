# yog-graphics

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-graphics.svg)](https://crates.io/crates/yog-graphics) [![docs.rs](https://docs.rs/yog-graphics/badge.svg)](https://docs.rs/yog-graphics)

统一图形基础：Color、Vec2/Vec3/Mat4、Rect、Seg、RGBA Image、Op 及将公共模型渲染为像素的 Canvas。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-graphics@0.12.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-graphics
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-graphics), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
