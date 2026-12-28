package dev.yog.script.threading;

import dev.yog.script.IDisposable;
import dev.yog.script.TimeSpan;
import dev.yog.script.YsPanic;
import dev.yog.script.threading.tasks.Task;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.IdentityHashMap;
import java.lang.ref.WeakReference;
import java.util.concurrent.CancellationException;

/**
 * Yog Script's {@code System.Threading.Semaphore} ({@code SemaphoreSlim}):
 * at most so many at once. Waiters, blocking or awaiting, enter in the
 * order they came; a blocking wait on a side's thread pumps it (as
 * {@code Task.Wait} does).
 */
public final class Semaphore {
    private final int max;
    private int count;
    private final ArrayDeque<Task> waiting = new ArrayDeque<>();
    /** Allocated only for cancellable pending reservations; null value means registration is being installed. */
    private IdentityHashMap<Task, IDisposable> cancellations;

    public Semaphore(int initialCount) {
        this(initialCount, Integer.MAX_VALUE);
    }

    public Semaphore(int initialCount, int maxCount) {
        if (initialCount < 0 || maxCount <= 0 || initialCount > maxCount) {
            throw new YsPanic("invalid semaphore counts", "Semaphore");
        }
        this.count = initialCount;
        this.max = maxCount;
    }

    public Task WaitAsync() {
        synchronized (this) {
            if (count > 0 && waiting.isEmpty()) {
                count--;
                return Task.CompletedTask();
            }
            Task t = new Task();
            waiting.addLast(t);
            return t;
        }
    }

    /** Cancellation competes for admission, never revokes a reserved permit. */
    public Task WaitAsync(CancellationToken token) {
        if (!token.CanBeCanceled()) return WaitAsync();
        Task task;
        synchronized (this) {
            if (token.IsCancellationRequested()) {
                Task cancelled = new Task();
                cancelled.fail(new CancellationException("the operation was cancelled"));
                return cancelled;
            }
            if (count > 0 && waiting.isEmpty()) {
                count--;
                return Task.CompletedTask();
            }
            task = new Task();
            waiting.addLast(task);
            if (cancellations == null) cancellations = new IdentityHashMap<>();
            cancellations.put(task, null);
        }
        // A cancellation callback may execute synchronously from Register.
        // Neither the semaphore nor the source gate is held during registration.
        WeakReference<Semaphore> gate = new WeakReference<>(this);
        WeakReference<Task> reservation = new WeakReference<>(task);
        IDisposable registration = token.Register(() -> {
            Semaphore owner = gate.get();
            Task pending = reservation.get();
            if (owner != null && pending != null) owner.cancelWait(pending);
        });
        synchronized (this) {
            if (cancellations != null && cancellations.containsKey(task)) {
                cancellations.put(task, registration);
                return task;
            }
        }
        // A release or cancellation already transferred ownership.
        registration.Dispose();
        return task;
    }

    private void cancelWait(Task task) {
        IDisposable registration;
        synchronized (this) {
            if (!waiting.remove(task)) return;
            registration = removeCancellation(task);
        }
        if (registration != null) registration.Dispose();
        task.fail(new CancellationException("the operation was cancelled"));
    }

    /** Must be called under the admission monitor. */
    private IDisposable removeCancellation(Task task) {
        if (cancellations == null) return null;
        IDisposable registration = cancellations.remove(task);
        if (cancellations.isEmpty()) cancellations = null;
        return registration;
    }

    public void Wait() {
        WaitAsync().Wait();
    }

    /** As {@code Wait()}, at most {@code timeout}: whether it entered (a waiter that ran out leaves the line). */
    public boolean Wait(TimeSpan timeout) {
        Task t = WaitAsync();
        if (t.Wait(timeout)) {
            return true;
        }
        synchronized (this) {
            if (waiting.remove(t)) {
                return false;
            }
        }
        // Let in as it ran out.
        return true;
    }

    public int Release() {
        return Release(1);
    }

    public int Release(int releaseCount) {
        Task first = null;
        ArrayList<Task> batch = null;
        IDisposable firstRegistration = null;
        ArrayList<IDisposable> registrations = null;
        int before;
        synchronized (this) {
            before = count;
            if (releaseCount <= 0 || releaseCount > max - count) {
                throw new YsPanic("invalid semaphore release count", "Semaphore.Release");
            }
            int left = releaseCount;
            if (!waiting.isEmpty()) {
                first = waiting.pollFirst();
                firstRegistration = removeCancellation(first);
                left--;
                while (left > 0 && !waiting.isEmpty()) {
                    if (batch == null) {
                        batch = new ArrayList<>();
                        batch.add(first);
                    }
                    Task next = waiting.pollFirst();
                    batch.add(next);
                    IDisposable registration = removeCancellation(next);
                    if (registration != null) {
                        if (registrations == null) registrations = new ArrayList<>();
                        registrations.add(registration);
                    }
                    left--;
                }
            }
            count += left;
        }
        if (firstRegistration != null) firstRegistration.Dispose();
        if (registrations != null) registrations.forEach(IDisposable::Dispose);
        // Admission already detached these reservations. An observer failure
        // must not suppress completion of another admitted waiter.
        // Keep the single-permit path allocation-free.
        if (batch != null) Task.publishObservers(batch, Task::finish);
        else if (first != null) first.finish();
        return before;
    }

    public synchronized int CurrentCount() {
        return count;
    }
}
