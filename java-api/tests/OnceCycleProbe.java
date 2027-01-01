package dev.yog;

import dev.yog.script.Once;
import dev.yog.script.Shared;
import dev.yog.script.Type;
import dev.yog.script.dependencyinjection.ContainerBuilder;
import dev.yog.script.dependencyinjection.Lifetime;
import dev.yog.script.dependencyinjection.Scope;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;
import java.util.concurrent.locks.LockSupport;

/** Real runtime and DI cold-path races, not simulated lock ordering. */
public final class OnceCycleProbe {
    private static void require(boolean condition, String reason) {
        if (!condition) throw new AssertionError(reason);
    }

    private static void await(CountDownLatch latch) {
        try {
            require(latch.await(5, TimeUnit.SECONDS), "activation timed out");
        } catch (InterruptedException error) {
            throw new AssertionError(error);
        }
    }

    private static void overlap(CountDownLatch entered) {
        entered.countDown();
        await(entered);
    }

    private static Thread start(Runnable task, AtomicReference<Throwable> unexpected) {
        Thread thread = new Thread(() -> {
            try {
                task.run();
            } catch (Throwable failure) {
                unexpected.compareAndSet(null, failure);
            }
        });
        thread.setDaemon(true);
        thread.start();
        return thread;
    }

    private static void join(Thread thread) throws InterruptedException {
        thread.join(5000);
        require(!thread.isAlive(), "activation deadlocked");
    }

    private static void waitUntilBlocked(Thread thread) {
        long end = System.nanoTime() + TimeUnit.SECONDS.toNanos(5);
        while (thread.getState() != Thread.State.WAITING
                && thread.getState() != Thread.State.BLOCKED) {
            require(thread.isAlive() && System.nanoTime() < end, "waiter did not block");
            LockSupport.parkNanos(100_000);
        }
    }

    private static void noUnexpected(AtomicReference<Throwable> unexpected) {
        if (unexpected.get() != null) throw new AssertionError(unexpected.get());
    }

    private static void crossThreadCycle() throws InterruptedException {
        Once<Integer> a = new Once<>(), b = new Once<>();
        CountDownLatch entered = new CountDownLatch(2);
        AtomicInteger rejected = new AtomicInteger();
        AtomicReference<Throwable> unexpected = new AtomicReference<>();
        Thread first = start(() -> {
            try {
                a.GetOrInit(() -> { overlap(entered); return b.GetOrInit(() -> 7); });
            } catch (IllegalStateException cycle) {
                require(cycle.getMessage().contains("recursive Once"), "wrong failure");
                rejected.incrementAndGet();
            }
        }, unexpected);
        Thread second = start(() -> {
            try {
                b.GetOrInit(() -> { overlap(entered); return a.GetOrInit(() -> 9); });
            } catch (IllegalStateException cycle) {
                require(cycle.getMessage().contains("recursive Once"), "wrong failure");
                rejected.incrementAndGet();
            }
        }, unexpected);
        join(first); join(second);
        noUnexpected(unexpected);
        require(rejected.get() == 1, "exactly one circular wait must fail");
        require(a.IsSet() && b.IsSet() && a.Get().equals(b.Get()), "surviving factory must recover");
    }

    private static void publicationAndRetry() throws InterruptedException {
        Once<Integer> once = new Once<>();
        AtomicReference<Throwable> unexpected = new AtomicReference<>();
        CountDownLatch entered = new CountDownLatch(1), release = new CountDownLatch(1);
        Thread factory = start(() -> {
            try {
                once.GetOrInit(() -> {
                    entered.countDown(); await(release);
                    throw new IllegalStateException("factory failed");
                });
                throw new AssertionError("failed factory returned");
            } catch (IllegalStateException error) {
                require(error.getMessage().equals("factory failed"), "wrong failure");
            }
        }, unexpected);
        await(entered);
        AtomicBoolean assigned = new AtomicBoolean(), interrupted = new AtomicBoolean();
        Thread setter = start(() -> {
            assigned.set(once.TrySet(42));
            interrupted.set(Thread.currentThread().isInterrupted());
        }, unexpected);
        waitUntilBlocked(setter);
        setter.interrupt();
        release.countDown();
        join(factory); join(setter);
        noUnexpected(unexpected);
        require(assigned.get() && interrupted.get() && once.Get() == 42, "retry or interruption was lost");
        require(!once.TrySet(50) && once.GetOrInit(() -> 50) == 42, "published value changed");

        Once<String> unset = new Once<>();
        require(unset.Get() == null && !unset.IsSet(), "initial state");
        require(unset.GetOrInit(() -> {
            require(!unset.TrySet("wrong"), "recursive TrySet took reservation");
            return null;
        }) == null && unset.IsSet(), "null is a successful publication");
        require(!unset.TrySet("wrong"), "null overwritten");
        Once<Integer> recursive = new Once<>();
        try {
            recursive.GetOrInit(() -> recursive.GetOrInit(() -> 1));
            throw new AssertionError("same-thread recursion accepted");
        } catch (IllegalStateException expected) {
            require(!recursive.IsSet() && recursive.GetOrInit(() -> 9) == 9, "recursive failure was cached");
        }
    }

