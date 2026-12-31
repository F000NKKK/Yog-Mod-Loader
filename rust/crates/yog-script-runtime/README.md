# yog-script-runtime

The native execution foundation for compiled Yog Script tasks. A compiler-produced
Rust future holds its typed frame, locals and resume points; the runtime schedules
the ready frame, not the source program.

`Task<T>` is an eager, repeatably observable operation. Outcomes are shared by
reference rather than cloning user-owned values. `TaskCompletionSource<T>` settles
one result, error or cancellation; dropping an unfinished source faults its
observers. Awaiting is nonblocking, and dropping one observer removes its waker
without cancelling the producer or other observers.
A contextual terminal wait prohibition also follows a combination whose
remaining inputs at construction observe the same actual completion, even
with repeated handles and already successful companions in WhenAll.
Distinct contextual guards are retained once each; a local refusal never
settles the underlying task. Independent pending inputs can still win a
race or fail a join. This is not a general dynamic dependency-cycle solver.

Status-only observations of shared tasks use one atomic acquire load; the
winning terminal outcome publishes its status before releasing the payload lock
and waking observers. A pending result query returns directly from that
acquire load; settled duplicate completion attempts and removal of already
retired observers also bypass the registration lock. A racing producer
that still observes Pending must pass the original locked admission gate.
Completed payload access and live waiter registrations retain their original
locked ownership and cancellation semantics.

Checked scalar await expressions borrow a task through a copy-valued observer. A ready success copies the scalar directly; a settled pending task uses the same terminal lock and waiter registry, without cloning either the task handle or the result Arc. Faults and cancellation preserve their original outcomes, and removing one observer never cancels the producer. The public owning TaskFuture/TaskOutcome path remains unchanged for host callers and reference payloads. Discarded materialized awaits borrow completion directly, even for non-Copy results. The same terminal state and waiter registry preserve faults, cancellation and repeated value observations without cloning the discarded payload or task handle.

The checked authored `TaskCompletionSource` and scalar `TaskCompletionSource<T>`
local constructors use `ScriptCompletionSource<T>` over the same shared state.
They expose Task, SetResult/TrySetResult, SetCanceled/TrySetCanceled and
SetException/TrySetException with a bundled Error carrying a literal or owned
string parameter,
including repeatable awaits and status. Unlike a host producer lease,
dropping an authored source leaves an incomplete published task pending.
Only the winning completion allocates its shared payload; a rejected scalar
TrySetResult or TrySetException allocates nothing. Arbitrary escaping source
aliases, Error identity and general string computation remain outside this
native subset.

`Scheduler` runs stackless futures on a configured M:N worker pool, backed by
Tokio's work-stealing executor. A constant `SchedulerPlan` selects worker count
and a compute-only, timer, I/O or full event-driver configuration; drivers
not required by the plan are not enabled. The experimental runtime-linked generator emits a compute-only plan for
scalar Task input continuations and a timer plan for supported literal or parameterized delays;
the host supplies worker count. A scheduled frame receives one
executor task, not one thread or a second supervisor task. Its failure or
cancellation is published to every observer. For unwinding builds, panics are
caught at the poll boundary; aborting builds cannot catch panics. Cancellation
is cooperative at suspension points: blocking calls and CPU-only code are not
forcibly interrupted. The host owns the scheduler and may explicitly shut it down
with a timeout at the synchronous application boundary.

At an unwind boundary, the original task fault is materialized before disposing of the panic payload. A custom payload whose destructor panics cannot replace that fault with cancellation, a different message, or a synchronous unwind. This applies to eager and suspended native frames and direct/parallel owned batches; panic hooks still run normally.

