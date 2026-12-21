# yog-codegen

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-codegen.svg)](https://crates.io/crates/yog-codegen) [![docs.rs](https://docs.rs/yog-codegen/badge.svg)](https://docs.rs/yog-codegen)

源代码生成基础：Comments、Literals、Identifiers、Blocks、命名风格、字符串转义、文件头、缩进以及仅写入改变的文件。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-codegen
```

文档：[docs.rs](https://docs.rs/yog-codegen), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
