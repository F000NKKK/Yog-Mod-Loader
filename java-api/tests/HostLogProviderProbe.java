package dev.yog;

import dev.yog.script.TimeSpan;
import dev.yog.script.logging.LogLevel;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import org.slf4j.Logger;

/** Real provider, real Yog scheduler and a deliberately stalled SLF4J target. */
public final class HostLogProviderProbe {
    public static void main(String[] args) throws Exception {
        verify(1);
        verify(2);
    }

    private static void verify(int batchSize) throws Exception {
        var entered = new CountDownLatch(1);
        var release = new CountDownLatch(1);
        var calls = new ArrayList<String>();
        var causes = new ArrayList<Throwable>();
        var writerThreads = new ArrayList<Thread>();
        Thread caller = Thread.currentThread();
        Logger target = (Logger) Proxy.newProxyInstance(Logger.class.getClassLoader(),
            new Class<?>[] { Logger.class }, (proxy, method, values) -> {
                if (method.getName().startsWith("is")) return true;
                if (method.getName().equals("getName")) return "Yog";
                if (values[0].equals("first")) {
                    entered.countDown();
                    if (!release.await(5, TimeUnit.SECONDS)) throw new IllegalStateException("target blocked");
                }
                calls.add(method.getName() + ":" + values[0]);
                causes.add((Throwable) values[1]);
                writerThreads.add(Thread.currentThread());
                return null;
            });
        HostLogProvider provider = new HostLogProvider(target, 3, batchSize);
        if (!provider.FlushAsync().Wait(TimeSpan.FromSeconds(5))) throw new AssertionError("initial flush");
        provider.publish(LogLevel.Information, "first", null);
        if (!entered.await(5, TimeUnit.SECONDS)) throw new AssertionError("no asynchronous writer");
        var cause = new IllegalStateException("test cause");
        provider.publish(LogLevel.Warning, "second", null);
        provider.publish(LogLevel.Error, "third", cause);
        provider.publish(LogLevel.Information, "dropped", null);
        if (provider.DroppedCount() != 1) throw new AssertionError("queue bound");
        if (!calls.isEmpty()) throw new AssertionError("producer performed I/O");
        release.countDown();
        if (!provider.FlushAsync().Wait(TimeSpan.FromSeconds(5))) throw new AssertionError("flush");
        if (!calls.equals(List.of("info:first", "warn:second", "error:third")))
            throw new AssertionError(calls);
        if (causes.get(2) != cause) throw new AssertionError("exception identity lost");
        for (Thread writer : writerThreads) if (writer == caller) throw new AssertionError("producer thread");
        if (!provider.DisposeAsync().Wait(TimeSpan.FromSeconds(5))) throw new AssertionError("dispose");
        provider.publish(LogLevel.Error, "after close", null);
        if (calls.size() != 3) throw new AssertionError("closed queue accepted");
        System.out.println("PASS: nonblocking producer, one ordered drain, bounded admission, original Throwable and closure");
    }
}
