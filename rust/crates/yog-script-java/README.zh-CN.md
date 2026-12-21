# yog-script-java

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-script-java.svg)](https://crates.io/crates/yog-script-java) [![docs.rs](https://docs.rs/yog-script-java/badge.svg)](https://docs.rs/yog-script-java)

从已检查 Yog Script 生成 Java：静态方法、嵌套类型、dev.yog.script 运行时及 dev.yog.api 总线；未支持构造报告 YS0032。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-script-java
```

直接工作区依赖：[`yog-analysis`](../yog-analysis/README.zh-CN.md), [`yog-codegen`](../yog-codegen/README.zh-CN.md), [`yog-codegen-java`](../yog-codegen-java/README.zh-CN.md), [`yog-data`](../yog-data/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-script-analyze`](../yog-script-analyze/README.zh-CN.md), [`yog-script-ids`](../yog-script-ids/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-script-java), [Yog](../../../README.zh-CN.md), [design/ys.md](../../../docs/design/ys.md)。

## 许可证

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