The `yog-script-generator script File.ys` native path automatically
links this crate when a checked continuation needs a scheduler, including
static scalar Task-input continuations
(`u8`, `i32`, `i64`, `f32`, `f64`, `bool`). Byte Task and channel
payloads retain the unsigned range; the ready-only generated `YogTask<u8>`
is one byte. Binary32 tasks and channel payloads
keep their original width and raw transport bits; the ready-only generated
`YogTask<f32>` is four bytes without a runtime allocation. IEEE floating
division/remainder are non-faulting, including zero divisors.
`Task::start` eagerly polls the compiled frame, then schedules the same
pinned future on an entered multi-threaded runtime if it is pending.
The host enters it through `Scheduler::with_context` at synchronous task
creation; there is no hidden thread-per-call runtime. A pending frame
without a scheduler faults rather than blocking. General generated async
methods remain future work; ordinary ready-only native lowering still elides
the runtime.
Directly awaited Task.Delay supports ordinary Seconds and TimeSpan
parameters with optional cancellation. TimeSpan retains exact 100 ns
ticks at the native boundary; checked conversion faults before cancellation
on invalid input. The timer is fused into the enclosing frame, without
a separate child Task. A zero delay still uses the shared timer driver.
A locally materialized Task.Delay starts immediately, independently of
observation, with one timer frame and repeatable status/results. Dropping
its handle does not stop the timer. A pre-cancelled valid delay creates no
timer; invalid cancellable durations fail at the call. Materialized cancellable delays publish cancellation synchronously from the token, even before the timer frame is first polled. Expiry and shutdown detach the registration; no extra worker is created. Direct fused await remains cooperative. General duration
expressions and escaping Task aliases remain future work. Exact immutable local scalar/void Task aliases retain the same runtime completion (clone only the handle); ready-only scalar aliases copy the already-computed inline value without allocating. Exact immutable aliases of the materialized scalar/void WhenAny outer task also clone only its shared handle, preserving the original winning task across repeated observations. Mutable/rebound, escaping, array-result and other unsupported nested-result aliases remain rejected.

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
pinned future. Both JVM and native tasks distinguish cancellation from
ordinary faults. Native host deadlines
use `CancellationTokenSource::cancel_after(&scheduler, duration)` and
`clear_deadline()`. They reuse the existing timer-enabled
scheduler, atomically revoke a superseded registration, and publish
cancellation outside the source gate. Scheduler shutdown drops pending
timers; a live source can be rearmed. Compiled immutable owned source locals support construction, Cancel,
CancelAfter, Dispose and Linked(a, b). Authored linked sources register
directly on the existing parent completion signals; they detach on
cancellation or disposal, with no scheduler worker or forwarding task.
Unlike host leases, dropping an authored source leaves uncancelled tokens
pending. Native user callback registration and general select remain
subsequent layers.

## In-memory channels

`Channel<T>::bounded(NonZeroUsize, BoundedChannelFullMode)` and
`Channel<T>::unbounded()` provide shared reader and writer endpoints without a
second executor. The root is clonable; checked language-level
`create_bounded(i32, mode)` rejects nonpositive capacities before
allocation while retaining the existing NonZeroUsize host API. The buffer owns arbitrary native values and moves each item
out once. Wait, DropNewest, DropOldest and DropWrite modes use the same
linearized admission lock; an unsuccessful immediate write returns its original
item (`TryWriteError::Full/Closed`). The discard paths release the lock before
dropping the payload, which may itself use the channel.

Native `writer.write`, `reader.read`, `reader.read_next` and
`reader.wait_to_read` are fused awaitable operations, beginning on their first
poll. They suspend on Tokio Notify using the existing compute scheduler,
without a child task, a forwarding thread or busy polling. Notifications
at empty/nonempty, full/room and close transitions are registered before
observing queue state. Competing waiters retry the condition; FIFO is for
admitted items, not a strict fairness guarantee between suspended producers.
The optional cancellation wrappers use the existing CancellationToken race
and remove the suspended registration when dropped. A pending cancelled
write drops its still-owned item; an accepted write is not rolled back.

