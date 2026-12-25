package dev.yog.script.threading;

import dev.yog.script.TimeSpan;
import dev.yog.script.YsPanic;
import dev.yog.script.threading.tasks.Task;
import java.util.ArrayDeque;
import java.util.ArrayList;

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
        ArrayList<Task> rest = null;
        int before;
        synchronized (this) {
            before = count;
            if (releaseCount <= 0 || releaseCount > max - count) {
                throw new YsPanic("invalid semaphore release count", "Semaphore.Release");
            }
            int left = releaseCount;
            if (!waiting.isEmpty()) {
                first = waiting.pollFirst();
                left--;
                while (left > 0 && !waiting.isEmpty()) {
                    if (rest == null) rest = new ArrayList<>();
                    rest.add(waiting.pollFirst());
                    left--;
                }
            }
            count += left;
        }
        if (first != null) first.finish();
        if (rest != null) rest.forEach(Task::finish);
        return before;
    }

    public synchronized int CurrentCount() {
        return count;
    }
}
