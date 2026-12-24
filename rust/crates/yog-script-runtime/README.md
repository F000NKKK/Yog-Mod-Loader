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
not required by the plan are not enabled. The actual generated async compiler
will supply that plan; host code can already construct it with `const fn`. A scheduled frame receives one
executor task, not one thread or a second supervisor task. Its failure or
cancellation is published to every observer. For unwinding builds, panics are
caught at the poll boundary; aborting builds cannot catch panics. Cancellation
is cooperative at suspension points: blocking calls and CPU-only code are not
forcibly interrupted. The host owns the scheduler and may explicitly shut it down
with a timeout at the synchronous application boundary.

This crate is not yet wired into general generated Yog Script async methods.
The separately proven ready-only native lowering still elides the runtime.
The compiler will generate the typed state machine and execution route; I/O,
wakeup order and thread assignment are decided dynamically, so scheduling cannot
be a fixed compile-time timeline. A `CancellationSource` broadcasts cancellation to independently cloned tokens;
`spawn_with_cancellation` races that signal against the compiled frame without
blocking. Parented contexts/deadlines, language channels and general select
are subsequent layers.
