# yog-api

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-api.svg)](https://crates.io/crates/yog-api) [![docs.rs](https://docs.rs/yog-api/badge.svg)](https://docs.rs/yog-api)

模组的主要 Rust API facade：Registry、各领域 API、事件与服务总线、世界、实体、UI、资源和注册。普通模组主要依赖此 crate，而非加载器内部组件。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-api@0.110.12
```

## 第一个模组

```sh
cargo install --locked yog-cli --version 0.64.17
yog new my-mod
cd my-mod
yog build
```

运行前检查所安装加载器的 ABI。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-api
```

直接工作区依赖：[`yog-abi`](../yog-abi/README.zh-CN.md), [`yog-body`](../yog-body/README.zh-CN.md), [`yog-book`](../yog-book/README.zh-CN.md), [`yog-command`](../yog-command/README.zh-CN.md), [`yog-config`](../yog-config/README.zh-CN.md), [`yog-core`](../yog-core/README.zh-CN.md), [`yog-data`](../yog-data/README.zh-CN.md), [`yog-dimensions`](../yog-dimensions/README.zh-CN.md), [`yog-event`](../yog-event/README.zh-CN.md), [`yog-formats`](../yog-formats/README.zh-CN.md), [`yog-gfx`](../yog-gfx/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-interop`](../yog-interop/README.zh-CN.md), [`yog-inventory`](../yog-inventory/README.zh-CN.md), [`yog-logging`](../yog-logging/README.zh-CN.md), [`yog-mirror`](../yog-mirror/README.zh-CN.md), [`yog-network`](../yog-network/README.zh-CN.md), [`yog-registry`](../yog-registry/README.zh-CN.md), [`yog-storage`](../yog-storage/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md), [`yog-ui`](../yog-ui/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-api), [Yog](../../../README.zh-CN.md), [design/bus.md](../../../docs/design/bus.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
