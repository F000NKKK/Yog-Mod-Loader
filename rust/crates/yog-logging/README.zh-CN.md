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


## 可选异步队列（源码 SDK）

启用 Cargo 的 `queued` 功能，将 `queued::QueuedLogger` 连接到调用方已有的
`yog_script_runtime::Scheduler`，复用同一工作线程池和 Tokio 单消费者通道。
默认同步日志宏和依赖不变；此功能尚未随包发布。

`LogTarget` 实现异步 `write_batch(&mut self, &[LogEvent])`。容量包括生产者预留、
排队和写入中的事件。`try_log_with(|| event)` 先预留容量，再格式化；满时丢弃最新
事件，不等待 I/O。消费者批量取出已有事件，不跨越 flush 标记，并复用批次缓冲区。
`flush()` 立即插入标记；`shutdown()` 关闭入口并处理已接受的事件。
目标故障或取消会传递到等待者。不创建额外调度器。

目前这是原生宿主 API，尚未实现完整的 YS System.Logging 原生降级或 NLog 式配置。

```sh
cargo test --locked -p yog-logging --features queued
cargo test --locked -p yog-logging --features queued --release
```

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
