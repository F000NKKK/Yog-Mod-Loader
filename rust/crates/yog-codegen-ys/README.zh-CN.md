# yog-codegen-ys

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-codegen-ys.svg)](https://crates.io/crates/yog-codegen-ys) [![docs.rs](https://docs.rs/yog-codegen-ys/badge.svg)](https://docs.rs/yog-codegen-ys)

为模组绑定、内容 ID 及 .yui code-behind 生成 Yog Script，使用 yog-script-analyze 的拼写规则。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-codegen-ys
```

直接工作区依赖：[`yog-codegen`](../yog-codegen/README.zh-CN.md), [`yog-script-analyze`](../yog-script-analyze/README.zh-CN.md), [`yog-script-ids`](../yog-script-ids/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-codegen-ys), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
