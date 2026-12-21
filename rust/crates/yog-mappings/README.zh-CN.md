# yog-mappings

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-mappings.svg)](https://crates.io/crates/yog-mappings) [![docs.rs](https://docs.rs/yog-mappings/badge.svg)](https://docs.rs/yog-mappings)

Minecraft 名称映射：Mojang 名称及 Fabric/Forge 运行时名称、jar 和 mappings 下载，以及工具和构建共用的缓存。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-mappings
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-event`](../yog-event/README.zh-CN.md), [`yog-home`](../yog-home/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-mappings), [Yog](../../../README.zh-CN.md), [design/nanites.md](../../../docs/design/nanites.md)。

## 许可证

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
