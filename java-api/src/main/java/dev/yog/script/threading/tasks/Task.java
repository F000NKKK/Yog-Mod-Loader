package dev.yog.script.threading.tasks;

import dev.yog.script.Action1;
import dev.yog.script.YsPanic;
import dev.yog.script.threading.SynchronizationContext;
import java.util.AbstractList;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.function.Consumer;
import java.util.concurrent.TimeUnit;

/**
 * Yog Script's {@code System.Threading.Tasks.Task}: work that finishes
 * later, awaited without stopping the game. Safe across threads: what
 * waits for it goes on on the thread it waited on — a side's, at its
 * next tick, when another thread finishes it ({@code Task.Run}'s pool);
 * where it's finished, on any other thread.
 */
public class Task {
    /** What a task is: still going, done, failed. */
    private static final int RUNNING = 0;
    static final int DONE = 1;
    private static final int FAILED = 2;
    private static final int CANCELLED = 3;
    private static final Task COMPLETED = done();
    private static final double NANOS_PER_SECOND = 1e9;
    /** How often a thread blocked on a task runs what's posted to it. */
    private static final long PUMP_NANOS = TimeUnit.MILLISECONDS.toNanos(1);

    private volatile int state = RUNNING;
    private volatile Throwable failure;
    // Only actual pending activation waits use this edge. The graph gate
    // is independent of task publication; ordinary tasks leave it null.
    volatile Task activationWait;

    final boolean activationSettled() {
        return state != RUNNING;
    }

    Task activationTarget() {
        return this;
    }

    /** The task that owns the actual state, monitor and observer list. */
    final Task observationTarget() {
        Task target = this;
        Task next;
        while ((next = target.activationTarget()) != target) {
            target = next;
        }
        return target;
    }

    /** Runtime-only: attach a contextual check before exposing a terminal
     * handle. The check throws IllegalStateException for a forbidden wait.
     * Never invoke a contextual check under the publication monitor. */
    public final Task guardPendingWait(Runnable guard) {
        java.util.Objects.requireNonNull(guard);
        Task target = observationTarget();
        if (target.IsCompleted()) {
            return this;
        }
        synchronized (target) {
            if (!target.IsCompleted()) {
                if (target.waiting instanceof GuardedObservers guarded) {
                    if (guarded.guard != guard) {
                        throw new IllegalStateException("task already has a pending wait guard");
                    }
                } else {
                    target.waiting = new GuardedObservers(target.waiting, guard);
                }
            }
        }
        return this;
    }

    /** A single-predecessor task cannot settle before its guarded owner. */
    final boolean sharesPendingWaitGuard(Task other) {
        Task target = observationTarget();
        Task source = other.observationTarget();
        return !target.IsCompleted()
                && target.waiting instanceof GuardedObservers dependent
                && source.waiting instanceof GuardedObservers owner
                && dependent.guard == owner.guard;
    }

    /** The result is fresh and the predecessor is the actual observation
     * target, so no observer can have seen this result yet. */
    final void inheritWaitGuard(Task predecessor) {
        if (predecessor.waiting instanceof GuardedObservers guarded) {
            waiting = new GuardedObservers(waiting, guarded.guard);
        }
    }

    /** The waiting context, not the context in which the handle was obtained,
     * decides whether it may actually wait. Completed values remain readable. */
    final void checkWaitAllowed() {
        Task target = observationTarget();
        if (target.waiting instanceof GuardedObservers guarded && !target.IsCompleted()) {
            try {
                guarded.guard.run();
            } catch (IllegalStateException failure) {
                if (!target.IsCompleted()) {
                    throw failure;
                }
            }
        }
    }
    /** Updates are guarded by {@code this}. The list reference is visible to
     * an observing context without taking the publication monitor. Ordinary
     * tasks retain the ordinary list and object layout; only guarded handles
     * decorate their existing list, with no copied observers. */
    private volatile List<Runnable> waiting = new ArrayList<>();

    private static final class GuardedObservers extends AbstractList<Runnable> {
        private final List<Runnable> observers;
        private final Runnable guard;

        GuardedObservers(List<Runnable> observers, Runnable guard) {
            this.observers = observers;
            this.guard = guard;
        }

        @Override public Runnable get(int index) { return observers.get(index); }
        @Override public int size() { return observers.size(); }
        @Override public boolean add(Runnable observer) { return observers.add(observer); }
        @Override public boolean remove(Object observer) { return observers.remove(observer); }
        @Override public Iterator<Runnable> iterator() { return observers.iterator(); }
    }