`complete` closes admission, rejects blocked sends and wakes all relevant
waiters. Accepted items drain in FIFO order; `read_next` returns None only
once drained, and reader completion settles once through the existing
TaskCompletionSource, created only when completion is first observed.
A concurrent drain before publication is detected by the observer, while
a later drain sees the published authority. No completion allocation is
needed by a channel whose completion is never observed.

The eager `writer.write_task(item)`, `reader.read_task()` and
`reader.wait_to_read_task()` return repeatably observable `Task` handles.
An immediate result avoids a pinned future; blocked operations register
a completion authority under the same queue lock, without starting a
worker or requiring an entered scheduler. An accepted write satisfies the
oldest registered task reader; freeing capacity admits a registered task
writer before another write or close can take the lock. A readiness task
observes admission but never consumes an item. Pending authorities are
allocated only if an operation actually suspends; ordinary fused
operations do not allocate that queue. Result and wakeup publication occurs
outside the queue lock. Dropping an observer (including scheduler
shutdown) does not cancel the underlying registered channel operation.
Closing faults the remaining blocked sends and reads; an abandoned channel
drops its pending authorities. Fused Notify-based waits continue to compete
for the remaining items/capacity, so no strict fairness between the two
forms is promised.

Endpoints are clonable but closing is explicit; dropping one endpoint does
not close the others. If all endpoints disappear before closure,
outstanding standalone completion/operations are abandoned. The explicit
runtime-linked compiler subset supports immutable scalar Channel roots,
creation via the bundled CreateBounded/CreateUnbounded, Reader/Writer,
TryWrite, Complete, immediate awaits and inferred immutable local Task
handles of ReadAsync/WriteAsync/WaitToReadAsync and Completion. These
handles can be awaited repeatedly and inspected through nonblocking Task
status properties. Dynamic full-mode arguments, arbitrary generic payload
lowering, escaping task aliases, select and nullable JVM payload
semantics remain separate work.

## Task combinations

`Task::when_all` collects homogeneous results in input order without cloning
the user's values; `Task::when_all_void` avoids a result vector entirely.
Both fail as soon as the first observed input faults or cancels. Duplicate
inputs occupy duplicate result positions. `Task::when_any` succeeds with
the original first observed terminal task, even if that task failed or was
cancelled. Already-completed inputs are considered in input order. Empty
WhenAll succeeds immediately; empty WhenAny remains pending.

The terminal prefix completes without observer or scheduling allocations.
After the first pending input, each input has a detachable indexed observer
on the existing shared completion. The output owns the coordinator; its
callbacks and output back-reference are weak. Completion detaches losing
observers before publishing the result, without cancelling their producers.
Discarding the combined task and all its observers releases its pending
subscriptions. No worker, timer driver, forwarding thread, or polling loop
is required for externally completed inputs.

The runtime-linked compiler supports the exact bundled non-generic
`Task.WhenAll(a, b, ...)` overload for materialized void Task handles
(including owned void Task parameters and completion-source Task properties).
The checked handle can be inspected or repeatedly awaited. Generic combinations use the scalar and nested handle subset below; array arguments and mixed void/result task inputs are not yet lowered.

For copyable scalar payloads, `Task::when_all_values` shares the same
coordinator but writes the ordered results into one contiguous vector.
No reference-counted handle is retained per element; repeated observation
returns the same shared array. The native runtime-linked compiler supports
the bundled generic `WhenAll` with homogeneous scalar Task inputs,
including explicit typed empty input and ready `FromResult` values.
When all inputs are proven ready it emits a completed dense vector
directly, without allocating individual task handles or a coordinator.
The awaited array is an immutable local view supporting checked indexing
and Length; general mutable/escaping arrays remain unsupported.

The native subset also lowers the bundled scalar and void `WhenAny`.
Awaiting it produces the original terminal task handle, not its payload;
awaiting that selected task later preserves its fault or cancellation.
Task status inspection and repeated awaits do not cancel losing tasks.
Arbitrary generic object payloads, heterogeneous task arrays and general
nested generics are not implied by this slice.

## Asynchronous semaphore

