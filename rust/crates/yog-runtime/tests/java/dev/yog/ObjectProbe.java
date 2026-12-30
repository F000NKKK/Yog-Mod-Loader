package dev.yog;

import dev.yog.api.YogObjectStore;
import dev.yog.bus.YogTypes.ObjectLease;
import dev.yog.data.YogFrame;
import java.util.List;

/** A generic provider, reached by actual native bus frames. */
public final class ObjectProbe {
    private static final String CONTRACT = "System.Collections.IEnumerator<Probe.Row>";
    private static final String VIEW = "Probe.IReader<Probe.Row>";
    private static Object owner;

    private record Row(String name, long value) {}
    private interface Cursor<T> { T next(); }
    private static final class Rows implements Cursor<Row> {
        private final java.util.Iterator<Row> rows = List.of(
                new Row("first", Long.MIN_VALUE), new Row("second", Long.MAX_VALUE)).iterator();
        public synchronized Row next() { return rows.hasNext() ? rows.next() : null; }
    }

    public static void register() {
        owner = new Object();
        Generations.within(owner, () -> {
            YogObjectStore objects = YogObjectStore.current();
            Rows rows = new Rows();
            if (!YogBus.provide(YogBus.resolve("test:object/open"), (in, out) -> {
                ObjectLease reference = objects.publish(CONTRACT, rows);
                if (reference == null) return YogBus.FAILED;
                reference.pack(out.frame());
                return YogBus.OK;
            })) throw new AssertionError("open not registered");
            if (!YogBus.provide(YogBus.resolve("test:object/view"), (in, out) -> {
                ObjectLease reference = objects.publish(VIEW, rows);
                if (reference == null) return YogBus.FAILED;
                reference.pack(out.frame());
                return YogBus.OK;
            })) throw new AssertionError("view not registered");
            if (!YogBus.provide(YogBus.resolve("test:object/retain"), (in, out) -> {
                ObjectLease reference = objects.retain(ObjectLease.fromFrame(in));
                if (reference == null) return YogBus.BAD_PAYLOAD;
                reference.pack(out.frame());
                return YogBus.OK;
            })) throw new AssertionError("retain not registered");
            for (String contract : List.of(CONTRACT, VIEW)) {
                String address = contract.equals(CONTRACT) ? "test:object/next" : "test:object/next-view";
                if (!YogBus.provide(YogBus.resolve(address), (in, out) -> {
                    Row row = objects.with(ObjectLease.fromFrame(in), contract, Rows.class, Rows::next);
                    if (row == null) return YogBus.NO_HANDLER;
                    YogFrame.Packer p = out.frame();
                    int at = p.begin();
                    p.putStr(row.name());
                    p.putI(row.value());
                    p.end(at);
                    return YogBus.OK;
                })) throw new AssertionError("next not registered");
            }
            if (!YogBus.provide(YogBus.resolve("test:object/release"), (in, out) -> {
                out.frame().putBool(objects.release(ObjectLease.fromFrame(in)));
                return YogBus.OK;
            })) throw new AssertionError("release not registered");
            return null;
        });
    }

    public static void retire() {
        var old = owner;
        YogObjectStore objects = Generations.within(old, YogObjectStore::current);
        Generations.retire(old);
        if (objects.publish(CONTRACT, new Rows()) != null) {
            throw new AssertionError("retired provider reopened");
        }
        Generations.within(old, () -> {
            try {
                YogObjectStore.current();
                throw new AssertionError("retired generation acquired a new store");
            } catch (IllegalStateException expected) {
                return null;
            }
        });
    }
}
