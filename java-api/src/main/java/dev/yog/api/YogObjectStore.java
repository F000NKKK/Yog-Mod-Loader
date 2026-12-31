package dev.yog.api;

import dev.yog.Generations;
import dev.yog.YogBus;
import dev.yog.YogNames;
import dev.yog.data.YogData;
import dev.yog.data.YogFrame;
import java.nio.charset.StandardCharsets;
import java.util.HexFormat;
import java.util.function.BiConsumer;
import java.util.function.BiFunction;
import dev.yog.bus.YogServices;
import dev.yog.bus.YogTypes.ObjectLease;

import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.Map;
import java.util.Objects;
import java.util.HashSet;
import java.util.Set;
import java.util.function.Function;

/**
 * Generation-owned live implementations for generated interface providers.
 * The wire lease contains no Java class, object address or native pointer.
 * This is a generator implementation detail, not a collection abstraction.
 */
public final class YogObjectStore {
    private static final Map<Object, YogObjectStore> STORES = new IdentityHashMap<>();

    private record Entry(long object, String contract, Set<String> views, Object value) {}
    private static final class Identity {
        final long object;
        long leases;
        Identity(long object) { this.object = object; }
    }

    private final Map<Long, Entry> leases = new HashMap<>();
    private final Map<Object, Identity> identities = new IdentityHashMap<>();
    private long space;
    private long next = 1;
    private boolean closed;
    private String provider;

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

    /** Existing local provider only. Receiving an argument must not allocate a store. */
    static YogObjectStore existing() {
        synchronized (STORES) {
            return STORES.get(Generations.current());
        }
    }

    synchronized boolean isProvider(String name) {
        return !closed && name != null && name.equals(provider);
    }

    synchronized boolean owns(ObjectLease reference, Object value) {
        Entry entry = entry(reference);
        return entry != null && entry.value() == value;
    }

    synchronized YogObjectInstance receive(ObjectLease reference) {
        Entry entry = entry(reference);
        return entry == null ? null
                : YogObjectInstance.local(this, provider, entry.value(), entry.views());
    }

    /** Lossless counterpart of yog-ids' closed interface member address. */
    public static String methodAddress(String provider, String contract, String signature) {
        if (provider == null || !provider.matches("[a-z0-9_.-]+")
                || contract == null || contract.isEmpty() || signature == null || signature.isEmpty()
                || !StandardCharsets.UTF_8.newEncoder().canEncode(contract)
                || !StandardCharsets.UTF_8.newEncoder().canEncode(signature)) return null;
        var hex = HexFormat.of();
        return provider + YogNames.Sep.NAMESPACE + YogNames.ObjectLease.MEMBER
                + YogNames.Sep.PATH + hex.formatHex(contract.getBytes(StandardCharsets.UTF_8))
                + YogNames.Sep.PATH + hex.formatHex(signature.getBytes(StandardCharsets.UTF_8));
    }

    /** Generated typed member registration, with independent admission and nullable result. */
    public static <T, A, R> boolean provideMethod(String provider, String contract, String signature,
            Class<T> implementation, Function<YogFrame.Unpacker, A> decode,
            BiFunction<T, A, R> invoke, BiConsumer<YogFrame.Packer, R> encode) {
        String address = methodAddress(provider, contract, signature);
        if (address == null) return false;
        YogObjectStore objects = current();
        return YogBus.provide(YogBus.resolve(address), (in, out) -> {
            ObjectLease reference;
            A args;
            try {
                var u = in.frame();
                int end = u.begin();
                reference = ObjectLease.unpack(u);
                args = decode.apply(u);
                u.leave(end);
                u.finish();
            } catch (YogData.DecodeException e) {
                return YogBus.BAD_PAYLOAD;
            }
            // Do not mistake a legitimate null method result for a revoked
            // receiver. Only admission failure returns NO_HANDLER.
            Boolean admitted = objects.with(reference, contract, implementation, instance -> {
                R result = invoke.apply(instance, args);
                encode.accept(out.frame(), result);
                return true;
            });
            return admitted != null ? YogBus.OK : YogBus.NO_HANDLER;
        });
    }

