# yog-logging

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-logging.svg)](https://crates.io/crates/yog-logging) [![docs.rs](https://docs.rs/yog-logging/badge.svg)](https://docs.rs/yog-logging)

基于 log 的轻量日志宏，统一 [yog] 格式；仅在日志调用启用时格式化。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-logging@0.8.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## API 文档示例

```rust
yog_logging::info!("loaded {} mods", 3);
yog_logging::warn!("slow tick: {}ms", 51);
yog_logging::error!("failed: {}", "boom");
```

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-logging
```

直接工作区依赖：[`yog-sync`](../yog-sync/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-logging), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
