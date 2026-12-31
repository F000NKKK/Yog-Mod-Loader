package dev.yog.api;

import dev.yog.Generations;
import dev.yog.YogBus;
import dev.yog.YogLog;
import dev.yog.YogNames;
import dev.yog.YogMessage;
import dev.yog.data.YogFrame;
import dev.yog.data.YogData;
import java.util.function.Consumer;
import dev.yog.bus.YogTypes.ObjectLease;
import dev.yog.bus.YogTypes.ObjectArgument;

import java.lang.ref.Cleaner;
import java.lang.ref.WeakReference;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.Map;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Internal consumer ownership for generated object proxies. A local
 * alias does not obtain a new remote lease. Collection implementations
 * and interface methods do not participate in this transport lifetime.
 */
public final class YogRemoteObjectLease implements AutoCloseable {
    private static final Cleaner CLEANER = Cleaner.create();
    private static final Map<Object, Scope> SCOPES = new IdentityHashMap<>();
    private record Key(long space, long lease) {}

    private static final class Scope {
        private final Map<Key, State> entries = new HashMap<>();
        private boolean closed;

        YogRemoteObjectLease adopt(String address, ObjectLease reference) {
            synchronized (this) {
                if (!closed) {
                    Key key = new Key(reference.space(), reference.lease());
                    State old = entries.get(key);
                    if (old != null) {
                        if (old.closed.get() || !old.address.equals(address)
                                || !old.reference.equals(reference)) return null;
                        // Null if the Cleaner is releasing the last alias.
                        return old.handle.get();
                    }
                    State state = new State(this, key, address, reference);
                    YogRemoteObjectLease result = new YogRemoteObjectLease(state);
                    state.handle = new WeakReference<>(result);
                    entries.put(key, state);
                    return result;
                }
            }
            release(address, reference);
            return null;
        }

        void close() {
            ArrayList<State> snapshot;
            synchronized (this) {
                if (closed) return;
                closed = true;
                snapshot = new ArrayList<>(entries.values());
                entries.clear();
            }
            for (State state : snapshot) state.run();
        }

        synchronized void remove(Key key, State state) {
            entries.remove(key, state);
        }
    }

    /** The clean-up action must never retain its referent. */
    private static final class State implements Runnable {
        final Scope scope;
        final Key key;
        final String address;
        final ObjectLease reference;
        final AtomicBoolean closed = new AtomicBoolean();
        WeakReference<YogRemoteObjectLease> handle;

        State(Scope scope, Key key, String address, ObjectLease reference) {
            this.scope = scope;
            this.key = key;
            this.address = address;
            this.reference = reference;
        }

        @Override public void run() {
            if (!closed.compareAndSet(false, true)) return;
            try {
                release(address, reference);
            } catch (RuntimeException | LinkageError failure) {
                YogLog.error("Unable to release remote object lease", failure);
            } finally {
                // Keep the entry while the callback is in flight.
                scope.remove(key, this);
            }
        }
    }

    private final State state;
    private final Cleaner.Cleanable cleanable;

    private YogRemoteObjectLease(State state) {
        this.state = state;
        cleanable = CLEANER.register(this, state);
    }

    /** Use the common provider route rather than an authored release address. */
    public static YogRemoteObjectLease adoptProvider(String provider, ObjectLease reference) {
        if (provider == null || !provider.matches("[a-z0-9_.-]+")) return null;
        return adopt(provider + YogNames.Sep.NAMESPACE + YogNames.ObjectLease.RELEASE, reference);
    }

    /** Adopt an owned lease received over the bus, not a borrowed token. */
    public static YogRemoteObjectLease adopt(String address, ObjectLease reference) {
        if (address == null || address.isEmpty() || reference == null
                || reference.space() <= 0 || reference.object() <= 0
                || reference.lease() <= 0 || reference.contract() == null
                || reference.contract().isEmpty()) return null;

        Object owner = Generations.current();
        Scope scope = null;
        synchronized (SCOPES) {
            if (owner != null && !Generations.retired(owner)) {
                scope = SCOPES.get(owner);
                if (scope == null && Generations.onRetire(owner, () -> retire(owner))) {
                    scope = new Scope();
                    SCOPES.put(owner, scope);
                }
            }
        }
        if (scope != null) return scope.adopt(address, reference);
        // A transfer racing consumer retirement still belongs to somebody.
        release(address, reference);
        return null;
    }