    public boolean IsCompleted() {
        return state != RUNNING;
    }

    public boolean IsCompletedSuccessfully() {
        return state == DONE;
    }

    public boolean IsFaulted() {
        return state == FAILED;
    }

    /** Cancelled is terminal, but is neither successful nor faulted. */
    public boolean IsCanceled() {
        return state == CANCELLED;
    }

    public static Task CompletedTask() {
        return COMPLETED;
    }

    /** Done once {@code seconds} of real time have passed: at a tick of a side's thread, else by the pool's timer. */
    public static Task Delay(double seconds) {
        return Delayed.nanos(Scheduler.current(), Math.round(seconds * NANOS_PER_SECOND));
    }

    public static Task Delay(dev.yog.script.TimeSpan delay) {
        return Delay(delay.TotalSeconds());
    }

    /** A cancellation-aware real-time delay; the side's tick still drives expiry. */
    public static Task Delay(double seconds, dev.yog.script.threading.CancellationToken token) {
        double nanos = seconds * NANOS_PER_SECOND;
        if (!Double.isFinite(nanos) || nanos < 0 || nanos >= (double) Long.MAX_VALUE) {
            throw new IllegalArgumentException("invalid cancellable delay");
        }
        return CancellableDelay.start(Math.round(nanos), token);
    }

    public static Task Delay(dev.yog.script.TimeSpan delay, dev.yog.script.threading.CancellationToken token) {
        long nanos = Math.multiplyExact(delay.Ticks, dev.yog.script.TimeSpan.NanosecondsPerTick);
        if (nanos < 0) {
            throw new IllegalArgumentException("invalid cancellable delay");
        }
        return CancellableDelay.start(nanos, token);
    }

    /** Done at the next turn of its side (on another thread: by the pool, at once). */
    public static Task Yield() {
        Task t = new Task();
        Scheduler here = Scheduler.current();
        if (here != null) {
            here.afterTicks(1, t::finish);
        } else {
            dev.yog.script.threading.ThreadPool.later(0, t::finish);
        }
        return t;
    }

    private static final TaskFactory FACTORY = new TaskFactory();

    /** The factory of tasks on the pool ({@code Task.Factory}). */
    public static TaskFactory Factory() {
        return FACTORY;
    }

    /** {@code work} run on the pool: its task, awaited back in the awaiting context. */
    public static <TResult> Task1<TResult> Run(dev.yog.script.Func1<TResult> work) {
        return FACTORY.StartNew(work);
    }

    /** {@code work} run on the pool: its task. */
    public static Task Run(dev.yog.script.Action work) {
        return FACTORY.StartNew(work);
    }

    public static <TResult> Task1<TResult> FromResult(TResult result) {
        Task1<TResult> t = new Task1<>();
        t.finish(result);
        return t;
    }

    /** Done when every one of {@code tasks} is (they may finish on any thread); failed as the first that fails. */
    public static Task WhenAll(Task[] tasks) {
        return TaskJoin.start(tasks);
    }

    /** {@code WhenAll<TResult>}: their results in an array of {@code item}s, in order. */
    public static <T> Task1<Object> WhenAll(Class<?> item, Task1<T>[] tasks) {
        // The observed tasks and their result slots must refer to the same
        // inputs even when the caller reuses the array before completion.
        Task1<T>[] snapshot = tasks.clone();
        Task1<Object> all = new Task1<>();
        Task joined = WhenAll((Task[]) snapshot);
        ActivationDependency.forwardNew(all, joined);
        joined.onDoneUncaptured(() -> {
            Throwable failed = joined.failureOf();
            if (failed != null) {
                all.fail(failed);
                return;
            }
            final Object results;
            try {
                results = java.lang.reflect.Array.newInstance(item, snapshot.length);
                for (int i = 0; i < snapshot.length; i++) {
                    java.lang.reflect.Array.set(results, i, snapshot[i].Result());
                }
            } catch (RuntimeException | java.lang.Error failure) {
                all.fail(failure);
                return;
            }
            // Publishing observers is not part of result materialization.
            all.finish(results);
        });
        return all;
    }

    /** {@code WhenAny<TResult>}: the first of {@code tasks} done. */
    public static <T> Task1<Task1<T>> WhenAny(Task1<T>[] tasks) {
        return TaskRace.start(tasks);
    }

