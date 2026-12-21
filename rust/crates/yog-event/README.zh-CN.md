# yog-event

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-event.svg)](https://crates.io/crates/yog-event) [![docs.rs](https://docs.rs/yog-event/badge.svg)](https://docs.rs/yog-event)

总线按领域组织的类型化事件和服务词汇；订阅及提供服务通过 yog-api Registry。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-event@0.16.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-event
```

直接工作区依赖：[`yog-body`](../yog-body/README.zh-CN.md), [`yog-codegen`](../yog-codegen/README.zh-CN.md), [`yog-codegen-java`](../yog-codegen-java/README.zh-CN.md), [`yog-core`](../yog-core/README.zh-CN.md), [`yog-data`](../yog-data/README.zh-CN.md), [`yog-dimensions`](../yog-dimensions/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-mirror`](../yog-mirror/README.zh-CN.md), [`yog-registry`](../yog-registry/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-event), [Yog](../../../README.zh-CN.md), [design/bus.md](../../../docs/design/bus.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