    /** One shared set of routes for the generated provider's generation. */
    public static boolean provideLifetime(String provider) {
        if (provider == null || !provider.matches("[a-z0-9_.-]+")) return false;
        YogObjectStore objects = current();
        synchronized (objects) {
            if (objects.closed || (objects.provider != null && !objects.provider.equals(provider))) return false;
            objects.provider = provider;
        }
        String retain = provider + YogNames.Sep.NAMESPACE + YogNames.ObjectLease.RETAIN;
        String release = provider + YogNames.Sep.NAMESPACE + YogNames.ObjectLease.RELEASE;
        String view = provider + YogNames.Sep.NAMESPACE + YogNames.ObjectLease.VIEW;
        boolean registered = YogBus.provide(YogBus.resolve(retain), (in, out) -> {
            try {
                ObjectLease reference = ObjectLease.fromFrame(in);
                ObjectLease owned = objects.retain(reference);
                var p = out.frame();
                p.putBool(owned != null);
                if (owned != null) owned.pack(p);
                return YogBus.OK;
            } catch (YogData.DecodeException e) {
                return YogBus.BAD_PAYLOAD;
            }
        }) && YogBus.provide(YogBus.resolve(release), (in, out) -> {
            try {
                ObjectLease reference = ObjectLease.fromFrame(in);
                out.frame().putBool(objects.release(reference));
                return YogBus.OK;
            } catch (YogData.DecodeException e) {
                return YogBus.BAD_PAYLOAD;
            }
        }) && YogBus.provide(YogBus.resolve(view), (in, out) -> {
            try {
                var u = in.frame();
                int end = u.begin();
                ObjectLease reference = ObjectLease.unpack(u);
                String contract = u.getStr();
                u.leave(end);
                u.finish();
                ObjectLease owned = objects.retainView(reference, contract);
                var p = out.frame();
                p.putBool(owned != null);
                if (owned != null) owned.pack(p);
                return YogBus.OK;
            } catch (YogData.DecodeException e) {
                return YogBus.BAD_PAYLOAD;
            }
        });
        return registered;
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

    /** Active exports of the same instance share its ID, not its lease or contract. */
    public ObjectLease publish(String contract, Object value) {
        return publishViews(contract, value);
    }

    /** Explicitly allowed closed views for this transfer, not all exports of its identity. */
    public ObjectLease publishViews(String contract, Object value, String... views) {
        Objects.requireNonNull(value);
        if (contract == null || contract.isEmpty() || views == null
                || !StandardCharsets.UTF_8.newEncoder().canEncode(contract)) return null;
        Set<String> allowed = new HashSet<>();
        allowed.add(contract);
        for (String view : views) {
            if (view == null || view.isEmpty() || !StandardCharsets.UTF_8.newEncoder().canEncode(view)) return null;
            allowed.add(view);
        }
        if (!open()) return null;
        synchronized (this) {
            if (closed || next == Long.MAX_VALUE) return null;
            Identity identity = identities.get(value);
            if (identity == null) {
                if (next == Long.MAX_VALUE - 1) return null;
                identity = new Identity(next++);
                identities.put(value, identity);
            }
            return lease(new Entry(identity.object, contract, Set.copyOf(allowed), value));
        }
    }

    private ObjectLease lease(Entry entry) {
        if (next == Long.MAX_VALUE) return null;
        long id = next++;
        identities.get(entry.value()).leases++;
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

    /** A new independently releasable lease restricted to an explicitly allowed view. */
    public synchronized ObjectLease retainView(ObjectLease reference, String contract) {
        Entry entry = entry(reference);
        if (entry == null || contract == null || !entry.views().contains(contract)) return null;
        if (entry.contract().equals(contract)) return lease(entry);
        return lease(new Entry(entry.object(), contract, entry.views(), entry.value()));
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
        Entry entry = entry(reference);
        if (entry == null) return false;
        leases.remove(reference.lease());
        Identity identity = identities.get(entry.value());
        if (--identity.leases == 0) identities.remove(entry.value());
        return true;
    }

    private synchronized void close() {
        closed = true;
        leases.clear();
        identities.clear();
    }
}
