# yog-hot-reload

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-hot-reload.svg)](https://crates.io/crates/yog-hot-reload) [![docs.rs](https://docs.rs/yog-hot-reload/badge.svg)](https://docs.rs/yog-hot-reload)

安全替换原生库的基础组件及控制套接字协议。模组注册表知识由实现 ModuleRegistry 的宿主拥有。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-hot-reload
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-hot-reload), [Yog](../../../README.zh-CN.md)。

## 许可证

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
