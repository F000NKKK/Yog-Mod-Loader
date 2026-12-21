# yog-font

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-font.svg)](https://crates.io/crates/yog-font) [![docs.rs](https://docs.rs/yog-font/badge.svg)](https://docs.rs/yog-font)

.yfont 字体格式，字形以矢量及位图绘制表达，支持 shaping、连字、上下文形态和栅格化，用于 UI、书籍和游戏。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-font@0.12.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-font
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-graphics`](../yog-graphics/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-font), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
