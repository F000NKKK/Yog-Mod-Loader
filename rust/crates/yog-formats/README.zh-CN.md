# yog-formats

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-formats.svg)](https://crates.io/crates/yog-formats) [![docs.rs](https://docs.rs/yog-formats/badge.svg)](https://docs.rs/yog-formats)

Yog 源格式的 schema：.yblock/.yitem、.yrecipe、.ydef、.yres、相关 .yui 数据、.ybook 和 yog.toml；供构建及编辑器使用。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-formats
```

直接工作区依赖：[`yog-body`](../yog-body/README.zh-CN.md), [`yog-codegen`](../yog-codegen/README.zh-CN.md), [`yog-codegen-typescript`](../yog-codegen-typescript/README.zh-CN.md), [`yog-core`](../yog-core/README.zh-CN.md), [`yog-data`](../yog-data/README.zh-CN.md), [`yog-font`](../yog-font/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-registry`](../yog-registry/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md), [`yog-worldgen`](../yog-worldgen/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-formats), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
