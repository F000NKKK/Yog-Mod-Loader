# yog-book

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-book.svg)](https://crates.io/crates/yog-book) [![docs.rs](https://docs.rs/yog-book/badge.svg)](https://docs.rs/yog-book)

游戏和 Yog-IDLE 共用的 .ybook 指南渲染器：BookRenderer 通过 draw2d 绘制，书籍结构由 yog-formats 定义。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-book@0.78.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-book
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-formats`](../yog-formats/README.zh-CN.md), [`yog-gfx`](../yog-gfx/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-registry`](../yog-registry/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md), [`yog-ui`](../yog-ui/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-book), [Yog](../../../README.zh-CN.md), [design/ybook.md](../../../docs/design/ybook.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
