# yog-core

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-core.svg)](https://crates.io/crates/yog-core) [![docs.rs](https://docs.rs/yog-core/badge.svg)](https://docs.rs/yog-core)

各领域 API 共享的小型核心类型与句柄、Yog Data 记录和 mirror 位置，由 yog-api 重新导出。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-core@0.15.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-core
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-mirror`](../yog-mirror/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-core), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
