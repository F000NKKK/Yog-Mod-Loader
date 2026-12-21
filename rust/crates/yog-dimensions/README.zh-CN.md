# yog-dimensions

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-dimensions.svg)](https://crates.io/crates/yog-dimensions) [![docs.rs](https://docs.rs/yog-dimensions/badge.svg)](https://docs.rs/yog-dimensions)

Minecraft 维度及维度类型、物理和区块生成定义，在 Registry 生命周期注册。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-dimensions@0.22.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-dimensions
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-dimensions), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