The bundled `System.Threading.Semaphore` supports checked native
runtime-backed lowering of an owned semaphore parameter or an immutable local
created with one/two i32 counts. `WaitAsync()`, `CurrentCount` and
`Release([count])` use the same reference-counted native semaphore state.
Exact immutable local aliases of the bundled Semaphore and CancellationToken clone only the shared handle, keeping the original valid through suspension. Exact immutable locals aliasing a frame-owned bundled CancellationTokenSource (constructor or Linked) borrow that authority through suspension, with one disposal lease and no new allocation. Mutable/rebound or escaping sources remain outside this subset.
The JVM and Rust implementations validate initial/maximum counts and
positive releases without signed overflow or partial state mutation.

An independently materialized `WaitAsync()` eagerly reserves a permit or
registers a FIFO completion authority. A ready permit reuses its completed
unit task; repeated awaits do not consume additional permits, and dropping
an observer does not withdraw the reservation. Direct
`await gate.WaitAsync()` lowers to `gate.acquire().await?`: no intermediate
Task handle or reference-count traffic for ready admission. Both routes use
the same queue for pending work, without a dedicated worker or timer.
Release commits admission under a short lock, then wakes detached waiters
outside it; one-permit release does not allocate a detached batch vector.

The checked `WaitAsync(CancellationToken)` overload uses the same admission
queue on both backends. Pre-cancellation never consumes a permit; a cancelled
pending reservation is removed, and release/cancellation races choose one outcome
under the admission lock. Direct await fuses the cancellable acquisition into
the frame; ready and pre-cancelled native paths allocate nothing. Native
blocking Wait and timeout overloads remain outside this slice. The existing JVM
blocking Wait API is retained. A local Release benchmark (AMD EPYC 9V45, Rust 1.100, pinned CPU
3/4, 18 alternating samples of 262144 ready acquisition/release operations)
measured 56.231/56.052 ns for materialized Task observation and
26.335/26.163 ns for direct fused await, with zero allocations per
warmed operation on both paths. This is primitive-level timing, not whole
application or scheduler throughput.

### Shared task results

`Task::start_shared` is the compiler path for an already-owned
`Arc<T>` result (for example a native asynchronous DI resolution). It
uses the same eager frame poll, pending scheduler and completion state as
`Task::start`, publishing the original owner instead of allocating an
`Arc<Arc<T>>`. Ordinary Task result representation and cancellation are
unchanged.

Local Release microbenchmark of an already-owned ready result (AMD EPYC
9V45, Rust 1.100, pinned CPU 3/4, 18 alternating samples of 262144
calls): nested result 45.444/45.834 ns; shared result 30.944/31.749 ns.
Allocations per ready call decreased from two to one (the eagerly polled
frame remains). This measures result publication, not DI lookup throughput.

Task observer waker cloning, replacement, cancellation and notification do
not invoke executor callbacks under the shared terminal-state lock. A
completion occurring during waker cloning is observed immediately. A
panicking executor notification does not strand healthy observers; the
first panic resumes after all notifications unless the producer is already
unwinding, in which case its original panic takes precedence.

Native detached semaphore and channel batches settle every committed authority
before propagating the first callback panic. This includes channel readiness,
closed producers/consumers and cancelled or rejected values whose destructor
panics. Reentrant callbacks remain outside admission locks; one-permit release
and the non-deferred channel fast path remain unchanged.

Native task combinations also finish a selected terminal outcome when the
destructor of a retired input result panics. Losing subscriptions are
detached, retained input results are released independently, and downstream
observers receive the selected outcome before the first cleanup panic is
propagated; unrelated inputs are not cancelled.

Native `Signal` supports eager manual-reset broadcast and automatic-reset FIFO
admission via the shared task completion state. The flag is binary, repeated
sets do not accumulate; a ready direct await does not allocate a task. Reset
cannot revoke a wait already admitted, and queued observers wake outside the
flag lock. This runtime primitive does not yet imply authored native lowering
or blocking/timed Signal.Wait support.
