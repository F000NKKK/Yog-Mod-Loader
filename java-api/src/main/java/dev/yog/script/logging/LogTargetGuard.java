package dev.yog.script.logging;

import dev.yog.script.Func1;
import dev.yog.script.threading.AsyncLocal;
import dev.yog.script.threading.ExecutionContext;
import dev.yog.script.threading.tasks.Task;

import java.util.Objects;

/** Identifies an in-flight target even when it resumes on another thread. */
public final class LogTargetGuard {
    private final AsyncLocal<Invocation> active = new AsyncLocal<>();
    private final Runnable waitCheck = this::Check;

    /** Mark the public terminal task, not its producer or unrelated waiters. */
    public Task Guard(Task task) {
        return task.guardPendingWait(waitCheck);
    }

    public void Check() {
        Invocation invocation = active.Value();
        if (invocation != null && invocation.isPending()) {
            throw new IllegalStateException("a target cannot wait on its own queued logger");
        }
    }

    /** The returned task tracks the target itself; no extra waiter or
     * per-entry completion callback is necessary to retire the marker. */
    public Task Invoke(Func1<Task> callback) {
        Invocation invocation = new Invocation();
        var outer = ExecutionContext.capture();
        active.set_Value(invocation);
        try {
            Task task = Objects.requireNonNull(callback.Invoke());
            invocation.completion = task;
            return task;
        } finally {
            if (invocation.completion == null) {
                invocation.completion = Task.CompletedTask();
            }
            ExecutionContext.restore(outer);
        }
    }

    private static final class Invocation {
        // Until the target returns its task, synchronous reentry is active.
        private volatile Task completion;

        boolean isPending() {
            Task task = completion;
            return task == null || !task.IsCompleted();
        }
    }
}
