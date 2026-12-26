package dev.yog.script.threading;

import dev.yog.script.Func2;
import dev.yog.script.TypedObject;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.util.Objects;

/**
 * Yog Script's {@code System.Threading.Atomic<T>}: a value read and changed
 * by many threads without a lock — each access at its {@link MemoryOrder}
 * (a {@code VarHandle} access mode). A whole number's arithmetic keeps its
 * width; a compare is by value, as a number's or a {@code bool}'s is.
 */
public final class Atomic<T> extends TypedObject {
    private static final VarHandle VALUE;
    private static final VarHandle LONG_VALUE;
    private static final byte OBJECT = 0, LONG = 1, INT = 2;

    static {
        try {
            VALUE = MethodHandles.lookup().findVarHandle(Atomic.class, "value", Object.class);
            LONG_VALUE = MethodHandles.lookup().findVarHandle(Atomic.class, "longValue", long.class);
        } catch (ReflectiveOperationException e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    @SuppressWarnings("unused") // Reached through VALUE.
    private volatile Object value;

    // Selected only for an exact, non-nullable signed i32/i64 at a checked construction
    // site. A host/generic/reference Atomic always keeps the Object path.
    private final byte storage;
    @SuppressWarnings("unused") // Reached through LONG_VALUE.
    private volatile long longValue;

    public Atomic(T value) {
        this.value = value;
        storage = OBJECT;
    }

    private Atomic(long value) {
        longValue = value;
        storage = LONG;
    }

    private Atomic(int value) {
        longValue = value;
        storage = INT;
    }

    /** Generated-code entry point, not a separate Yog Script type. */
    public static Atomic<Long> $newLong(long value) {
        return new Atomic<Long>(value);
    }

    /** Generated-code entry point, not a separate Yog Script type. */
    public static Atomic<Integer> $newInt(int value) {
        return new Atomic<Integer>(value);
    }

    @SuppressWarnings("unchecked")
    private T boxed(int value) {
        return (T) Integer.valueOf(value);
    }

    @SuppressWarnings("unchecked")
    private T boxed(long value) {
        return (T) Long.valueOf(value);
    }

    private long loadLong(MemoryOrder order) {
        if (order == MemoryOrder.Relaxed) return (long) LONG_VALUE.getOpaque(this);
        if (order == MemoryOrder.Acquire) return (long) LONG_VALUE.getAcquire(this);
        return (long) LONG_VALUE.getVolatile(this);
    }

    private void storeLong(long value, MemoryOrder order) {
        if (order == MemoryOrder.Relaxed) LONG_VALUE.setOpaque(this, value);
        else if (order == MemoryOrder.Release) LONG_VALUE.setRelease(this, value);
        else LONG_VALUE.setVolatile(this, value);
    }

    private long exchangeLong(long value, MemoryOrder order) {
        if (order == MemoryOrder.Acquire) return (long) LONG_VALUE.getAndSetAcquire(this, value);
        if (order == MemoryOrder.Release) return (long) LONG_VALUE.getAndSetRelease(this, value);
        return (long) LONG_VALUE.getAndSet(this, value);
    }

    // Keep the existing sequentially consistent arithmetic semantics for
    // every requested order, but use one primitive RMW instead of boxed CAS.
    private T addLong(long delta) {
        return boxed((long) LONG_VALUE.getAndAdd(this, delta) + delta);
    }

    // A signed i32 occupies the low 32 bits of the same word. A long
    // getAndAdd wraps modulo 2^64, hence its low bits wrap modulo 2^32.
    // No additional field or per-Atomic object allocation is needed.
    private int addInt(int delta) {
        return (int) ((long) LONG_VALUE.getAndAdd(this, (long) delta) + delta);
    }

    // Checked generated i32 calls use primitive signatures; an Atomic<i32>
    // can nevertheless come from an open generic or Java host constructor.
    public int $loadInt(MemoryOrder order) {
        return storage == INT ? (int) loadLong(order) : (Integer) Load(order);
    }

    public void $storeInt(int value, MemoryOrder order) {
        if (storage == INT) storeLong(value, order);
        else Store(boxed(value), order);
    }

    public int $exchangeInt(int value, MemoryOrder order) {
        return storage == INT ? (int) exchangeLong(value, order) : (Integer) Exchange(boxed(value), order);
    }

    private int compareExchangeInt(int expected, int value) {
        long observed = expected;
        while (true) {
            long previous = (long) LONG_VALUE.compareAndExchange(this, observed, (long) value);
            if (previous == observed || (int) previous != expected) return (int) previous;
            // Arithmetic may have changed the high bits while preserving the
            // expected i32. Retry against the exact observed word, not its box.
            observed = previous;
        }
    }

    public int $compareExchangeInt(int expected, int value, MemoryOrder order) {
        return storage == INT ? compareExchangeInt(expected, value) : (Integer) CompareExchange(boxed(expected), boxed(value), order);
    }

    public int $addInt(int delta, MemoryOrder order) {
        return storage == INT ? addInt(delta) : (Integer) Add(boxed(delta), order);
    }

    public int $incrementInt(MemoryOrder order) {
        return $addInt(1, order);
    }

    public int $decrementInt(MemoryOrder order) {
        return $addInt(-1, order);
    }

    public T Load() {
        return Load(MemoryOrder.SeqCst);
    }

    @SuppressWarnings("unchecked")
    public T Load(MemoryOrder order) {
        if (storage == INT) return boxed((int) loadLong(order));
        if (storage == LONG) return boxed(loadLong(order));
        if (order == MemoryOrder.Relaxed) return (T) VALUE.getOpaque(this);
        if (order == MemoryOrder.Acquire) return (T) VALUE.getAcquire(this);
        return (T) VALUE.getVolatile(this);
    }

    public void Store(T value) {
        Store(value, MemoryOrder.SeqCst);
    }

    public void Store(T value, MemoryOrder order) {
        if (storage == INT) { storeLong((Integer) value, order); return; }
        if (storage == LONG) { storeLong((Long) value, order); return; }
        if (order == MemoryOrder.Relaxed) VALUE.setOpaque(this, value);
        else if (order == MemoryOrder.Release) VALUE.setRelease(this, value);
        else VALUE.setVolatile(this, value);
    }

    public T Exchange(T value) {
        return Exchange(value, MemoryOrder.SeqCst);
    }

    @SuppressWarnings("unchecked")
    public T Exchange(T value, MemoryOrder order) {
        if (storage == INT) return boxed((int) exchangeLong((Integer) value, order));
        if (storage == LONG) return boxed(exchangeLong((Long) value, order));
        if (order == MemoryOrder.Acquire) return (T) VALUE.getAndSetAcquire(this, value);
        if (order == MemoryOrder.Release) return (T) VALUE.getAndSetRelease(this, value);
        return (T) VALUE.getAndSet(this, value);
    }

    public T CompareExchange(T expected, T value) {
        return CompareExchange(expected, value, MemoryOrder.SeqCst);
    }

    /** By value: the object read is the one swapped, so a boxed number's identity doesn't matter. */
    @SuppressWarnings("unchecked")
    public T CompareExchange(T expected, T value, MemoryOrder order) {
        if (storage == INT) {
            if (expected == null) return boxed((int) loadLong(order));
            return boxed(compareExchangeInt((Integer) expected, (Integer) value));
        }
        if (storage == LONG) {
            if (expected == null) return boxed(loadLong(order));
            return boxed((long) LONG_VALUE.compareAndExchange(this, ((Long) expected).longValue(), ((Long) value).longValue()));
        }
        while (true) {
            Object current = Load(order);
            if (!Objects.equals(current, expected)) {
                return (T) current;
            }
            if (VALUE.compareAndSet(this, current, value)) {
                return (T) current;
            }
        }
    }

    public T Add(T delta) {
        return Add(delta, MemoryOrder.SeqCst);
    }

    public T Add(T delta, MemoryOrder order) {
        if (storage == INT) return boxed(addInt((Integer) delta));
        if (storage == LONG) return addLong((Long) delta);
        return Update(current -> sum(current, delta));
    }

    public T Increment() {
        return Increment(MemoryOrder.SeqCst);
    }

    public T Increment(MemoryOrder order) {
        if (storage == INT) return boxed(addInt(1));
        if (storage == LONG) return addLong(1);
        return Update(current -> sum(current, one(current, 1)));
    }

    public T Decrement() {
        return Decrement(MemoryOrder.SeqCst);
    }

    public T Decrement(MemoryOrder order) {
        if (storage == INT) return boxed(addInt(-1));
        if (storage == LONG) return addLong(-1);
        return Update(current -> sum(current, one(current, -1)));
    }

    @SuppressWarnings("unchecked")
    public T Update(Func2<T, T> change) {
        if (storage == INT) {
            while (true) {
                long current = (long) LONG_VALUE.getVolatile(this);
                T next = change.Invoke(boxed((int) current));
                if (LONG_VALUE.compareAndSet(this, current, ((Integer) next).longValue())) return next;
            }
        }
        if (storage == LONG) {
            while (true) {
                long current = (long) LONG_VALUE.getVolatile(this);
                T next = change.Invoke(boxed(current));
                if (LONG_VALUE.compareAndSet(this, current, ((Long) next).longValue())) return next;
            }
        }
        while (true) {
            Object current = VALUE.getVolatile(this);
            T next = change.Invoke((T) current);
            if (VALUE.compareAndSet(this, current, next)) {
                return next;
            }
        }
    }

    /** {@code a + b}, of {@code a}'s width. */
    @SuppressWarnings("unchecked")
    private static <T> T sum(T a, T b) {
        if (a instanceof Integer x) return (T) Integer.valueOf(x + (Integer) b);
        if (a instanceof Long x) return (T) Long.valueOf(x + (Long) b);
        if (a instanceof Short x) return (T) Short.valueOf((short) (x + (Short) b));
        if (a instanceof Byte x) return (T) Byte.valueOf((byte) (x + (Byte) b));
        if (a instanceof Character x) return (T) Character.valueOf((char) (x + (Character) b));
        throw new IllegalArgumentException("an Atomic of " + a.getClass().getSimpleName() + " isn't added to");
    }

    /** {@code n} of {@code like}'s width. */
    @SuppressWarnings("unchecked")
    private static <T> T one(T like, int n) {
        if (like instanceof Long) return (T) Long.valueOf(n);
        if (like instanceof Short) return (T) Short.valueOf((short) n);
        if (like instanceof Byte) return (T) Byte.valueOf((byte) n);
        if (like instanceof Character) return (T) Character.valueOf((char) n);
        return (T) Integer.valueOf(n);
    }
}