    /** Why it faulted or was cancelled ({@code null} otherwise). */
    public Throwable failureOf() {
        return failure;
    }

    public static Task1<Task> WhenAny(Task[] tasks) {
        return TaskRace.start(tasks);
    }

    public Task ContinueWith(Action1<Task> continuation) {
        Task next = new Task();
        ActivationDependency.forwardNew(next, this);
        onDone(() -> {
            try {
                continuation.Invoke(this);
            } catch (RuntimeException | java.lang.Error e) {
                next.fail(e);
                return;
            }
            next.finish();
        });
        return next;
    }

    /**
     * {@code then} run once it's done: now, when it is; else in the
     * synchronization context of the thread asking ({@code await}'s), posted
     * there when another thread finishes it; with none, where it's finished.
     */
    public void onDone(Runnable given) {
        Runnable then = dev.yog.script.threading.ExecutionContext.flowing(given);
        SynchronizationContext home = SynchronizationContext.Current();
        Runnable resume = home == null ? then : () -> {
            if (home.IsCurrent()) {
                then.run();
            } else {
                home.Post(then::run);
            }
        };
        onDoneUncaptured(resume, then);
    }

    /** {@code then} run once it's done, where it's finished: no context taken ({@code ConfigureAwait(false)}). */
    public void onDoneUncaptured(Runnable given) {
        Runnable then = dev.yog.script.threading.ExecutionContext.flowing(given);
        onDoneUncaptured(then, then);
    }

    /** {@code later} kept for when it's done, or {@code now} run when it is. */
    private void onDoneUncaptured(Runnable later, Runnable now) {
        if (!tryAddObserver(later)) {
            now.run();
        }
    }

    /** Install a runtime observer only while this task is pending. */
    final boolean tryAddObserver(Runnable observer) {
        Task target = observationTarget();
        synchronized (target) {
            if (target.IsCompleted()) {
                return false;
            }
            target.waiting.add(observer);
            return true;
        }
    }

    /** Remove a pending runtime observer without running it. */
    final void removeObserver(Runnable observer) {
        Task target = observationTarget();
        synchronized (target) {
            if (!target.IsCompleted()) {
                target.waiting.remove(observer);
            }
        }
    }

    /** What {@code await} uses: {@code GetResult()} waits as {@link #Wait()} does. */
    public TaskAwaiter GetAwaiter() {
        return new TaskAwaiter(this);
    }

    /** Waits for every one of {@code tasks}, blocking (as {@link #Wait()}). */
    public static void WaitAll(Task[] tasks) {
        WhenAll(tasks).Wait();
    }

    /** Waits for one of {@code tasks}, blocking: its index. */
    public static int WaitAny(Task[] tasks) {
        // Waiting may outlive the caller's use of its input array. Resolve
        // the winning identity against the same snapshot used for the race.
        Task[] snapshot = tasks.clone();
        Task done = WhenAny(snapshot).Result();
        for (int i = 0; i < snapshot.length; i++) {
            if (snapshot[i] == done) {
                return i;
            }
        }
        return -1;
    }

    /** As it is, or (`false`) awaited without its context: going on where it's finished. */
    public Task ConfigureAwait(boolean continueOnCapturedContext) {
        return continueOnCapturedContext ? this : new Uncaptured<Object>(this);
    }

    /**
     * Waits for it, its failure thrown. On a side's thread, what's posted to
     * it meanwhile runs (an awaiting continuation of its own): the thread
     * doesn't wait for itself.
     */
    public void Wait() {
        waitDone();
        check();
    }

    /** Waits at most {@code timeout}: whether it's done (its failure thrown when it failed). */
    public boolean Wait(dev.yog.script.TimeSpan timeout) {
        waitFor(Math.round(timeout.TotalSeconds() * NANOS_PER_SECOND), false);
        if (!IsCompleted()) {
            return false;
        }
        check();
        return true;
    }

    /** Blocks until it's done, pumping its side's posted work. */
    void waitDone() {
        waitFor(0, true);
    }

