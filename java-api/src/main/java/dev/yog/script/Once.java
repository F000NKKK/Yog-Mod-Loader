package dev.yog.script;

import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.util.IdentityHashMap;
import java.util.concurrent.locks.Condition;
import java.util.concurrent.locks.ReentrantLock;

/** Yog Script's {@code System.Once<T>}: a value set once, by whoever comes first. */
public final class Once<T> extends TypedObject {
    /** What it holds before it's set (a set value may be {@code null}). */
    private static final Object UNSET = new Object();
    private static final VarHandle VALUE;

    static {
        try {
            VALUE = MethodHandles.lookup().findVarHandle(Once.class, "value", Object.class);
        } catch (ReflectiveOperationException e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    @SuppressWarnings("unused") // Reached through VALUE.
    private volatile Object value = UNSET;

    // Only cold reservations and actual waits participate in the graph.
    // The gate is never held while running a factory, and the published
    // fast path above it still needs only the acquire read.
    private static final ReentrantLock GATE = new ReentrantLock();
    private static final IdentityHashMap<Thread, Once<?>> WAITING = new IdentityHashMap<>();
    private Thread owner;
    private Condition changed;

    /** Called under the short reservation gate. All owner and wait edges
     * change under that same gate, including handoff after a failure. */
    private void waitForOwner(Thread caller) {
        if (changed == null) {
            changed = GATE.newCondition();
        }
        for (Thread next = owner; next != null;) {
            if (next == caller) {
                throw new IllegalStateException("recursive Once initialization");
            }
            Once<?> waiting = WAITING.get(next);
            next = waiting == null ? null : waiting.owner;
        }
        WAITING.put(caller, this);
        try {
            // Preserve the interruption behavior of an ordinary monitor
            // acquisition: wait for the owner and retain interrupt status.
            changed.awaitUninterruptibly();
        } finally {
            WAITING.remove(caller);
        }
    }

    private void notifyWaiters() {
        if (changed != null) {
            changed.signalAll();
        }
    }

    public boolean TrySet(T value) {
        if (VALUE.getAcquire(this) != UNSET) {
            return false;
        }
        Thread caller = Thread.currentThread();
        GATE.lock();
        try {
            while (VALUE.getAcquire(this) == UNSET && owner != null) {
                if (owner == caller) {
                    return false;
                }
                waitForOwner(caller);
            }
            if (VALUE.getAcquire(this) != UNSET) {
                return false;
            }
            VALUE.setRelease(this, value);
            notifyWaiters();
            return true;
        } finally {
            GATE.unlock();
        }
    }

    @SuppressWarnings("unchecked")
    public T GetOrInit(Func1<T> make) {
        Object v = VALUE.getAcquire(this);
        if (v != UNSET) {
            return (T) v;
        }
        Thread caller = Thread.currentThread();
        GATE.lock();
        try {
            while ((v = VALUE.getAcquire(this)) == UNSET && owner != null) {
                waitForOwner(caller);
            }
            if (v != UNSET) {
                return (T) v;
            }
            owner = caller;
        } finally {
            GATE.unlock();
        }
        try {
            T made = make.Invoke();
            VALUE.setRelease(this, made);
            return made;
        } finally {
            GATE.lock();
            try {
                owner = null;
                notifyWaiters();
            } finally {
                GATE.unlock();
            }
        }
    }

    @SuppressWarnings("unchecked")
    public T Get() {
        Object v = VALUE.getAcquire(this);
        return v == UNSET ? null : (T) v;
    }

    public boolean IsSet() {
        return VALUE.getAcquire(this) != UNSET;
    }
}
