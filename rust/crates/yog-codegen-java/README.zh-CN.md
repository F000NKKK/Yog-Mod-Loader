# yog-codegen-java

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-codegen-java.svg)](https://crates.io/crates/yog-codegen-java) [![docs.rs](https://docs.rs/yog-codegen-java/badge.svg)](https://docs.rs/yog-codegen-java)

yog-codegen 的 Java 语言实现：生成宿主代码的注释、字面量、名称、保留字及代码块。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-codegen-java
```

直接工作区依赖：[`yog-codegen`](../yog-codegen/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-codegen-java), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
