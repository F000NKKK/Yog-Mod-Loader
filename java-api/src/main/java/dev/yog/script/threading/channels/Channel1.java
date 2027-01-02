package dev.yog.script.threading.channels;

import dev.yog.script.TypedObject;
import dev.yog.script.IDisposable;
import dev.yog.script.collections.NullableStorage;
import dev.yog.script.threading.CancellationToken;
import dev.yog.script.threading.tasks.Task;
import dev.yog.script.threading.tasks.Task1;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;

/**
 * Yog Script's {@code Channel<T>}: items in order, many writers, many
 * readers. Its state is under its own monitor; tasks waiting on it are
 * woken outside it (their continuations go back to their own contexts).
 */
public final class Channel1<T> extends TypedObject {
    private final int capacity;
    private final BoundedChannelFullMode fullMode;
    private final ArrayDeque<Object> items = new ArrayDeque<>();
    /** Readers waiting for an item ({@code WaitToReadAsync}: true when one comes, false at the end). */
    private final List<Task1<Boolean>> readers = new ArrayList<>();
    /** Independently admitted reads own the next value, in request order. */
    private ArrayDeque<Task1<T>> pendingReads;
    /** Writers waiting for room: each its item and its task. */
    private final ArrayDeque<Pending<T>> writers = new ArrayDeque<>();
    private boolean completed;
    private final Task completion = new Task();
    private final ChannelWriter<T> writer = new ChannelWriter<>(this);
    private final ChannelReader<T> reader = new ChannelReader<>(this);

    Channel1(int capacity, BoundedChannelFullMode fullMode) {
        this.capacity = capacity;
        this.fullMode = fullMode;
    }

    public ChannelWriter<T> Writer() {
        return writer;
    }

    public ChannelReader<T> Reader() {
        return reader;
    }

    private record Pending<T>(T item, Task done) {}

    private enum Admission { Accepted, Direct, Dropped, Full, Closed }

    /** Admission and pending registration use the same monitor. */
    private Admission admit(T item) {
        if (completed) {
            return Admission.Closed;
        }
        if (pendingReads != null && !pendingReads.isEmpty()) {
            return Admission.Direct;
        }
        if (items.size() >= capacity) {
            if (fullMode == BoundedChannelFullMode.DropWrite) {
                return Admission.Dropped;
            }
            if (fullMode == BoundedChannelFullMode.DropNewest) {
                items.pollLast();
            } else if (fullMode == BoundedChannelFullMode.DropOldest) {
                items.pollFirst();
            } else {
                return Admission.Full;
            }
        }
        items.addLast(NullableStorage.encode(item));
        return Admission.Accepted;
    }

    /** {@code item} written now, as the full mode says when there's no room. */
    boolean tryWrite(T item) {
        Admission admission;
        Task1<T> direct;
        List<Task1<Boolean>> woken;
        synchronized (this) {
            admission = admit(item);
            direct = admission == Admission.Direct ? pendingReads.removeFirst() : null;
            woken = accepted(admission) ? takeReaders() : List.of();
        }
        publishWrite(item, direct, woken);
        return accepted(admission) || admission == Admission.Dropped;
    }

    /** {@code item} written once there's room. */
    Task writeAsync(T item) {
        return writeAsync(item, CancellationToken.None());
    }

    Task writeAsync(T item, CancellationToken token) {
        Admission admission;
        List<Task1<Boolean>> woken;
        Pending<T> pending = null;
        Task1<T> direct;
        synchronized (this) {
            if (token.IsCancellationRequested()) {
                Task done = new Task();
                done.tryCancel();
                return done;
            }
            admission = admit(item);
            if (admission == Admission.Full) {
                pending = new Pending<>(item, new Task());
                writers.addLast(pending);
            }
            direct = admission == Admission.Direct ? pendingReads.removeFirst() : null;
            woken = accepted(admission) ? takeReaders() : List.of();
        }
        if (pending != null) {
            observeWriteCancellation(pending, token);
            return pending.done();
        }
        if (admission == Admission.Closed) {
            Task done = new Task();
            done.fail(closedWrite());
            return done;
        }
        publishWrite(item, direct, woken);
        return Task.CompletedTask();
    }

    private static boolean accepted(Admission admission) {
        return admission == Admission.Accepted || admission == Admission.Direct;
    }

    /** The selected reader already owns the value. Readiness observers
     * cannot claim it, even when reentering the channel during publication. */
    private void publishWrite(T item, Task1<T> direct, List<Task1<Boolean>> woken) {
        if (direct == null) {
            Task.publishObservers(woken, t -> t.finish(true));
        } else if (woken.isEmpty()) {
            direct.finish(item);
        } else {
            Task.publishObservers(List.<Runnable>of(() -> direct.finish(item),
                    () -> Task.publishObservers(woken, t -> t.finish(true))), Runnable::run);
        }
    }

    /** Cancel only the exact queued item. Admission/closure removes it under
     * the same monitor; once detached, that outcome wins. */
    private void observeWriteCancellation(Pending<T> pending, CancellationToken token) {
        if (!token.CanBeCanceled() || pending.done().IsCompleted()) {
            return;
        }
        IDisposable registration = token.Register(() -> {
            boolean removed;
            synchronized (this) {
                removed = writers.removeIf(entry -> entry == pending);
            }
            if (removed) {
                pending.done().tryCancel();
            }
        });
        pending.done().onDoneUncaptured(registration::Dispose);
    }

