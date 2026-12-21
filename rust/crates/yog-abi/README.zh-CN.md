# yog-abi

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-abi.svg)](https://crates.io/crates/yog-abi) [![docs.rs](https://docs.rs/yog-abi/badge.svg)](https://docs.rs/yog-abi)

模组与运行时之间的稳定 C ABI：仅 repr(C)，公共结构体不含 trait object、泛型或 std 类型。加载时校验 ABI：major 必须相同，minor 不得更新。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-abi
```

直接工作区依赖：[`yog-sync`](../yog-sync/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-abi), [Yog](../../../README.zh-CN.md), [design/bus.md](../../../docs/design/bus.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
