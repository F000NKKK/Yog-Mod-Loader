package dev.yog.script.threading.tasks;

import dev.yog.script.Func1;
import dev.yog.script.collections.generic.List;
import java.util.ArrayDeque;
import java.util.Objects;
import java.util.concurrent.atomic.AtomicInteger;

/** Sequential drain of the validated disposal order without blocking or recursion. */
public final class AsyncDisposal {
    private static final ThreadLocal<ArrayDeque<Task>> ACTIVE = new ThreadLocal<>();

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

    /** A synchronous callback may close its own owner again without waiting on itself. */
    public static void WaitFor(Task completion) {
        ArrayDeque<Task> active = ACTIVE.get();
        if (completion.IsCompleted() || active == null || !active.contains(completion)) {
            completion.Wait();
        }
    }

    private Task invoke(Func1<Task> callback) {
        if (!trackReentrancy) {
            return Objects.requireNonNull(callback.Invoke());
        }
        ArrayDeque<Task> active = ACTIVE.get();
        if (active == null) {
            active = new ArrayDeque<>();
            ACTIVE.set(active);
        }
        active.addLast(completion);
        try {
            return Objects.requireNonNull(callback.Invoke());
        } finally {
            active.removeLast();
            if (active.isEmpty()) {
                ACTIVE.remove();
            }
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
            record(waiting.failureOf());
            waiting = null;
        }
        while (position < callbacks.Count()) {
            final Task task;
            try {
                Func1<Task> callback = callbacks.get_Item(position);
                callbacks.set_Item(position++, null);
                task = invoke(callback);
                if (task == completion) {
                    throw new IllegalStateException("disposer cannot await its own disposal");
                }
            } catch (RuntimeException | java.lang.Error error) {
                record(error);
                continue;
            }
            if (!task.IsCompleted()) {
                waiting = task;
                task.onDoneUncaptured(this::wake);
                return;
            }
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
