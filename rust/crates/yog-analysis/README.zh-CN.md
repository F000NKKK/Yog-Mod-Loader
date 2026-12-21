# yog-analysis

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-analysis.svg)](https://crates.io/crates/yog-analysis) [![docs.rs](https://docs.rs/yog-analysis/badge.svg)](https://docs.rs/yog-analysis)

分析器共享工具：目录源文件、指纹、#if 行指令预处理器，以及带源码位置的诊断报告。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-analysis
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-analysis), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
