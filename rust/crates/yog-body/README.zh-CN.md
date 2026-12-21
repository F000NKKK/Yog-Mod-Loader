# yog-body

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-body.svg)](https://crates.io/crates/yog-body) [![docs.rs](https://docs.rs/yog-body/badge.svg)](https://docs.rs/yog-body)

.ymodel 骨骼、.yanim 动画、模型准备、姿势、动画分层、伪装和变形、镜头及移动。Wire 描述实体帧与模组操作。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-body@0.13.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-body
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-graphics`](../yog-graphics/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-body), [Yog](../../../README.zh-CN.md), [design/yog-body.md](../../../docs/design/yog-body.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
