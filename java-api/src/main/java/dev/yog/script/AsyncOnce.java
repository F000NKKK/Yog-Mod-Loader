package dev.yog.script;

import dev.yog.script.threading.AsyncLocal;
import dev.yog.script.threading.ExecutionContext;
import dev.yog.script.threading.tasks.Task1;
import dev.yog.script.threading.tasks.ActivationDependency;
import java.util.Objects;

/**
 * An asynchronous counterpart to {@link Once}: one successful activation.
 * The reservation is made under a short lock; invoking the factory and
 * notifying observers are both outside that lock.
 */
public final class AsyncOnce<T> extends TypedObject {
    private static final AsyncLocal<Activation> INITIALIZING = new AsyncLocal<>();
    private volatile Task1<T> slot;

    private record Activation(Task1<?> reservation, Activation parent) {}

    public T Get() {
        Task1<T> current = slot;
        return current != null && current.IsCompletedSuccessfully() ? current.Result() : null;
    }

    public Task1<T> GetOrInitAsync(Func1<Task1<T>> make) {
        Task1<T> current = slot;
        if (current != null) {
            return observe(current);
        }
        synchronized (this) {
            current = slot;
            if (current != null) {
                return observe(current);
            }
            current = new Task1<>();
            slot = current;
        }
        start(current, make);
        return current;
    }

    /** Ordinary callers share the reservation; a factory cannot await itself. */
    private Task1<T> observe(Task1<T> current) {
        if (current.IsCompleted() || !isInitializing(current)) {
            return current;
        }
        Task1<T> rejected = new Task1<>();
        rejected.tryFail(recursion());
        return rejected;
    }

    private static boolean isInitializing(Task1<?> reservation) {
        for (Activation activation = INITIALIZING.Value(); activation != null; activation = activation.parent()) {
            if (activation.reservation() == reservation) {
                return true;
            }
        }
        return false;
    }

    /** Runtime-only: pending async machines in the activation flow track
     * their actual wait, rather than treating every lookup as a dependency. */
    public static boolean hasActiveInitialization() {
        for (Activation activation = INITIALIZING.Value(); activation != null; activation = activation.parent()) {
            if (!activation.reservation().IsCompleted()) {
                return true;
            }
        }
        return false;
    }

    private static IllegalStateException recursion() {
        return new IllegalStateException("recursive AsyncOnce initialization");
    }

    private void start(Task1<T> reservation, Func1<Task1<T>> make) {
        final Task1<T> activation;
        var outer = ExecutionContext.capture();
        INITIALIZING.set_Value(new Activation(reservation, INITIALIZING.Value()));
        try {
            activation = Objects.requireNonNull(make.Invoke(), "async factory returned null");
        } catch (RuntimeException | java.lang.Error failure) {
            fail(reservation, failure);
            return;
        } finally {
            ExecutionContext.restore(outer);
        }
        if (activation == reservation) {
            fail(reservation, recursion());
            return;
        }
        try {
            ActivationDependency.link(reservation, activation);
        } catch (IllegalStateException cycle) {
            fail(reservation, cycle);
            return;
        }
        activation.onDoneUncaptured(() -> settle(reservation, activation));
    }

    private void settle(Task1<T> reservation, Task1<T> activation) {
        Throwable failure = activation.failureOf();
        if (failure != null) {
            fail(reservation, failure);
        } else {
            reservation.tryFinish(activation.Result());
        }
    }

    private void fail(Task1<T> reservation, Throwable failure) {
        synchronized (this) {
            if (slot == reservation) {
                slot = null;
            }
        }
        reservation.tryFail(failure);
    }
}
