# yog-codegen-rust

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-codegen-rust.svg)](https://crates.io/crates/yog-codegen-rust) [![docs.rs](https://docs.rs/yog-codegen-rust/badge.svg)](https://docs.rs/yog-codegen-rust)

yog-codegen 的 Rust 实现：模组生成代码的注释、字面量、名称及代码块。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-codegen-rust
```

直接工作区依赖：[`yog-codegen`](../yog-codegen/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-codegen-rust), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