    private dev.yog.script.YsPanic closedWrite() {
        return new dev.yog.script.YsPanic("the channel is completed", "ChannelWriter.WriteAsync");
    }

    void complete() {
        List<Task1<Boolean>> woken;
        List<Pending<T>> rejected;
        List<Task1<T>> endedReads;
        boolean readable;
        synchronized (this) {
            if (completed) {
                return;
            }
            completed = true;
            readable = !items.isEmpty();
            woken = takeReaders();
            rejected = new ArrayList<>(writers);
            writers.clear();
            endedReads = pendingReads == null ? List.of() : new ArrayList<>(pendingReads);
            if (pendingReads != null) {
                pendingReads.clear();
            }
        }
        // Only admitted items drain. Every detached operation settles even
        // if a completion observer throws during this transition.
        Task.publishObservers(List.<Runnable>of(
                () -> Task.publishObservers(rejected, pending -> pending.done().fail(closedWrite())),
                () -> Task.publishObservers(endedReads, t -> t.fail(closedRead())),
                () -> Task.publishObservers(woken, t -> t.finish(readable)),
                this::finishIfDrained), Runnable::run);
    }

    private dev.yog.script.YsPanic closedRead() {
        return new dev.yog.script.YsPanic("the channel is completed and read", "ChannelReader.ReadAsync");
    }

    /** The next item, if there's one now (a waiting writer's moving in after it). */
    T tryRead() {
        return NullableStorage.decode(pollStored(CancellationToken.None()));
    }

    /** Encoded value, or Java null when empty. Cancellation is checked under the gate. */
    Object pollStored(CancellationToken token) {
        Object item;
        Pending<T> moved = null;
        synchronized (this) {
            token.ThrowIfCancellationRequested();
            item = items.pollFirst();
            if (item != null) {
                moved = admitWriter();
            }
        }
        if (moved != null) {
            moved.done().finish();
        }
        finishIfDrained();
        return item;
    }

    /** A buffered read claims any newly available capacity before leaving the gate. */
    private Pending<T> admitWriter() {
        if (completed || writers.isEmpty()) {
            return null;
        }
        Pending<T> moved = writers.removeFirst();
        items.addLast(NullableStorage.encode(moved.item()));
        return moved;
    }

    /** ReadAsync owns its queue request, independently of any task observer. */
    Task1<T> readAsync(CancellationToken token) {
        Task1<T> task = new Task1<>();
        Object item;
        Pending<T> moved = null;
        boolean queued;
        synchronized (this) {
            if (token.IsCancellationRequested()) {
                task.tryCancel();
                return task;
            }
            item = items.pollFirst();
            queued = item == null && !completed;
            if (queued) {
                if (pendingReads == null) {
                    pendingReads = new ArrayDeque<>();
                }
                pendingReads.addLast(task);
            } else if (item != null) {
                moved = admitWriter();
            }
        }
        if (queued) {
            observeReadCancellation(pendingReads, task, token);
        } else if (item == null) {
            task.fail(closedRead());
        } else {
            if (moved != null) {
                moved.done().finish();
            }
            finishIfDrained();
            task.finish(NullableStorage.decode(item));
        }
        return task;
    }

    /** Whether an item comes: false once completed and read. */
    Task1<Boolean> waitToRead() {
        return waitToRead(CancellationToken.None());
    }

    Task1<Boolean> waitToRead(CancellationToken token) {
        Task1<Boolean> task = new Task1<>();
        boolean queued;
        boolean now;
        synchronized (this) {
            if (token.IsCancellationRequested()) {
                task.tryCancel();
                return task;
            }
            now = !items.isEmpty();
            queued = !now && !completed;
            if (queued) {
                readers.add(task);
            }
        }
        if (queued) {
            observeReadCancellation(readers, task, token);
        } else {
            task.finish(now);
        }
        return task;
    }

    /** Cancellation only owns an operation that is still in its queue. */
    private <R> void observeReadCancellation(Collection<Task1<R>> queue,
                                            Task1<R> task, CancellationToken token) {
        if (!token.CanBeCanceled() || task.IsCompleted()) {
            return;
        }
        IDisposable registration = token.Register(() -> {
            boolean removed;
            synchronized (this) {
                removed = queue.remove(task);
            }
            if (removed) {
                task.tryCancel();
            }
        });
        task.onDoneUncaptured(registration::Dispose);
    }

    synchronized int count() {
        return items.size();
    }

    Task completion() {
        return completion;
    }

    private List<Task1<Boolean>> takeReaders() {
        if (readers.isEmpty()) {
            return List.of();
        }
        List<Task1<Boolean>> woken = new ArrayList<>(readers);
        readers.clear();
        return woken;
    }

    private void finishIfDrained() {
        boolean drained;
        synchronized (this) {
            drained = completed && items.isEmpty();
        }
        if (drained) {
            completion.finish();
        }
    }
}
