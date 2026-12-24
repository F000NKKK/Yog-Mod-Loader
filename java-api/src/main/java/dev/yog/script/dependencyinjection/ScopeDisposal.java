package dev.yog.script.dependencyinjection;

import dev.yog.script.Func1;
import dev.yog.script.collections.generic.List;
import dev.yog.script.threading.tasks.Task;
import java.util.Objects;
import java.util.concurrent.atomic.AtomicInteger;

/** Sequential drain of the validated disposal order without blocking or recursion. */
final class ScopeDisposal {
    private final List<Func1<Task>> callbacks;
    private final Task completion;
    private final AtomicInteger work = new AtomicInteger();
    private int position;
    private Task waiting;
    private RuntimeException failure;

    ScopeDisposal(List<Func1<Task>> callbacks, Task completion) {
        this.callbacks = callbacks;
        this.completion = completion;
    }

    void resume() {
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
                task = Objects.requireNonNull(callback.Invoke());
                if (task == completion) {
                    throw new IllegalStateException("disposer cannot await its own scope disposal");
                }
            } catch (RuntimeException | java.lang.Error error) {
                record(error);
                continue;
            }
            if (!task.IsCompleted()) {
                waiting = task;
                task.onDoneUncaptured(this::resume);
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
