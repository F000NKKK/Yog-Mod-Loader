package dev.yog.script.dependencyinjection;

import dev.yog.script.Func1;
import dev.yog.script.collections.generic.List;
import dev.yog.script.YsPanic;
import dev.yog.script.threading.tasks.Task;
import dev.yog.script.threading.tasks.Task1;
import java.util.Objects;

/** Exclusive lifetime transition; factories and callbacks run outside the gate. */
public final class ScopeLifetime {
    private long active;
    private Task closing;

    private synchronized void enter() {
        if (closing != null) {
            throw new YsPanic("scope is disposed", "");
        }
        active++;
    }

    private synchronized void leave() {
        active--;
    }

    public <T> T Run(Func1<T> activate) {
        enter();
        try {
            return activate.Invoke();
        } finally {
            leave();
        }
    }

    public <T> Task1<T> RunAsync(Func1<Task1<T>> activate) {
        try {
            enter();
        } catch (RuntimeException failure) {
            Task1<T> rejected = new Task1<>();
            rejected.tryFail(failure);
            return rejected;
        }
        final Task1<T> task;
        try {
            task = Objects.requireNonNull(activate.Invoke());
        } catch (RuntimeException | java.lang.Error failure) {
            leave();
            Task1<T> rejected = new Task1<>();
            rejected.tryFail(failure);
            return rejected;
        }
        if (task.IsCompleted()) {
            leave();
            return task;
        }
        Task1<T> observed = new Task1<>();
        task.onDoneUncaptured(() -> {
            leave();
            Throwable failure = task.failureOf();
            if (failure == null) {
                observed.tryFinish(task.Result());
            } else {
                observed.tryFail(failure);
            }
        });
        return observed;
    }

    public Task CloseAsync(Func1<List<Func1<Task>>> callbacks) {
        final Task completion;
        synchronized (this) {
            if (closing != null) {
                return closing;
            }
            if (active != 0) {
                Task rejected = new Task();
                rejected.tryFail(new YsPanic("scope has active resolutions; retry disposal after completion", ""));
                return rejected;
            }
            completion = new Task();
            closing = completion;
        }
        try {
            new ScopeDisposal(callbacks.Invoke(), completion).resume();
        } catch (RuntimeException | java.lang.Error failure) {
            completion.tryFail(failure);
        }
        return completion;
    }
}
