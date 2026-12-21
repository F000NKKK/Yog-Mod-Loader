# yog-script-build

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-script-build.svg)](https://crates.io/crates/yog-script-build) [![docs.rs](https://docs.rs/yog-script-build/badge.svg)](https://docs.rs/yog-script-build)

编译器核心：检查 .ys/.yns 及对应游戏版本的类索引；接受 CLI 提供的项目源码，而不管理项目本身。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-script-build
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-home`](../yog-home/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-mappings`](../yog-mappings/README.zh-CN.md), [`yog-script-analyze`](../yog-script-analyze/README.zh-CN.md), [`yog-script-ids`](../yog-script-ids/README.zh-CN.md), [`yog-script-java`](../yog-script-java/README.zh-CN.md), [`yog-script-run`](../yog-script-run/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-script-build), [Yog](../../../README.zh-CN.md), [design/ys.md](../../../docs/design/ys.md)。

## 许可证

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
