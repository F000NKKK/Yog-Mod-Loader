package dev.yog.script.threading.tasks;

import dev.yog.script.Func1;
import dev.yog.script.collections.generic.List;
import dev.yog.script.threading.AsyncLocal;
import dev.yog.script.threading.ExecutionContext;
import java.util.Objects;
import java.util.concurrent.atomic.AtomicInteger;

/** Sequential drain of the validated disposal order without blocking or recursion. */
public final class AsyncDisposal {
    private static final AsyncLocal<Invocation> ACTIVE = new AsyncLocal<>();

    private final List<Func1<Task>> callbacks;
    private final Task completion;
    private final AtomicInteger work = new AtomicInteger();
    private int position;
    private Task waiting;
    private RuntimeException failure;
    private TaskScheduler scheduler;
    private boolean trackReentrancy;

    public AsyncDisposal(List<Func1<Task>> callbacks, Task completion) {
        this.callbacks = callbacks;
        this.completion = completion;
    }

    /** Drain on the current thread until a callback suspends. */
    public void Start() {
        resume();
    }

    /** Inline compatibility path for an owner allowing reentrant synchronous closure. */
    public void StartOnCaller() {
        trackReentrancy = true;
        resume();
    }

    /** Dispatch both the initial drain and subsequent wakeups off the caller. */
    public void StartOnPool() {
        scheduler = TaskScheduler.Default();
        trackReentrancy = true;
        wake();
    }

    /** Protect a terminal before the owner publishes it. A synchronous
     * reentrant Dispose still uses WaitFor, but awaiting the terminal from
     * its own asynchronous callback is a dependency cycle. */
    public static Task Guard(Task completion) {
        return completion.guardPendingWait(() -> {
            if (isActive(completion)) {
                throw new IllegalStateException("disposer cannot await its own disposal");
            }
        });
    }

    /** A disposer may close its own owner again, even after an await. */
    public static void WaitFor(Task completion) {
        if (completion.IsCompleted() || !isActive(completion)) {
            completion.Wait();
        }
    }

    private static boolean isActive(Task completion) {
        Task target = completion.observationTarget();
        for (Invocation active = ACTIVE.Value(); active != null; active = active.parent) {
            if (active.owner.observationTarget() == target && active.isPending()) {
                return true;
            }
        }
        return false;
    }

    private Task invoke(Func1<Task> callback) {
        if (!trackReentrancy) {
            return Objects.requireNonNull(callback.Invoke());
        }
        var outer = ExecutionContext.capture();
        var invocation = new Invocation(completion, ACTIVE.Value());
        ACTIVE.set_Value(invocation);
        try {
            Task task = Objects.requireNonNull(callback.Invoke());
            invocation.returned = dependsOnCompletion(task) ? Task.CompletedTask() : task;
            return task;
        } finally {
            if (invocation.returned == null) {
                invocation.returned = Task.CompletedTask();
            }
            ExecutionContext.restore(outer);
        }
    }

    private boolean dependsOnCompletion(Task task) {
        if (dependsOn(task, completion)) {
            return true;
        }
        // A nested drain may be the task awaited by an enclosing disposal.
        // Returning that ancestor's terminal (or its guarded continuation)
        // would create the same dependency cycle as returning our own.
        for (Invocation active = ACTIVE.Value(); active != null; active = active.parent) {
            if (active.isPending() && dependsOn(task, active.owner)) {
                return true;
            }
        }
        return false;
    }

    private static boolean dependsOn(Task task, Task owner) {
        return task.observationTarget() == owner.observationTarget()
                || task.sharesPendingWaitGuard(owner);
    }

    private static final class Invocation {
        private final Task owner;
        private final Invocation parent;
        // Pending until the callback returns its task or throws.
        private volatile Task returned;

        Invocation(Task owner, Invocation parent) {
            this.owner = owner;
            this.parent = parent;
        }

        boolean isPending() {
            Task task = returned;
            return task == null || !task.IsCompleted();
        }
    }

    private void wake() {
        if (scheduler == null) {
            resume();
            return;
        }
        try {
            scheduler.run(this::resume);
        } catch (RuntimeException | java.lang.Error error) {
            completion.tryFail(error);
        }
    }

    private void resume() {
        // Registration may invoke the continuation inline if the task just
        // completed. Serialize the drain without recursively growing frames.
        if (work.getAndIncrement() != 0) {
            return;
        }
        int missed = 1;
        do {
            drain();
            missed = work.addAndGet(-missed);
        } while (missed != 0);
    }

    private void drain() {
        if (waiting != null) {
            if (!waiting.IsCompleted()) {
                return;
            }
            ActivationDependency.clear(completion);
            record(waiting.failureOf());
            waiting = null;
        }
        while (position < callbacks.Count()) {
            final Task task;
            try {
                Func1<Task> callback = callbacks.get_Item(position);
                callbacks.set_Item(position++, null);
                task = invoke(callback);
                if (dependsOnCompletion(task)) {
                    throw new IllegalStateException("disposer cannot await its own disposal");
                }
                // A fail-fast join may acquire its sole necessary dependency
                // only after another input succeeds. Publish our actual wait
                // before installing the observer so that promotion sees us.
                ActivationDependency.link(completion, task);
            } catch (RuntimeException | java.lang.Error error) {
                record(error);
                continue;
            }
            if (!task.IsCompleted()) {
                waiting = task;
                task.onDoneUncaptured(this::wake);
                return;
            }
            ActivationDependency.clear(completion);
            record(task.failureOf());
        }
        if (failure == null) {
            completion.tryFinish();
        } else {
            completion.tryFail(failure);
        }
    }

    private void record(Throwable error) {
        if (error == null) {
            return;
        }
        if (failure == null) {
            failure = new RuntimeException("lifetime disposal failed");
        }
        failure.addSuppressed(error);
    }
}