    private static void contendedSuccess() throws InterruptedException {
        Once<Integer> once = new Once<>();
        AtomicInteger factories = new AtomicInteger();
        AtomicReference<Throwable> unexpected = new AtomicReference<>();
        CountDownLatch entered = new CountDownLatch(1), release = new CountDownLatch(1);
        Thread[] threads = new Thread[8];
        for (int i = 0; i < threads.length; i++) {
            threads[i] = start(() -> {
                int value = once.GetOrInit(() -> {
                    factories.incrementAndGet(); entered.countDown(); await(release); return 17;
                });
                require(value == 17, "different cached value");
            }, unexpected);
        }
        await(entered);
        release.countDown();
        for (Thread thread : threads) join(thread);
        noUnexpected(unexpected);
        require(factories.get() == 1, "duplicate initialization");
    }

    private static void diCycle() throws InterruptedException {
        Type service = Type.Of(dev.yog.script.host.Int32.class);
        Type left = Type.Of(dev.yog.script.host.String.class);
        Type right = Type.Of(dev.yog.script.host.Int64.class);
        AtomicReference<Scope> current = new AtomicReference<>();
        AtomicInteger leftCalls = new AtomicInteger(), rightCalls = new AtomicInteger();
        AtomicInteger rejected = new AtomicInteger();
        CountDownLatch both = new CountDownLatch(2);
        ContainerBuilder builder = new ContainerBuilder();
        // Declared dependencies are validated before activation. A user
        // closure may still capture a scope from outside that graph.
        builder.<Integer, String>RegisterKeyed(service, left, Lifetime.Scoped, () -> {
            if (leftCalls.incrementAndGet() != 1) return new Shared<>(71);
            overlap(both);
            return current.get().<Integer, Long>ResolveKeyed(service, right);
        });
        builder.<Integer, Long>RegisterKeyed(service, right, Lifetime.Scoped, () -> {
            if (rightCalls.incrementAndGet() != 1) return new Shared<>(73);
            overlap(both);
            return current.get().<Integer, String>ResolveKeyed(service, left);
        });
        var root = builder.Build();
        Scope scope = root.CreateScope();
        current.set(scope);
        AtomicReference<Throwable> unexpected = new AtomicReference<>();
        Thread a = start(() -> {
            try { scope.<Integer, String>ResolveKeyed(service, left); }
            catch (IllegalStateException expected) { rejected.incrementAndGet(); }
        }, unexpected);
        Thread b = start(() -> {
            try { scope.<Integer, Long>ResolveKeyed(service, right); }
            catch (IllegalStateException expected) { rejected.incrementAndGet(); }
        }, unexpected);
        join(a); join(b);
        noUnexpected(unexpected);
        require(rejected.get() == 1, "DI cycle did not reject exactly one activation");
        var one = scope.<Integer, String>ResolveKeyed(service, left);
        var two = scope.<Integer, Long>ResolveKeyed(service, right);
        require(Shared.Same(one, two), "DI retry did not retain the successful shared owner");
        scope.Dispose(); root.Dispose();
    }

    public static void main(String[] args) throws InterruptedException {
        for (int round = 0; round < 100; round++) crossThreadCycle();
        publicationAndRetry();
        for (int round = 0; round < 20; round++) contendedSuccess();
        diCycle();
        System.out.println("PASS: 100 wait cycles, 160 concurrent reads, retry, interruption, null and real DI scope");
    }
}
