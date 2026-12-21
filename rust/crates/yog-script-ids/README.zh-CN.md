# yog-script-ids

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-script-ids.svg)](https://crates.io/crates/yog-script-ids) [![docs.rs](https://docs.rs/yog-script-ids/badge.svg)](https://docs.rs/yog-script-ids)

Yog Script 共用名称：System、CLR、库成员、单位、Java 及 JVM runtime，供分析器、编译器和工具统一使用。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-script-ids
```

文档：[docs.rs](https://docs.rs/yog-script-ids), [Yog](../../../README.zh-CN.md), [design/ys-system-library.md](../../../docs/design/ys-system-library.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
