import dev.yog.script.collections.concurrent.ConcurrentDictionary;
import dev.yog.script.collections.concurrent.ConcurrentQueue;
import java.util.Objects;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

/** Nullable generic values keep the same identity and presence rules under contention. */
public final class NullableConcurrentCollectionsProbe {
    public static void main(String[] args) throws InterruptedException {
        queue();
        dictionary();
        contention();
        concurrentDrain();
        System.out.println("PASS: nullable concurrent collections, 16,384 FIFO values, 8,000 atomic updates, 8,192 concurrent removals");
    }

    private static void queue() {
        var queue = new ConcurrentQueue<Object>();
        Object marker = new Object();
        queue.Enqueue(null);
        queue.Enqueue(marker);
        check(queue.Count() == 2 && queue.TryPeek() == null);
        check(queue.TryDequeue() == null && queue.Count() == 1);
        check(queue.TryPeek() == marker && queue.TryDequeue() == marker);
        check(queue.IsEmpty() && queue.TryDequeue() == null);
        for (int i = 0; i < 16_384; i++) queue.Enqueue(i % 3 == 0 ? null : i);
        for (int i = 0; i < 16_384; i++) {
            check(Objects.equals(queue.TryDequeue(), i % 3 == 0 ? null : i));
        }
        check(queue.IsEmpty());
    }

    private static void dictionary() {
        var map = new ConcurrentDictionary<String, Object>();
        Object marker = new Object();
        check(map.TryAdd("key", null));
        check(map.ContainsKey("key") && map.Count() == 1);
        check(map.TryGetValue("key") == null && !map.TryAdd("key", marker));
        check(map.GetOrAdd("key", k -> { throw new AssertionError("present null"); }) == null);
        check(map.AddOrUpdate("key", k -> { throw new AssertionError("present null"); },
                (k, old) -> { check(old == null); return marker; }) == marker);
        check(map.TryGetValue("key") == marker);
        check(map.AddOrUpdate("key", k -> marker, (k, old) -> null) == null);
        check(map.ContainsKey("key") && map.Values().Contains(null));
        check(map.TryRemove("key") == null && !map.ContainsKey("key"));
        check(map.GetOrAdd("key", k -> null) == null && map.ContainsKey("key"));
        map.Set("key", marker);
        check(map.TryRemove("key") == marker);
        map.Set("key", null);
        check(map.TryRemove("key") == null && map.IsEmpty());
        map.Set("key", null);
        map.Clear();
        check(map.IsEmpty());
        try {
            map.TryAdd(null, marker);
            throw new AssertionError("null key must remain invalid");
        } catch (NullPointerException expected) {
            // The key contract is unchanged.
        }
    }

    private static void contention() throws InterruptedException {
        var map = new ConcurrentDictionary<String, Integer>();
        var queue = new ConcurrentQueue<Integer>();
        var factories = new AtomicInteger();
        var updates = new AtomicInteger();
        var failure = new AtomicReference<Throwable>();
        var start = new CountDownLatch(1);
        Thread[] workers = new Thread[8];
        for (int t = 0; t < workers.length; t++) {
            workers[t] = new Thread(() -> {
                try {
                    start.await();
                    check(map.GetOrAdd("shared", key -> {
                        factories.incrementAndGet();
                        return null;
                    }) == null);
                    for (int i = 0; i < 1000; i++) {
                        map.AddOrUpdate("shared", key -> { throw new AssertionError("missing"); },
                                (key, old) -> { check(old == null); updates.incrementAndGet(); return null; });
                        queue.Enqueue(null);
                    }
                } catch (Throwable error) {
                    failure.compareAndSet(null, error);
                }
            });
            workers[t].start();
        }
        start.countDown();
        for (Thread worker : workers) worker.join();
        if (failure.get() != null) throw new AssertionError(failure.get());
        check(factories.get() == 1 && updates.get() == 8000);
        check(map.ContainsKey("shared") && map.Count() == 1 && map.TryGetValue("shared") == null);
        check(queue.Count() == 8000);
        for (int i = 0; i < 8000; i++) check(queue.TryDequeue() == null);
        check(queue.IsEmpty());
    }

    private static void concurrentDrain() throws InterruptedException {
        var queue = new ConcurrentQueue<Integer>();
        int size = 8192;
        for (int i = 0; i < size; i++) queue.Enqueue(i % 2 == 0 ? null : i);
        var seen = java.util.concurrent.ConcurrentHashMap.<Integer>newKeySet();
        var nulls = new AtomicInteger();
        var failure = new AtomicReference<Throwable>();
        var start = new CountDownLatch(1);
        Thread[] workers = new Thread[8];
        for (int t = 0; t < workers.length; t++) {
            workers[t] = new Thread(() -> {
                try {
                    start.await();
                    for (int i = 0; i < size / workers.length; i++) {
                        Integer value = queue.TryDequeue();
                        if (value == null) nulls.incrementAndGet();
                        else check(value % 2 == 1 && seen.add(value));
                    }
                } catch (Throwable error) {
                    failure.compareAndSet(null, error);
                }
            });
            workers[t].start();
        }
        start.countDown();
        for (Thread worker : workers) worker.join();
        if (failure.get() != null) throw new AssertionError(failure.get());
        check(queue.IsEmpty() && nulls.get() == size / 2 && seen.size() == size / 2);
    }

    private static void check(boolean condition) {
        if (!condition) throw new AssertionError("nullable collection contract");
    }
}
