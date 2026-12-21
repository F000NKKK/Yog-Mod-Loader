# yog-runtime

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-runtime.svg)](https://crates.io/crates/yog-runtime) [![docs.rs](https://docs.rs/yog-runtime/badge.svg)](https://docs.rs/yog-runtime)

Java 宿主加载的原生引擎：JNI 入口、Rust 模组加载、C ABI YogApi 及通过 YogBus 路由调用、事件和服务。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-runtime
```

直接工作区依赖：[`yog-abi`](../yog-abi/README.zh-CN.md), [`yog-body`](../yog-body/README.zh-CN.md), [`yog-book`](../yog-book/README.zh-CN.md), [`yog-core`](../yog-core/README.zh-CN.md), [`yog-data`](../yog-data/README.zh-CN.md), [`yog-dimensions`](../yog-dimensions/README.zh-CN.md), [`yog-event`](../yog-event/README.zh-CN.md), [`yog-font`](../yog-font/README.zh-CN.md), [`yog-formats`](../yog-formats/README.zh-CN.md), [`yog-gfx`](../yog-gfx/README.zh-CN.md), [`yog-graphics`](../yog-graphics/README.zh-CN.md), [`yog-hot-reload`](../yog-hot-reload/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-inventory`](../yog-inventory/README.zh-CN.md), [`yog-logging`](../yog-logging/README.zh-CN.md), [`yog-media`](../yog-media/README.zh-CN.md), [`yog-mirror`](../yog-mirror/README.zh-CN.md), [`yog-registry`](../yog-registry/README.zh-CN.md), [`yog-ui`](../yog-ui/README.zh-CN.md), [`yog-worldgen`](../yog-worldgen/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-runtime), [Yog](../../../README.zh-CN.md), [design/bus.md](../../../docs/design/bus.md)。

## 许可证

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
