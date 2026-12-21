# yog-interop

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-interop.svg)](https://crates.io/crates/yog-interop) [![docs.rs](https://docs.rs/yog-interop/badge.svg)](https://docs.rs/yog-interop)

模组间交互宏：yog_export 声明总线服务和数据 schema，import! 生成调用方；编译期生成代码。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-interop@0.30.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-interop
```

直接工作区依赖：[`yog-codegen`](../yog-codegen/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-interop), [Yog](../../../README.zh-CN.md), [design/bus.md](../../../docs/design/bus.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
