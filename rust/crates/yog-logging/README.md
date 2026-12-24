# yog-logging

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-logging.svg)](https://crates.io/crates/yog-logging) [![docs.rs](https://docs.rs/yog-logging/badge.svg)](https://docs.rs/yog-logging)

Yog logging — lightweight logging macros with a consistent `[yog]` format.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-logging@0.8.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Example from the API documentation

```rust
yog_logging::info!("loaded {} mods", 3);
yog_logging::warn!("slow tick: {}ms", 51);
yog_logging::error!("failed: {}", "boom");
```

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-logging
```

Direct workspace dependencies: [`yog-sync`](../yog-sync/README.md).

Documentation: [docs.rs](https://docs.rs/yog-logging), [Yog](../../../README.md).


## Optional queued targets (source SDK)

Enable the `queued` Cargo feature to use `queued::QueuedLogger` with
a caller-owned `yog_script_runtime::Scheduler`. It reuses the scheduler's
workers and Tokio's single-reader channel; the synchronous macros, sink
and default dependency graph are unchanged. This source SDK path depends
on yog-script-runtime 0.1.0; it is not yet a published package feature.

A `LogTarget` implements asynchronous `write_batch(&mut self, &[LogEvent])`.
An owned event carries the existing native level, category, event
identifier/name, message and optional error. The identifier compares by
number, like the YS EventId. The target should use nonblocking I/O or the
host's blocking facility; no separate thread or executor is created.

The bound includes producer reservations, queued entries and in-flight
batches. `try_log_with(|| event)` checks/reserves capacity before
formatting, returning Accepted, Full (drop newest) or Closed. The worker
gathers only immediately available entries, never crosses a flush barrier,
reuses its batch vector and releases the whole batch's capacity at once.
`flush()` inserts a marker immediately, returning an independently
droppable observation future. `shutdown()` closes admission, drains
accepted sends, and returns a repeatable Task outcome. In-flight sends
racing shutdown either reach the drain or return Closed. Failed/cancelled
targets propagate the original terminal outcome to waiters.

The native host contract is not yet automatic YS-to-Rust lowering of
System.Logging or full NLog-style configuration. It deliberately keeps
the existing three-level native ABI.

```sh
cargo test --locked -p yog-logging --features queued
cargo test --locked -p yog-logging --features queued --release
cargo test --locked -p yog-logging --features queued --release --test queued local_admission_cost -- --ignored --nocapture --test-threads=1
```

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
