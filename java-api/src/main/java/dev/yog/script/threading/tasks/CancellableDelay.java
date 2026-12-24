package dev.yog.script.threading.tasks;

import dev.yog.script.IDisposable;
import dev.yog.script.threading.CancellationToken;
import dev.yog.script.threading.ThreadPool;
import java.util.Objects;

/** A real-time delay with one terminal winner and no retained token after expiry. */
final class CancellableDelay {
    private CancellableDelay() {}

    static Task start(long nanos, CancellationToken token) {
        Objects.requireNonNull(token);
        Scheduler side = Scheduler.current();
        if (!token.CanBeCanceled()) {
            return Delayed.nanos(side, nanos);
        }
        Task delay = new Task();
        IDisposable registration = token.Register(delay::tryCancel);
        if (delay.IsCompleted()) {
            registration.Dispose();
            return delay;
        }
        final IDisposable timer;
        try {
            timer = schedule(side, nanos, delay);
        } catch (RuntimeException | java.lang.Error failure) {
            registration.Dispose();
            throw failure;
        }
        // May already be settled (including synchronously during Register).
        // OnDone executes cleanup immediately in that case, before returning.
        delay.onDoneUncaptured(() -> {
            timer.Dispose();
            registration.Dispose();
        });
        return delay;
    }

    private static IDisposable schedule(Scheduler side, long nanos, Task delay) {
        if (side != null) {
            return side.scheduleNanos(nanos, delay);
        }
        var timer = ThreadPool.schedule(nanos, delay::finish);
        return () -> timer.cancel(false);
    }
}