    private void waitFor(long budget, boolean indefinite) {
        Task target = observationTarget();
        if (target != this) {
            target.waitFor(budget, indefinite);
            return;
        }
        if (IsCompleted() || !indefinite && budget <= 0) {
            return;
        }
        checkWaitAllowed();
        long started = System.nanoTime();
        Scheduler side = Scheduler.current();
        try {
            if (side == null) {
                waitOnMonitor(started, budget, indefinite);
            } else {
                waitOnSide(side, started, budget, indefinite);
            }
        } catch (InterruptedException interrupted) {
            java.lang.Thread.currentThread().interrupt();
        }
    }

    // Completion notifies this monitor before running any user callbacks.
    // No continuation, captured context or latch survives a timeout or interrupt.
    private synchronized void waitOnMonitor(long started, long budget, boolean indefinite)
            throws InterruptedException {
        while (!IsCompleted()) {
            if (indefinite) {
                wait();
            } else {
                long remaining = budget - (System.nanoTime() - started);
                if (remaining <= 0) {
                    return;
                }
                TimeUnit.NANOSECONDS.timedWait(this, remaining);
            }
        }
    }

    // A driven game thread must still pump its posted continuations. Never
    // invoke that work while holding the task's publication monitor.
    private void waitOnSide(Scheduler side, long started, long budget, boolean indefinite)
            throws InterruptedException {
        while (!IsCompleted()) {
            if (!indefinite && budget - (System.nanoTime() - started) <= 0) {
                return;
            }
            side.runPosted();
            synchronized (this) {
                if (IsCompleted()) {
                    return;
                }
                long slice = indefinite ? PUMP_NANOS
                        : Math.min(PUMP_NANOS, budget - (System.nanoTime() - started));
                if (slice <= 0) {
                    return;
                }
                TimeUnit.NANOSECONDS.timedWait(this, slice);
            }
        }
    }

    /** Its failure thrown again, as awaiting a failed task does. */
    public void check() {
        if (failure instanceof RuntimeException e) {
            throw e;
        }
        if (failure instanceof Error e) {
            throw e;
        }
        if (failure != null) {
            throw new YsPanic(failure.toString(), "");
        }
    }

    /** It done; what waits for it goes on. */
    public void finish() {
        settle(DONE, null);
    }

    /** It failed with {@code why}; what waits for it goes on, to fail. */
    public void fail(Throwable why) {
        settle(failureState(why), why);
    }

    private void settle(int to, Throwable why) {
        settle(to, why, null);
    }

    /**
     * It settled as {@code to} (with {@code why}), {@code store} keeping its
     * result first under the same lock — the first to settle it wins, its
     * result with it; what waits is woken outside the lock.
     */
    final boolean settle(int to, Throwable why, Runnable store) {
        List<Runnable> woken;
        synchronized (this) {
            if (IsCompleted()) {
                return false;
            }
            if (store != null) {
                store.run();
            }
            failure = why;
            state = to;
            woken = waiting instanceof GuardedObservers guarded ? guarded.observers : waiting;
            waiting = List.of();
            notifyAll();
        }
        // The terminal state is already visible. A racing link rechecks it
        // after insertion, so retiring this edge needs no graph gate.
        activationWait = null;
        publishObservers(woken, Runnable::run);
        return true;
    }

    /** Runtime completion batch: every observer is notified even if another
     * throws. Call only after releasing the producer's state lock. */
    public static <T> void publishObservers(Iterable<T> observers, Consumer<T> publish) {
        Throwable first = null;
        for (T observer : observers) {
            try {
                publish.accept(observer);
            } catch (RuntimeException | java.lang.Error failure) {
                if (first == null) {
                    first = failure;
                } else if (first != failure) {
                    first.addSuppressed(failure);
                }
            }
        }
        if (first instanceof RuntimeException failure) {
            throw failure;
        }
        if (first instanceof java.lang.Error failure) {
            throw failure;
        }
    }

    /** It done, unless it's settled already: whether this settled it. */
    public boolean tryFinish() {
        return settle(DONE, null, null);
    }

    /** It failed with {@code why}, unless it's settled already: whether this settled it. */
    public boolean tryFail(Throwable why) {
        return settle(failureState(why), why, null);
    }

    /** One terminal cancellation, with the same exception on every await. */
    public boolean tryCancel() {
        return tryFail(new java.util.concurrent.CancellationException("the operation was cancelled"));
    }

    private static int failureState(Throwable failure) {
        java.util.Objects.requireNonNull(failure);
        return failure instanceof java.util.concurrent.CancellationException ? CANCELLED : FAILED;
    }

    private static Task done() {
        Task t = new Task();
        t.finish();
        return t;
    }
}
