package dev.yog.api;

import dev.yog.Generations;
import dev.yog.bus.YogServices;
import dev.yog.bus.YogTypes.ObjectLease;

import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.Map;
import java.util.Objects;
import java.util.function.Function;

/**
 * Generation-owned live implementations for generated interface providers.
 * The wire lease contains no Java class, object address or native pointer.
 * This is a generator implementation detail, not a collection abstraction.
 */
public final class YogObjectStore {
    private static final Map<Object, YogObjectStore> STORES = new IdentityHashMap<>();

    private record Entry(long object, String contract, Object value) {}

    private final Map<Long, Entry> leases = new HashMap<>();
    private long space;
    private long next = 1;
    private boolean closed;

    private YogObjectStore() {}

    /** The store belongs to the provider executing now, not to the caller. */
    public static YogObjectStore current() {
        Object owner = Generations.current();
        synchronized (STORES) {
            if (owner == null || Generations.retired(owner)) {
                throw new IllegalStateException("No active object provider generation");
            }
            YogObjectStore store = STORES.get(owner);
            if (store != null) return store;
            store = new YogObjectStore();
            if (!Generations.onRetire(owner, () -> retire(owner))) {
                throw new IllegalStateException("Object provider generation retired");
            }
            STORES.put(owner, store);
            return store;
        }
    }

    /** Called by generation retirement after removing bus handlers. */
    private static void retire(Object owner) {
        YogObjectStore store;
        synchronized (STORES) {
            store = STORES.remove(owner);
        }
        if (store != null) store.close();
    }

    private boolean open() {
        synchronized (this) {
            if (closed) return false;
            if (space != 0) return true;
        }
        // The same runtime allocator serves native and JVM providers.
        Long allocated = new YogServices.Bus.OpenObjectSpace().call();
        synchronized (this) {
            if (closed) return false;
            if (space != 0) return true;
            if (allocated == null || allocated <= 0) return false;
            space = allocated;
            return true;
        }
    }

    /** A new owned live implementation, independent of its value equality. */
    public ObjectLease publish(String contract, Object value) {
        Objects.requireNonNull(value);
        if (contract == null || contract.isEmpty() || !open()) return null;
        synchronized (this) {
            if (closed || next >= Long.MAX_VALUE - 1) return null;
            return lease(new Entry(next++, contract, value));
        }
    }

    private ObjectLease lease(Entry entry) {
        if (next == Long.MAX_VALUE) return null;
        long id = next++;
        leases.put(id, entry);
        return new ObjectLease(space, entry.object(), id, entry.contract());
    }

    private Entry entry(ObjectLease reference) {
        if (closed || reference == null || reference.space() != space) return null;
        Entry entry = leases.get(reference.lease());
        return entry != null && entry.object() == reference.object()
                && entry.contract().equals(reference.contract()) ? entry : null;
    }

    /** A new lease to the same instance and interface. */
    public synchronized ObjectLease retain(ObjectLease reference) {
        Entry entry = entry(reference);
        return entry == null ? null : lease(entry);
    }

    /** Invoke outside the lock; a live local reference pins admitted work. */
    public <T, R> R with(ObjectLease reference, String contract, Class<T> implementation,
                         Function<T, R> invoke) {
        Entry entry;
        synchronized (this) {
            entry = entry(reference);
        }
        if (entry == null || !entry.contract().equals(contract)
                || !implementation.isInstance(entry.value())) return null;
        return invoke.apply(implementation.cast(entry.value()));
    }

    /** Releasing a stale, duplicate or wrong-contract lease has no effect. */
    public synchronized boolean release(ObjectLease reference) {
        return entry(reference) != null && leases.remove(reference.lease()) != null;
    }

    private synchronized void close() {
        closed = true;
        leases.clear();
    }
}
