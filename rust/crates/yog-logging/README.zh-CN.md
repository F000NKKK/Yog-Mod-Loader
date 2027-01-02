# yog-logging

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-logging.svg)](https://crates.io/crates/yog-logging) [![docs.rs](https://docs.rs/yog-logging/badge.svg)](https://docs.rs/yog-logging)

基于 log 的轻量日志宏，统一 [yog] 格式；仅在日志调用启用时格式化。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-logging@0.9.6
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


## 异步路由与队列

日志宏始终异步。独立程序在现有多线程 Tokio 运行时通过
`install_current` 安装一次目标，退出时等待 `ProcessLog::shutdown`。
游戏模组通过 Yog API 自动转发到宿主的队列，不为每个模组创建执行器，
也不退回同步输出。初始化前使用有界非阻塞缓冲区。
重放启动缓冲区时独占安装权，但不在调用宿主转发函数时持有缓冲区互斥锁。
并发或重入安装不能替换已选定的路由；重放期间的新启动日志无需格式化即丢弃。
转发函数发生 panic 时，尚未尝试的 FIFO 后缀保留供下次安装使用。
启动格式化时仅预留准入权，不持有缓冲区互斥锁；格式化器可安全安装路由。
已格式化记录可以加入重放后缀或直接提交给新发布的路由，无需再次格式化。
其他竞争的启动日志仍采用尽力而为的非阻塞准入。
类型化 `queued::QueuedLogger` 使用同一机制和已发布的
`yog_script_runtime::Scheduler` 0.1.0。

`LogTarget` 实现异步 `write_batch(&mut self, &[LogEvent])`。容量包括生产者预留、
排队和写入中的事件。`try_log_with(|| event)` 先预留容量，再格式化；满时丢弃最新
事件，不等待 I/O。消费者批量取出已有事件，不跨越 flush 标记，并复用批次缓冲区。
`flush()` 立即插入标记；`shutdown()` 关闭入口并处理已接受的事件。
目标故障或取消会传递到等待者。不创建额外调度器。目标不能等待正在等待自身的队列：
在该目标中调用 `flush()`、`shutdown()` 或 `completion()` 会返回错误，不关闭
入口，也不插入新标记。保护覆盖目标 future 的构建与轮询，包括 await 后的继续执行；
标记完成后的观察者唤醒不在此范围内。其他独立队列仍可使用；独立启动的任务和外部
依赖环不在保护范围。非阻塞日志准入路径保持不变。

`LoggerFilterOptions` 和 `LoggerFilterRule` 在 `options.bind(&queue, provider, alias, category)`
绑定类别时选择规则。提供者名称和别名精确匹配；类别不区分大小写，支持前缀或单个
`*`。优先级与 System.Logging 一致：指定提供者优先、最长模式（UTF-16），
同长度时最后匹配的规则优先。无效模式在构建时拒绝。`with_filter` 可添加
线程安全的谓词，在最低级别检查后调用。

重复使用绑定的 `CategoryLogger`。`try_log_with(level, || LogPayload { ... })`
对已过滤事件返回 `FilteredWrite::Filtered`，不格式化、不预留容量，也不增加
过载丢弃计数；其余返回同一队列的 `FilteredWrite::Queue(QueueWrite)`。
七个 `LogLevel` 阈值不改变原有 Info/Warn/Error `Level` ABI。
`QueuedLogger<StructuredLogEvent>` 与 `LogTarget<StructuredLogEvent>`
复用同一队列、批次和完成机制，并支持六个可输出的 LogLevel、原始模板以及
有类型的命名字段（全部有符号与无符号 8/16/32/64 位整数、bool、f32/f64、文本和 null）。
`LogValue::from` 保留原始类型，无需类型拓宽或装箱。旧的 LogEvent 和 Level ABI 不变。
`LogLayout::compile` 预先解析类似 NLog 的文本布局；`write_to` 使用目标端
复用的缓冲区，不重复解析。需要独立字符串时，`render` 按预编译的元数据
选择器预留初始缓冲区；结构化字段仅在写入时查找。单个选择器直接生成字符串。
未知的布局选择器在配置阶段拒绝。
完整 YS System.Logging 原生降级和 NLog 配置仍待实现。

```sh
cargo test --locked -p yog-logging
cargo test --locked -p yog-logging --release
```

缓冲目标可覆盖异步 `LogTarget::flush` 方法。工作线程在确认每个 flush
标记之前（即使队列为空）以及最终排空后等待它。非缓冲目标的默认实现
立即成功。flush 失败是终止错误，所有等待者收到原始错误。
调用方的 flush 观察者唤醒回调发生 panic 时，不会使目标失败或丢弃随后已接受的日志；panic hook 仍报告该异常。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
