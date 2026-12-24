package dev.yog.script.threading;

import dev.yog.script.Action;
import dev.yog.script.IDisposable;
import dev.yog.script.TimeSpan;
import dev.yog.script.YsPanic;
import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Objects;
import java.util.concurrent.ScheduledFuture;

/** Yog Script's {@code System.Threading.CancellationTokenSource}: what cancels. */
public final class CancellationTokenSource implements IDisposable {
    private enum Origin { Manual, Parent, Deadline }

    private volatile boolean cancelled;
    /** All mutable ownership below is guarded by this source's monitor. */
    private boolean disposed;
    private LinkedHashSet<Registration> callbacks;
    private List<IDisposable> parents;
    private ScheduledFuture<?> deadline;
    private long deadlineVersion;
    private final CancellationToken token = new CancellationToken(this);

    public CancellationTokenSource() {}

    public CancellationToken Token() {
        return token;
    }

    public boolean IsCancellationRequested() {
        return cancelled;
    }

    public void Cancel() {
        cancel(Origin.Manual, 0);
    }

    private void cancel(Origin origin, long version) {
        final Detached detached;
        synchronized (this) {
            if (disposed) {
                if (origin == Origin.Manual) {
                    requireOpen();
                }
                return;
            }
            if (cancelled || (origin == Origin.Deadline && version != deadlineVersion)) {
                return;
            }
            cancelled = true;
            detached = detach();
        }
        // Selection is final under the gate; user callbacks and parent
        // unregistration never run under it.
        detached.releaseLinks();
        detached.invokeCallbacks();
    }

    /** Replace the current deadline. -1ms removes it without cancelling. */
    public void CancelAfter(TimeSpan delay) {
        long ticks = delay.Ticks;
        if (ticks < 0 && ticks != -TimeSpan.TicksPerMillisecond) {
            throw new YsPanic("invalid cancellation delay", "CancellationTokenSource.CancelAfter");
        }
        final long nanos;
        try {
            nanos = Math.multiplyExact(ticks, TimeSpan.NanosecondsPerTick);
        } catch (ArithmeticException tooLong) {
            throw new YsPanic("cancellation delay exceeds timer range", "CancellationTokenSource.CancelAfter");
        }
        synchronized (this) {
            requireOpen();
            if (cancelled) {
                return;
            }
            long version = ++deadlineVersion;
            if (deadline != null) {
                deadline.cancel(false);
                deadline = null;
            }
            if (ticks >= 0) {
                deadline = ThreadPool.schedule(nanos, () -> cancel(Origin.Deadline, version));
            }
        }
    }

    public static CancellationTokenSource Linked(CancellationToken a, CancellationToken b) {
        CancellationTokenSource linked = new CancellationTokenSource();
        linked.link(a);
        if (a != b) {
            linked.link(b);
        }
        return linked;
    }

    private void link(CancellationToken parent) {
        if (!parent.CanBeCanceled() || cancelled) {
            return;
        }
        IDisposable registration = parent.Register(() -> cancel(Origin.Parent, 0));
        if (registration == CancellationToken.EMPTY_REGISTRATION) {
            return;
        }
        synchronized (this) {
            if (!cancelled && !disposed) {
                if (parents == null) {
                    parents = new ArrayList<>();
                }
                parents.add(registration);
                return;
            }
        }
        // A parent may cancel synchronously from Register, or race with
        // this source's close. Do not retain that late registration.
        registration.Dispose();
    }

    @Override
    public void Dispose() {
        final Detached detached;
        synchronized (this) {
            if (disposed) {
                return;
            }
            disposed = true;
            detached = detach();
        }
        detached.releaseLinks();
        detached.discardCallbacks();
    }

    private void requireOpen() {
        if (disposed) {
            throw new YsPanic("cancellation source is disposed", "CancellationTokenSource");
        }
    }

    /** Must be called under the source monitor after closing admission. */
    private Detached detach() {
        Detached detached = new Detached(callbacks, parents, deadline);
        callbacks = null;
        parents = null;
        deadline = null;
        deadlineVersion++;
        return detached;
    }

    /** A registration has identity even if the same Action is registered twice. */
    IDisposable register(Action callback) {
        Objects.requireNonNull(callback);
        synchronized (this) {
            if (!cancelled) {
                if (disposed) {
                    return CancellationToken.EMPTY_REGISTRATION;
                }
                Registration registration = new Registration(this, callback);
                if (callbacks == null) {
                    callbacks = new LinkedHashSet<>();
                }
                callbacks.add(registration);
                return registration;
            }
        }
        callback.Invoke();
        return CancellationToken.EMPTY_REGISTRATION;
    }

    private synchronized void unregister(Registration registration) {
        if (callbacks != null && callbacks.remove(registration)) {
            registration.clear();
            if (callbacks.isEmpty()) {
                callbacks = null;
            }
        }
    }

    private static final class Registration implements IDisposable {
        private volatile CancellationTokenSource owner;
        private Action callback;

        Registration(CancellationTokenSource owner, Action callback) {
            this.owner = owner;
            this.callback = callback;
        }

        @Override
        public void Dispose() {
            CancellationTokenSource source = owner;
            if (source != null) {
                source.unregister(this);
            }
        }

        // Only a successful unregister or the exclusive detached drain
        // may clear this registration. No callback remains retained.
        void clear() {
            callback = null;
            owner = null;
        }

        void invoke() {
            Action action = callback;
            clear();
            action.Invoke();
        }
    }

    /** The sole owner of work after one terminal transition. */
    private record Detached(LinkedHashSet<Registration> callbacks,
                            List<IDisposable> parents, ScheduledFuture<?> deadline) {
        void releaseLinks() {
            if (deadline != null) {
                deadline.cancel(false);
            }
            if (parents != null) {
                for (IDisposable parent : parents) {
                    parent.Dispose();
                }
            }
        }

        void discardCallbacks() {
            if (callbacks != null) {
                for (Registration registration : callbacks) {
                    registration.clear();
                }
            }
        }

        void invokeCallbacks() {
            if (callbacks == null) {
                return;
            }
            Throwable first = null;
            for (Registration registration : callbacks) {
                try {
                    registration.invoke();
                } catch (RuntimeException | java.lang.Error error) {
                    if (first == null) {
                        first = error;
                    } else if (first != error) {
                        first.addSuppressed(error);
                    }
                }
            }
            if (first instanceof RuntimeException error) {
                throw error;
            }
            if (first instanceof java.lang.Error error) {
                throw error;
            }
        }
    }
}
