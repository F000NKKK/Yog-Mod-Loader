import dev.yog.script.YsPanic;
import dev.yog.script.threading.Countdown;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

/** Direct JVM runtime regression; run against the API classes. */
public final class CountdownProbe {
    public static void main(String[] args) throws InterruptedException {
        rejects(() -> new Countdown(-1));
        var zero = new Countdown(0);
        check(zero.IsSet() && zero.WaitAsync().IsCompleted());
        rejects(() -> zero.AddCount(1));
        rejects(() -> zero.Signal(1));
        var countdown = new Countdown(Integer.MAX_VALUE);
        rejects(() -> countdown.AddCount(1));
        check(countdown.CurrentCount() == Integer.MAX_VALUE);
        check(!countdown.Signal(Integer.MAX_VALUE - 2));
        rejects(() -> countdown.AddCount(-1));
        rejects(() -> countdown.AddCount(0));
        rejects(() -> countdown.Signal(0));
        rejects(() -> countdown.Signal(-1));
        rejects(() -> countdown.Signal(3));
        countdown.AddCount();
        check(countdown.CurrentCount() == 3);
        var task = countdown.WaitAsync();
        check(task == countdown.WaitAsync());
        check(!countdown.Signal(2) && !task.IsCompleted());
        check(countdown.Signal() && task.IsCompleted() && countdown.IsSet());
        check(countdown.CurrentCount() == 0);

        var parallel = new Countdown(32);
        var gate = new CountDownLatch(1);
        var ready = new CountDownLatch(32);
        var winners = new AtomicInteger();
        var error = new AtomicReference<Throwable>();
        var threads = new Thread[32];
        for (int i = 0; i < threads.length; i++) {
            threads[i] = new Thread(() -> {
                try {
                    ready.countDown();
                    gate.await();
                    if (parallel.Signal()) {
                        winners.incrementAndGet();
                    }
                } catch (Throwable ex) {
                    error.compareAndSet(null, ex);
                }
            });
            threads[i].start();
        }
        ready.await();
        gate.countDown();
        for (var thread : threads) thread.join();
        check(error.get() == null && winners.get() == 1);
        check(parallel.CurrentCount() == 0 && parallel.WaitAsync().IsCompleted());
        System.out.println("CountdownProbe passed");
    }

    private static void rejects(Runnable action) {
        try {
            action.run();
            throw new AssertionError("Invalid count accepted");
        } catch (YsPanic expected) {
            // Expected domain fault.
        }
    }

    private static void check(boolean ok) {
        if (!ok) throw new AssertionError("Countdown invariant violated");
    }
}
