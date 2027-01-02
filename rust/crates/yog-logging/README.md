# yog-logging

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-logging.svg)](https://crates.io/crates/yog-logging) [![docs.rs](https://docs.rs/yog-logging/badge.svg)](https://docs.rs/yog-logging)

Yog logging — asynchronous logging macros with a consistent `[yog]` format.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-logging@0.9.6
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


## Asynchronous routes and queued targets

The macros are always asynchronous. A standalone executable installs its
destination once with `install_current` on its existing multi-thread Tokio
runtime, then awaits `ProcessLog::shutdown` at process exit. Game mods
automatically install an enqueue-only host forwarder through Yog API; only
the game owns the logging queue. No per-mod executor or synchronous
destination fallback is created. Before initialization, a bounded
nonblocking startup buffer admits records and the chosen route drains it.
The install reservation is exclusive without holding the buffer mutex during
startup replay. A competing or reentrant installer cannot replace that route;
new startup records are discarded during replay without formatting. If a
forwarder panics, the unattempted FIFO suffix remains available for a retry.
Startup formatting reserves admission without holding the buffer mutex, so a
formatter can install the route without deadlocking. The already formatted
record can join the replay suffix or use the newly published route without
formatting twice; other startup contenders remain best-effort and nonblocking.

The typed `queued::QueuedLogger` API uses the same queue mechanics on an
existing `yog_script_runtime::Scheduler` (published 0.1.0).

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
targets propagate the original terminal outcome to waiters. A target cannot
wait on the very queue that is awaiting that target. The queue faults such
`flush()`, `shutdown()` or `completion()` calls, including a flush
future polled from the target after a suspension, without closing admission
or inserting a new barrier on rejection. Target construction and future
polls carry the queue identity; observer wakes after a committed barrier
are outside that scope. Independent queues remain usable from the target.
This guard follows the target's own future, not arbitrary independently
spawned tasks or external dependency cycles. Nonblocking logging itself
does not use this guard.

### Provider and category rules

Bind a category once, then log only enabled events:

```rust
use yog_logging::{Level, queued::{
    LoggerFilterOptions, LoggerFilterRule, LogLevel, LogPayload, EventId,
    QueuedLogger, FilteredWrite,
}};

fn report(queue: &QueuedLogger) -> FilteredWrite {
    let mut rules = LoggerFilterOptions::new(LogLevel::Information);
    rules.add_rule(LoggerFilterRule::new(
        Some("Game"), Some("Network*Inbound"), Some(LogLevel::Warning),
    ).unwrap());
    let logger = rules.bind(queue, "Yog.Game", Some("Game"), "Network.Inbound");
    logger.try_log_with(Level::Warn, || LogPayload {
        event_id: EventId { id: 21, name: None },
        message: "Packet delayed".into(),
        error: None,
    })
}
```

In production, keep and clone the bound `CategoryLogger` rather than
reselecting rules per event. Provider/alias names are exact; case-insensitive
category prefix or single-wildcard matching follows the authored
System.Logging selector (provider specificity, longest pattern measured in
UTF-16, last matching rule wins ties). Invalid multiple wildcards are
rejected at rule construction. An optional thread-safe `with_filter`
predicate runs after the minimum-level check. Suppressed events return
`FilteredWrite::Filtered` without formatting, reservation or overload loss;
accepted/rejected admission returns `FilteredWrite::Queue(QueueWrite)`.
The existing queue and target are shared; no new worker is created.

The seven portable `LogLevel` thresholds do not renumber the existing
three-level native `Level` ABI. The legacy `QueuedLogger` and `LogTarget`
default to `LogEvent`; a typed target may instead choose
`QueuedLogger<StructuredLogEvent>` / `LogTarget<StructuredLogEvent>`
using the same reservation, batch, flush, shutdown and worker machinery.

### Structured records and compiled layouts

The structured binding accepts the six emitting `LogLevel` values
(`None` is suppressed) and a lazy `StructuredLogPayload`. It retains
the original template and ordered named `LogField` values (null, bool,
all signed and unsigned 8/16/32/64-bit integers, f32/f64 and static/owned
text). Primitive values can be converted directly with `LogValue::from`
without widening or boxing. Bound categories use shared
immutable strings. Duplicate field names are retained; lookup selects
the last occurrence. The legacy `LogEvent` struct and severity ABI are unchanged.

Compile a small NLog-inspired text layout once, for example:

```rust
use yog_logging::queued::LogLayout;

let layout = LogLayout::compile(
    "${level} ${logger} ${message} [${event-properties:item=Count}]"
).unwrap();
// In a target's write_batch: buffer.clear(); layout.write_to(entry, &mut buffer)?;
```

Selectors: `${level}`, `${logger}`, `${message}`, `${event-id}`,
`${event-name}`, `${exception}`, `${message-template}` and
`${event-properties:item=Name}`. `$$` means a literal dollar. Unknown
or unterminated selectors fail at configuration time. Missing values
render empty, explicit null fields as `null`. `write_to` appends to a
target-owned reusable buffer without reparsing or constructing a new
message string. When an owned string is needed, `render` sizes its initial
buffer from the compiled metadata selectors; structured fields are still
looked up only when written. A single renderer produces its value directly.
Automatic YS-to-Rust System.Logging lowering and full
NLog-compatible configuration/targets remain future work.

```sh
cargo test --locked -p yog-logging
cargo test --locked -p yog-logging --release
cargo test --locked -p yog-logging --release --test queued local_admission_cost -- --ignored --nocapture --test-threads=1
cargo test --locked -p yog-logging --release --test queued local_disabled_filter_cost -- --ignored --nocapture --test-threads=1
cargo test --locked -p yog-logging --release --test queued local_compiled_layout_cost -- --ignored --nocapture --test-threads=1
cargo test --locked -p yog-logging --release --test queued local_owned_layout_cost -- --ignored --nocapture --test-threads=1
```

Buffered targets may override the asynchronous `LogTarget::flush` method.
The worker awaits it before acknowledging any flush marker (even with an
empty queue), and once after draining on shutdown. The default is a ready
success for unbuffered targets. A target flush failure is terminal and all
waiting observers receive that original failure.
A panic in a caller-owned flush observer wake callback does not fault the target or discard later accepted entries; the panic hook still reports it.


## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
