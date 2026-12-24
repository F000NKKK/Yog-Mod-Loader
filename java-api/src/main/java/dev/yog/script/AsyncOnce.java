package dev.yog.script;

import dev.yog.script.threading.tasks.Task1;
import java.util.Objects;

/**
 * An asynchronous counterpart to {@link Once}: one successful activation.
 * The reservation is made under a short lock; invoking the factory and
 * notifying observers are both outside that lock.
 */
public final class AsyncOnce<T> extends TypedObject {
    private volatile Task1<T> slot;

    public T Get() {
        Task1<T> current = slot;
        return current != null && current.IsCompletedSuccessfully() ? current.Result() : null;
    }

    public Task1<T> GetOrInitAsync(Func1<Task1<T>> make) {
        Task1<T> current = slot;
        if (current != null) {
            return current;
        }
        synchronized (this) {
            current = slot;
            if (current != null) {
                return current;
            }
            current = new Task1<>();
            slot = current;
        }
        start(current, make);
        return current;
    }

    private void start(Task1<T> reservation, Func1<Task1<T>> make) {
        final Task1<T> activation;
        try {
            activation = Objects.requireNonNull(make.Invoke(), "async factory returned null");
        } catch (RuntimeException | java.lang.Error failure) {
            fail(reservation, failure);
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
