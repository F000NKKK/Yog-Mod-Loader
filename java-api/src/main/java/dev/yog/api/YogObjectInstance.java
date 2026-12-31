package dev.yog.api;

import dev.yog.YogBus;
import dev.yog.YogMessage;
import dev.yog.bus.YogTypes.ObjectArgument;
import dev.yog.bus.YogTypes.ObjectLease;
import dev.yog.data.YogFrame;

import java.util.HashMap;
import java.util.Map;
import java.util.Set;
import java.util.function.Consumer;
import java.util.function.Function;

/**
 * One live object identity, independent of its interface views. Generated
 * adapters can recover the same local allocation or retain remote authority
 * without representing an object as a serialized value.
 */
public final class YogObjectInstance {
    private final String provider;
    private final YogObjectStore store;
    private final Object value;
    private final Set<String> allowed;
    private final YogRemoteObjectLease root;
    private final Map<String, YogRemoteObjectLease> views = new HashMap<>();

    private YogObjectInstance(String provider, YogObjectStore store, Object value,
            Set<String> allowed, YogRemoteObjectLease root) {
        this.provider = provider;
        this.store = store;
        this.value = value;
        this.allowed = allowed;
        this.root = root;
    }

    /** Local allocation and closed view list obtained from the generated class contract. */
    public static YogObjectInstance local(String provider, Object value, Set<String> views) {
        var store = YogObjectStore.existing();
        if (store == null || !store.isProvider(provider) || value == null || views == null
                || views.isEmpty() || views.stream().anyMatch(v -> v == null || v.isEmpty())) return null;
        return local(store, provider, value, views);
    }

    static YogObjectInstance local(YogObjectStore store, String provider, Object value, Set<String> views) {
        return new YogObjectInstance(provider, store, value, Set.copyOf(views), null);
    }

    private static YogObjectInstance remote(String provider, YogRemoteObjectLease root) {
        return new YogObjectInstance(provider, null, null, Set.of(), root);
    }

    public static YogObjectInstance receiveArgument(ObjectArgument argument, String contract) {
        if (argument == null || argument.provider() == null
                || !argument.provider().matches("[a-z0-9_.-]+")
                || argument.reference() == null || contract == null || contract.isEmpty()
                || !contract.equals(argument.reference().contract())) return null;
        YogObjectStore local = YogObjectStore.existing();
        if (local != null && local.isProvider(argument.provider()))
            return local.receive(argument.reference());
        var retained = YogRemoteObjectLease.retainArgument(argument, contract);
        return retained == null ? null : remote(argument.provider(), retained);
    }

    public boolean isLocal() { return store != null; }

    /** A local cast preserves value identity; a remote cast caches a view. */
    private YogRemoteObjectLease view(String contract) {
        if (root == null || contract == null || contract.isEmpty()) return null;
        var reference = root.reference();
        if (reference == null) return null;
        if (reference.contract().equals(contract)) return root;
        synchronized (views) {
            var cached = views.get(contract);
            if (cached != null && cached.reference() != null) return cached;
        }
        var retained = root.retainView(provider, contract);
        if (retained == null) return null;
        YogRemoteObjectLease chosen;
        synchronized (views) {
            chosen = views.get(contract);
            if (chosen == null || chosen.reference() == null) {
                views.put(contract, retained);
                return retained;
            }
        }
        // Never call a provider under the cache lock.
        retained.close();
        return chosen;
    }

    public boolean supportsView(String contract) {
        return contract != null && (isLocal() ? store.isProvider(provider) && allowed.contains(contract) : view(contract) != null);
    }

    public boolean sameInstance(YogObjectInstance other) {
        if (other == null || !provider.equals(other.provider)) return false;
        if (isLocal() && other.isLocal()) return store == other.store && value == other.value;
        if (isLocal()) return store.owns(other.root.reference(), value);
        if (other.isLocal()) return other.sameInstance(this);
        ObjectLease a = root.reference(), b = other.root.reference();
        return a != null && b != null && a.space() == b.space() && a.object() == b.object();
    }

    /** Generated local dispatch is a typed call, not a byte codec or host reentry. */
    public <T, R> R withLocal(String contract, Class<T> implementation, Function<T, R> invoke) {
        if (!isLocal() || !supportsView(contract) || !implementation.isInstance(value)) return null;
        return invoke.apply(implementation.cast(value));
    }

    public YogMessage callRemote(String contract, String signature, Consumer<YogFrame.Packer> encode) {
        var lease = view(contract);
        return lease == null ? YogMessage.of(YogBus.NO_HANDLER) : lease.callMethod(provider, signature, encode);
    }

    /** Pin the sender's exact view; the receiver obtains its own authority. */
    public Argument argument(String contract) {
        if (isLocal()) {
            if (!supportsView(contract)) return null;
            var reference = store.publishViews(contract, value, allowed.toArray(String[]::new));
            return reference == null ? null : new Argument(new ObjectArgument(provider, reference), store, null);
        }
        var lease = view(contract);
        var reference = lease == null ? null : lease.reference();
        return reference == null ? null : new Argument(new ObjectArgument(provider, reference), null, lease);
    }

    public static final class Argument implements AutoCloseable {
        private final ObjectArgument argument;
        private YogObjectStore local;
        private YogRemoteObjectLease pin;

        private Argument(ObjectArgument argument, YogObjectStore local, YogRemoteObjectLease pin) {
            this.argument = argument;
            this.local = local;
            this.pin = pin;
        }

        public synchronized ObjectArgument wire() {
            return local != null || (pin != null && pin.reference() != null) ? argument : null;
        }

        @Override public void close() {
            YogObjectStore release;
            synchronized (this) {
                release = local;
                local = null;
                pin = null;
            }
            if (release != null) release.release(argument.reference());
        }
    }
}
