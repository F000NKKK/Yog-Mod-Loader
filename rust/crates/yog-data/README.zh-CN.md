# yog-data

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-data.svg)](https://crates.io/crates/yog-data) [![docs.rs](https://docs.rs/yog-data/badge.svg)](https://docs.rs/yog-data)

建立在 Substrate Data 上的 Yog 领域模型：内容类型、标签、.yres、本地化键、文本、图片和颜色；导出 Value、Schema 及编码 API。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-data@0.15.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-data
```

直接工作区依赖：[`yog-codegen`](../yog-codegen/README.zh-CN.md), [`yog-codegen-typescript`](../yog-codegen-typescript/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-logging`](../yog-logging/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-data), [Yog](../../../README.zh-CN.md), [design/yog-data.md](../../../docs/design/yog-data.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
