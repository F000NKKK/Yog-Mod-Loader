# yog-debugger

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-debugger.svg)](https://crates.io/crates/yog-debugger) [![docs.rs](https://docs.rs/yog-debugger/badge.svg)](https://docs.rs/yog-debugger)

模组原生调试器：Linux、Windows、macOS 上的断点、单步、线程及局部变量，通过有限的 DAP 接口控制。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

在 macOS 上，如果当前系统同时提供新的两个 Mach 函数，调试器使用基于令牌的
线程暂停和恢复操作。较旧的受支持 macOS 版本使用原有的成对线程操作。每个
已暂停的线程独立恢复或清理，已消耗的暂停令牌不会再次使用。


## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-debugger
```

直接工作区依赖：[`yog-hot-reload`](../yog-hot-reload/README.zh-CN.md), [`yog-symbols`](../yog-symbols/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-debugger), [Yog](../../../README.zh-CN.md)。

## 许可证

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
