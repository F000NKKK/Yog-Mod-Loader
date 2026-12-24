# yog-script-runtime

The native execution foundation for compiled Yog Script tasks. A compiler-produced
Rust future holds its typed frame, locals and resume points; the runtime schedules
the ready frame, not the source program.

`Task<T>` is an eager, repeatably observable operation. Outcomes are shared by
reference rather than cloning user-owned values. `TaskCompletionSource<T>` settles
one result, error or cancellation; dropping an unfinished source faults its
observers. Awaiting is nonblocking, and dropping one observer removes its waker
without cancelling the producer or other observers.

`Scheduler` runs stackless futures on a configured M:N worker pool, backed by
Tokio's work-stealing executor. A constant `SchedulerPlan` selects worker count
and a compute-only, timer, I/O or full event-driver configuration; drivers
not required by the plan are not enabled. The experimental runtime-linked generator emits a compute-only plan for
scalar Task input continuations and a timer plan for supported literal delays;
the host supplies worker count. A scheduled frame receives one
executor task, not one thread or a second supervisor task. Its failure or
cancellation is published to every observer. For unwinding builds, panics are
caught at the poll boundary; aborting builds cannot catch panics. Cancellation
is cooperative at suspension points: blocking calls and CPU-only code are not
forcibly interrupted. The host owns the scheduler and may explicitly shut it down
with a timeout at the synchronous application boundary.

The experimental `yog-script-generator script --runtime File.ys` path
links this source-built crate for static scalar Task-input continuations.
`Task::start` eagerly polls the compiled frame, then schedules the same
pinned future on an entered multi-threaded runtime if it is pending.
The host enters it through `Scheduler::with_context` at synchronous task
creation; there is no hidden thread-per-call runtime. A pending frame
without a scheduler faults rather than blocking. General generated async
methods remain future work; ordinary ready-only native lowering still elides
the runtime.
The compiler generates the typed state machine and execution route; I/O,
wakeup order and thread assignment are decided dynamically, so scheduling cannot
be a fixed compile-time timeline.

`CancellationTokenSource` (the standard-library name of `CancellationSource`)
broadcasts cancellation to independently cloned tokens. `CancellationToken::none()`
or Default never cancels and needs no completion allocation. Linked sources
observe any parent and their own signal, flattening duplicate ancestry once
without a forwarding task per parent. Cancellation does not propagate back
to a parent. Dropping the native source cancels its lifetime; dropping one
waiter unregisters only that waiter's observations.

`CancellationToken::race` and `spawn_with_cancellation` race cancellation against
a frame without blocking, with cancellation winning a simultaneous ready
poll. The None path directly awaits the operation. Native runtime-linked
generation supports the bundled `CancellationToken` parameter and explicit
`ThrowIfCancellationRequested()` statements before/after scalar awaits; no
implicit cancellation of an upstream task is added. A checked body without
suspension directly constructs a completed or cancelled task, without a
pinned future. JVM cancellation currently reports a panic through the task's
fault path; native reports a distinct cancelled outcome. Native host deadlines
use `CancellationTokenSource::cancel_after(&scheduler, duration)` and
`clear_deadline()`. They reuse the existing timer-enabled
scheduler, atomically revoke a superseded registration, and publish
cancellation outside the source gate. Scheduler shutdown drops pending
timers; a live source can be rearmed. Native callback registration,
language-level source/deadline construction, channels and general select
remain subsequent layers.
