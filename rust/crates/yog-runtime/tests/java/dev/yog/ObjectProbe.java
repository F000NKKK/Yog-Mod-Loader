package dev.yog;

import dev.yog.api.YogObjectStore;
import dev.yog.api.YogObjectInstance;
import dev.yog.api.YogRemoteObjectLease;
import dev.yog.bus.YogTypes.ObjectLease;
import dev.yog.bus.YogTypes.ObjectArgument;
import dev.yog.data.YogFrame;
import java.util.List;

/** A generic provider, reached by actual native bus frames. */
public final class ObjectProbe {
    private static final String CONTRACT = "System.Collections.IEnumerator<Probe.Row>";
    private static final String VIEW = "Probe.IReader<Probe.Row>";
    private static final String MEMBER = "Next(i64):Probe.Row?";
    private static final String READY = "Ready():bool";
    private static Object owner;
    private static Object argumentConsumer;
    private static YogRemoteObjectLease receivedArgument;

    private record Row(String name, long value) {}
    private interface Cursor<T> { T next(); }
    private static final class Rows implements Cursor<Row> {
        private final java.util.Iterator<Row> rows = List.of(
                new Row("first", Long.MIN_VALUE), new Row("second", Long.MAX_VALUE)).iterator();
        public synchronized Row next() { return rows.hasNext() ? rows.next() : null; }
    }

