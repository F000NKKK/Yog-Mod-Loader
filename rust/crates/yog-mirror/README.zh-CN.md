# yog-mirror

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-mirror.svg)](https://crates.io/crates/yog-mirror) [![docs.rs](https://docs.rs/yog-mirror/badge.svg)](https://docs.rs/yog-mirror)

共享内存中的游戏热点数据 mirror：提供方按请求频率写入，读取方原地访问，无需每次复制或调用。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-mirror
```

直接工作区依赖：[`yog-abi`](../yog-abi/README.zh-CN.md), [`yog-data`](../yog-data/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-mirror), [Yog](../../../README.zh-CN.md), [design/bus.md](../../../docs/design/bus.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
