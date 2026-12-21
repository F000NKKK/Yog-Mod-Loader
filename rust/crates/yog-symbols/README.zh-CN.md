# yog-symbols

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-symbols.svg)](https://crates.io/crates/yog-symbols) [![docs.rs](https://docs.rs/yog-symbols/badge.svg)](https://docs.rs/yog-symbols)

从带调试符号的模组原生库解析 DWARF 地址和源码位置，用于调试器及诊断。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-symbols
```

直接工作区依赖：[`yog-ids`](../yog-ids/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-symbols), [Yog](../../../README.zh-CN.md)。

## 许可证

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
