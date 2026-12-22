# yog-script

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-script.svg)](https://crates.io/crates/yog-script) [![docs.rs](https://docs.rs/yog-script/badge.svg)](https://docs.rs/yog-script)

yog-script 工具，使用 yog-script-build 编译器核心检查 .ys/.yns 并构建游戏类索引。

要求 Rust 1.100.0。

## 安装

```sh
cargo install --locked yog-script --version 0.10.0
yog-script --help
```

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-script
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-logging`](../yog-logging/README.zh-CN.md), [`yog-script-analyze`](../yog-script-analyze/README.zh-CN.md), [`yog-script-build`](../yog-script-build/README.zh-CN.md), [`yog-script-run`](../yog-script-run/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-script), [Yog](../../../README.zh-CN.md), [design/ys.md](../../../docs/design/ys.md)。

## 许可证

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