    public static void register() {
        if (!"test:object/member/492ed0a0d18fd0b43c543e/47657428693634293a543f".equals(
                YogObjectStore.methodAddress("test", "I.Ряд<T>", "Get(i64):T?")))
            throw new AssertionError("method address must match native UTF-8 bytes");
        if (YogObjectStore.methodAddress("test", "I.\ud800", "M()") != null)
            throw new AssertionError("invalid UTF-16 accepted");
        owner = new Object();
        Generations.within(owner, () -> {
            YogObjectStore objects = YogObjectStore.current();
            Rows rows = new Rows();
            if (!YogBus.provide(YogBus.resolve("test:object/open"), (in, out) -> {
                ObjectLease reference = objects.publishViews(CONTRACT, rows, VIEW);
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
            if (!YogObjectStore.provideLifetime("test")) throw new AssertionError("lifetime not registered");
            if (YogObjectStore.provideLifetime("test")) throw new AssertionError("duplicate lifetime registered");
            for (String contract : List.of(CONTRACT, VIEW)) {
                if (!YogObjectStore.provideMethod("test", contract, MEMBER, Rows.class,
                        YogFrame.Unpacker::getI, (instance, delta) -> {
                            if (delta == -1) throw new IllegalStateException("intentional method failure");
                            Row row = instance.next();
                            return row == null ? null : new Row(row.name(), row.value() + delta);
                        }, (p, row) -> {
                            p.putBool(row != null);
                            if (row != null) {
                                int at = p.begin();
                                p.putStr(row.name());
                                p.putI(row.value());
                                p.end(at);
                            }
                        })) throw new AssertionError("next not registered");
                if (!YogObjectStore.provideMethod("test", contract, READY, Rows.class,
                        u -> null, (instance, ignored) -> true, YogFrame.Packer::putBool))
                    throw new AssertionError("ready not registered");
            }
            return null;
        });
    }

    public static void registerArgumentConsumer() {
        argumentConsumer = new Object();
        Generations.within(argumentConsumer, () -> {
            if (!YogBus.provide(YogBus.resolve("test:object/accept-argument"), (in, out) -> {
                var argument = ObjectArgument.fromFrame(in);
                var received = YogRemoteObjectLease.retainArgument(argument, CONTRACT);
                var reply = out.frame();
                reply.putBool(received != null);
                if (received != null) {
                    if (receivedArgument != null) receivedArgument.close();
                    receivedArgument = received;
                    received.reference().pack(reply);
                }
                return YogBus.OK;
            })) throw new AssertionError("argument route not registered");
            return null;
        });
    }

    public static void checkArgument() {
        var received = receivedArgument;
        if (received == null || !received.callMethod("test", READY, p -> {}).ok())
            throw new AssertionError("independent recipient lost caller's object");
        Generations.retire(argumentConsumer);
        if (received.reference() != null) throw new AssertionError("recipient did not release its lease");
        receivedArgument = null;
    }

    public static void instanceOwnership() {
        Object consumer = new Object();
        Object recipient = new Object();
        Rows rows = new Rows();
        Generations.within(owner, () -> {
            var store = YogObjectStore.current();
            var full = store.publishViews(CONTRACT, rows, VIEW);
            var narrow = store.publish(VIEW, rows);
            var fullArg = new ObjectArgument("test", full);
            var narrowArg = new ObjectArgument("test", narrow);
            var authored = YogObjectInstance.local("test", rows, java.util.Set.of(CONTRACT, VIEW));
            var local = YogObjectInstance.receiveArgument(fullArg, CONTRACT);
            var limited = YogObjectInstance.receiveArgument(narrowArg, VIEW);
            if (authored == null || local == null || limited == null || !local.isLocal()
                    || !local.sameInstance(authored) || !local.sameInstance(limited)
                    || !local.supportsView(VIEW) || limited.supportsView(CONTRACT)
                    || limited.argument(CONTRACT) != null)
                throw new AssertionError("local identity or view authority lost");
            if (YogObjectInstance.receiveArgument(narrowArg, CONTRACT) != null
                    || YogObjectInstance.receiveArgument(new ObjectArgument("test",
                        new ObjectLease(narrow.space(), narrow.object(), narrow.lease(), CONTRACT)), CONTRACT) != null)
                throw new AssertionError("forged view accepted");
            if (local.withLocal(CONTRACT, Rows.class, instance -> instance) != rows)
                throw new AssertionError("local instance was copied");
            try (var outbound = local.argument(CONTRACT)) {
                if (outbound == null) throw new AssertionError("local argument unavailable");
                var remote = Generations.within(consumer,
                        () -> YogObjectInstance.receiveArgument(outbound.wire(), CONTRACT));
                if (remote == null || remote.isLocal() || !remote.sameInstance(local)
                        || !remote.supportsView(VIEW) || remote.supportsView("Probe.Other"))
                    throw new AssertionError("remote owner identity or views");
                var originalArgument = outbound.wire();
                outbound.close();
                if (outbound.wire() != null || YogObjectInstance.receiveArgument(originalArgument, CONTRACT) != null)
                    throw new AssertionError("closed sender argument remains admitted");
                Row localRow = local.withLocal(CONTRACT, Rows.class, Rows::next);
                if (localRow == null || !"first".equals(localRow.name()))
                    throw new AssertionError("local state lost");
                var next = remote.callRemote(VIEW, MEMBER, p -> p.putI(0));
                if (!next.ok()) throw new AssertionError("remote state call failed");
                var decoded = next.frame();
                if (!decoded.getBool()) throw new AssertionError("remote did not see local state");
                int end = decoded.begin();
                if (!"second".equals(decoded.getStr()) || decoded.getI() != Long.MAX_VALUE)
                    throw new AssertionError("local and remote own different state");
                decoded.leave(end);
                decoded.finish();
                try (var first = remote.argument(VIEW); var second = remote.argument(VIEW)) {
                    if (first == null || second == null || !first.wire().equals(second.wire()))
                        throw new AssertionError("view cache allocated twice");
                    var forwarded = Generations.within(recipient,
                            () -> YogObjectInstance.receiveArgument(first.wire(), VIEW));
                    if (forwarded == null || !forwarded.sameInstance(remote))
                        throw new AssertionError("forwarding changed identity");
                    Generations.retire(consumer);
                    if (first.wire() != null || !forwarded.callRemote(VIEW, READY, ignored -> {}).ok())
                        throw new AssertionError("retirement invalidated independent receiver");
                    Generations.retire(recipient);
                    if (forwarded.callRemote(VIEW, READY, ignored -> {}).status() != YogBus.NO_HANDLER)
                        throw new AssertionError("retired instance callable");
                }
            }
            if (!store.release(full) || !store.release(narrow)
                    || YogObjectInstance.receiveArgument(fullArg, CONTRACT) != null)
                throw new AssertionError("expired local authority accepted");
            if (local.withLocal(CONTRACT, Rows.class, instance -> instance) != rows)
                throw new AssertionError("admitted owner lost local instance");
            return null;
        });
    }

    public static void consumerLifetime() {
        Object consumer = new Object();
        final String release = "test" + YogNames.Sep.NAMESPACE + YogNames.ObjectLease.RELEASE;
        ObjectLease a = ObjectLease.fromFrame(YogBus.call(YogBus.resolve("test:object/open"), new byte[0]));
        ObjectLease b = ObjectLease.fromFrame(YogBus.call(YogBus.resolve("test:object/view"), new byte[0]));
        // These are independently owned remote leases, even though both
        // views share the same provider object.
        YogRemoteObjectLease first = Generations.within(consumer, () -> YogRemoteObjectLease.adoptProvider("test", a));
        YogRemoteObjectLease alias = Generations.within(consumer, () -> YogRemoteObjectLease.adoptProvider("test", a));
        YogRemoteObjectLease second = Generations.within(consumer, () -> YogRemoteObjectLease.adoptProvider("test", b));
        if (first == null || alias != first || second == null || second == first)
            throw new AssertionError("consumer alias identity");
        if (a.object() != b.object() || a.lease() == b.lease()) throw new AssertionError("provider identity");
        YogRemoteObjectLease cast = first.retainView("test", VIEW);
        if (cast == null || cast.reference().object() != a.object()
                || cast.reference().lease() == a.lease() || !VIEW.equals(cast.reference().contract()))
            throw new AssertionError("cast did not preserve object identity");
        if (Generations.within(consumer, () -> second.retainView("test", CONTRACT)) != null
                || Generations.within(consumer, () -> first.retainView("test", "Probe.Other")) != null
                || Generations.within(consumer, () -> first.retainView("other", VIEW)) != null)
            throw new AssertionError("view escalated past declared permissions");
        YogMessage ready = cast.callMethod("test", READY, p -> {});
        if (!ready.ok() || !ready.frame().getBool()) throw new AssertionError("method not callable");
        if (first.callMethod("other", READY, p -> {}).status() != YogBus.NO_HANDLER)
            throw new AssertionError("wrong provider");
        YogMessage next = cast.callMethod("test", MEMBER, p -> p.putI(2));
        if (!next.ok()) throw new AssertionError("typed argument call failed");
        var u = next.frame();
        if (!u.getBool()) throw new AssertionError("missing row");
        int end = u.begin();
        if (!"second".equals(u.getStr()) || u.getI() != Long.MIN_VALUE + 1)
            throw new AssertionError("wrong row or argument");
        u.leave(end);
        u.finish();
        next = first.callMethod("test", MEMBER, p -> p.putI(0));
        if (!next.ok() || next.frame().getBool()) throw new AssertionError("nullable result lost");
        YogRemoteObjectLease pending = first.retainView("test", VIEW);
        if (pending == null) throw new AssertionError("pending view not acquired");
        ObjectLease pendingReference = pending.reference();
        first.close();
        first.close();
        if (cast.reference() == null || !cast.callMethod("test", READY, p -> {}).ok())
            throw new AssertionError("independent view was closed");
        YogRemoteObjectLease restored = cast.retainView("test", CONTRACT);
        if (restored == null || restored.reference().object() != a.object())
            throw new AssertionError("view lost original contract");
        cast.close();
        if (!restored.callMethod("test", READY, p -> {}).ok())
            throw new AssertionError("restored contract was closed");
        restored.close();
        if (first.callMethod("test", READY, p -> {}).status() != YogBus.NO_HANDLER)
            throw new AssertionError("closed receiver callable");
        if (alias.reference() != null || second.reference() == null) throw new AssertionError("alias closure");
        YogMessage removed = YogBus.call(YogBus.resolve(release), a.packedFrame());
        if (!removed.ok() || removed.frame().getBool()) throw new AssertionError("first lease still live");
        Generations.retire(consumer);
        if (second.reference() != null || pending.reference() != null)
            throw new AssertionError("consumer retirement");
        removed = YogBus.call(YogBus.resolve(release), pendingReference.packedFrame());
        if (!removed.ok() || removed.frame().getBool()) throw new AssertionError("pending view still live");
        removed = YogBus.call(YogBus.resolve(release), b.packedFrame());
        if (!removed.ok() || removed.frame().getBool()) throw new AssertionError("second lease still live");
        second.close();
        ObjectLease late = ObjectLease.fromFrame(YogBus.call(YogBus.resolve("test:object/open"), new byte[0]));
        if (Generations.within(consumer, () -> YogRemoteObjectLease.adoptProvider("test", late)) != null)
            throw new AssertionError("retired consumer reopened");
        removed = YogBus.call(YogBus.resolve(release), late.packedFrame());
        if (!removed.ok() || removed.frame().getBool()) throw new AssertionError("late lease leaked");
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
