package dev.yog.script.dependencyinjection;

import dev.yog.script.Func1;
import dev.yog.script.collections.generic.List;
import dev.yog.script.YsPanic;
import dev.yog.script.threading.tasks.ActivationDependency;
import dev.yog.script.threading.tasks.AsyncDisposal;
import dev.yog.script.threading.tasks.Task;
import dev.yog.script.threading.tasks.Task1;
import java.util.Objects;
import java.util.WeakHashMap;

/** Exclusive lifetime transition; factories and callbacks run outside the gate. */
public final class ScopeLifetime {
    private long active;
    private volatile Task closing;
    private final ScopeLifetime parent;
    // Weak keys do not keep an abandoned, idle scope alive. The pending
    // activation and disposal continuations retain their own lifetime gate.
    private WeakHashMap<ScopeLifetime, Boolean> children;

    public ScopeLifetime() {
        this(null);
    }

    private ScopeLifetime(ScopeLifetime parent) {
        this.parent = parent;
    }

    public synchronized ScopeLifetime Child() {
        if (closing != null) {
            throw new YsPanic("container is disposed", "");
        }
        ScopeLifetime child = new ScopeLifetime(this);
        if (children == null) {
            children = new WeakHashMap<>();
        }
        children.put(child, Boolean.TRUE);
        return child;
    }

    private synchronized void forget(ScopeLifetime child) {
        children.remove(child);
    }

    private boolean drained() {
        Task terminal = closing;
        return terminal != null && terminal.IsCompleted();
    }

    /** Called under the parent's own gate; never acquire a child monitor. */
    private boolean hasLiveChildren() {
        if (children == null) {
            return false;
        }
        children.keySet().removeIf(ScopeLifetime::drained);
        return !children.isEmpty();
    }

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
        // A later initializer may wait on an already-started resolution.
        // Forward its real dependency and pending wait guard before exposing
        // the result, regardless of the initiating execution context.
        ActivationDependency.forwardNew(observed, task);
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
            if (hasLiveChildren()) {
                Task rejected = new Task();
                rejected.tryFail(new YsPanic("container has live scopes; dispose scopes before container", ""));
                return rejected;
            }
            completion = AsyncDisposal.Guard(new Task());
            closing = completion;
        }
        // This continuation holds the child gate until its disposal has
        // actually finished (including a failing asynchronous disposer).
        // Parent close also sees the terminal state if it races this callback.
        if (parent != null) {
            completion.onDoneUncaptured(() -> parent.forget(this));
        }
        try {
            // Synchronous reentrant Dispose waits only for a different lifetime.
            new AsyncDisposal(callbacks.Invoke(), completion).StartOnCaller();
        } catch (RuntimeException | java.lang.Error failure) {
            completion.tryFail(failure);
        }
        return completion;
    }
}