    private static void retire(Object owner) {
        Scope scope;
        synchronized (SCOPES) {
            scope = SCOPES.remove(owner);
        }
        if (scope != null) scope.close();
    }

    private static void release(String address, ObjectLease reference) {
        // Release is idempotent and a stale provider generation can safely
        // reject it. No provider Java class is retained by the Cleaner.
        YogBus.call(YogBus.resolve(address), reference.packedFrame());
    }

    public ObjectLease reference() {
        return state.closed.get() ? null : state.reference;
    }

    /** The generated caller supplies its argument codec, then reads the typed reply. */
    public YogMessage callMethod(String provider, String signature, Consumer<YogFrame.Packer> encode) {
        ObjectLease reference = reference();
        if (reference == null || !state.address.equals(provider + YogNames.Sep.NAMESPACE
                + YogNames.ObjectLease.RELEASE)) return YogMessage.of(YogBus.NO_HANDLER);
        String address = YogObjectStore.methodAddress(provider, reference.contract(), signature);
        if (address == null) return YogMessage.of(YogBus.NO_HANDLER);
        int target = YogBus.resolve(address);
        var p = YogFrame.Packer.take();
        try {
            int at = p.begin();
            reference.pack(p);
            encode.accept(p);
            p.end(at);
        } catch (RuntimeException | Error failure) {
            p.release();
            throw failure;
        }
        // YogBus releases the packer after sending, including failures.
        return YogBus.call(target, p);
    }

    /** Generated casts acquire a separate view of the same provider object. */
    public YogRemoteObjectLease retainView(String provider, String contract) {
        ObjectLease reference = reference();
        if (reference == null || contract == null || contract.isEmpty()
                || !state.address.equals(provider + YogNames.Sep.NAMESPACE
                + YogNames.ObjectLease.RELEASE)) return null;
        ObjectLease owned = retainReference(provider, reference, contract);
        // A cast retains the consumer that owns the source reference,
        // even when an async continuation runs outside its entry point.
        return owned == null ? null : state.scope.adopt(state.address, owned);
    }

    /** Retain a caller-owned argument in the receiving generation. Never
     * adopt its existing lease: the sender still owns that lease. */
    public static YogRemoteObjectLease retainArgument(ObjectArgument argument, String contract) {
        if (argument == null || argument.reference() == null || contract == null
                || !contract.equals(argument.reference().contract())) return null;
        ObjectLease owned = retainReference(argument.provider(), argument.reference(), contract);
        return owned == null ? null : adoptProvider(argument.provider(), owned);
    }

    private static ObjectLease retainReference(String provider, ObjectLease reference, String contract) {
        if (provider == null || !provider.matches("[a-z0-9_.-]+")
                || reference == null || reference.space() <= 0 || reference.object() <= 0
                || reference.lease() <= 0 || reference.contract() == null
                || reference.contract().isEmpty() || contract == null || contract.isEmpty()) return null;
        int target = YogBus.resolve(provider + YogNames.Sep.NAMESPACE + YogNames.ObjectLease.VIEW);
        var p = YogFrame.Packer.take();
        try {
            int at = p.begin();
            reference.pack(p);
            p.putStr(contract);
            p.end(at);
        } catch (RuntimeException | Error failure) {
            p.release();
            throw failure;
        }
        YogMessage reply = YogBus.call(target, p);
        if (!reply.ok()) return null;
        try {
            var u = reply.frame();
            if (!u.getBool()) {
                u.finish();
                return null;
            }
            ObjectLease owned = ObjectLease.unpack(u);
            u.finish();
            if (owned.space() != reference.space() || owned.object() != reference.object()
                    || owned.lease() <= 0 || owned.lease() == reference.lease()
                    || !owned.contract().equals(contract)) return null;
            return owned;
        } catch (YogData.DecodeException e) {
            return null;
        }
    }

    /** Local aliases close together, independent remote leases do not. */
    @Override public void close() {
        cleanable.clean();
    }
}
