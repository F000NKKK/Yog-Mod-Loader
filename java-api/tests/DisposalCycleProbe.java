import dev.yog.script.Func1;
import dev.yog.script.IAsyncDisposable;
import dev.yog.script.collections.generic.List;
import dev.yog.script.dependencyinjection.ScopeLifetime;
import dev.yog.script.logging.ILogger;
import dev.yog.script.logging.ILoggerProvider;
import dev.yog.script.logging.LoggerFactory;
import dev.yog.script.logging.NullLogger;
import dev.yog.script.threading.tasks.Task;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;

/** Real DI/Logging lifetimes must reject a cyclic asynchronous callback. */
public final class DisposalCycleProbe {
    private static void require(boolean value, String message) {
        if (!value) throw new AssertionError(message);
    }

    private static void await(CountDownLatch latch) throws InterruptedException {
        require(latch.await(5, TimeUnit.SECONDS), "disposal did not settle");
    }

    private static void checkSettled(Task terminal, boolean failed) throws InterruptedException {
        var done = new CountDownLatch(1);
        terminal.onDoneUncaptured(done::countDown);
        await(done);
        require(terminal.IsFaulted() == failed, "unexpected terminal state");
    }

    private static void scope(boolean cyclic, boolean failCompanion) throws InterruptedException {
        var scope = new ScopeLifetime();
        var companion = new Task();
        var other = new Task();
        var calls = new AtomicInteger();
        List<Func1<Task>> callbacks = new List<>();
        callbacks.Add(() -> Task.WhenAll(new Task[] {
            cyclic ? scope.CloseAsync(List::new) : other, companion
        }));
        callbacks.Add(() -> { calls.incrementAndGet(); return Task.CompletedTask(); });
        Task terminal = scope.CloseAsync(() -> callbacks);
        require(!terminal.IsCompleted(), "disposal prematurely settled");
        require(scope.CloseAsync(List::new) == terminal, "terminal identity changed");
        if (failCompanion) companion.tryFail(new IllegalStateException("companion failure"));
        else companion.tryFinish();
        if (!cyclic) other.tryFinish();
        checkSettled(terminal, cyclic || failCompanion);
        require(calls.get() == 1, "later disposer not called exactly once");
        if (cyclic && !failCompanion) {
            Throwable[] failures = terminal.failureOf().getSuppressed();
            require(failures.length == 1 && failures[0].getMessage().contains("cyclic task dependency"),
                    "cycle not recorded");
        }
    }

    private static void raceCanFinishWithoutCycle() throws InterruptedException {
        var scope = new ScopeLifetime();
        var companion = new Task();
        List<Func1<Task>> callbacks = new List<>();
        callbacks.Add(() -> Task.WhenAny(new Task[] {scope.CloseAsync(List::new), companion}));
        Task terminal = scope.CloseAsync(() -> callbacks);
        require(!terminal.IsCompleted(), "race prematurely settled");
        companion.tryFinish();
        checkSettled(terminal, false);
    }

    private static void cancelledCompanion() throws InterruptedException {
        var scope = new ScopeLifetime();
        var companion = new Task();
        List<Func1<Task>> callbacks = new List<>();
        callbacks.Add(() -> Task.WhenAll(new Task[] {scope.CloseAsync(List::new), companion}));
        Task terminal = scope.CloseAsync(() -> callbacks);
        companion.tryCancel();
        checkSettled(terminal, true);
        require(terminal.failureOf().getSuppressed()[0] == companion.failureOf(),
                "original cancellation exception lost");
    }

    private record Provider(Func1<Task> close) implements ILoggerProvider, IAsyncDisposable {
        @Override public ILogger CreateLogger(String name) { return NullLogger.Instance; }
        @Override public void Dispose() { DisposeAsync().Wait(); }
        @Override public Task DisposeAsync() { return close.Invoke(); }
    }

    private static void logger(boolean cyclic, boolean failCompanion) throws InterruptedException {
        var factory = new LoggerFactory();
        var companion = new Task();
        var entered = new CountDownLatch(1);
        var calls = new AtomicInteger();
        var other = new Task();
        factory.AddProvider(new Provider(() -> {
            Task join = Task.WhenAll(new Task[] {
                cyclic ? factory.DisposeAsync() : other, companion
            });
            entered.countDown();
            return join;
        }));
        factory.AddProvider(new Provider(() -> {
            calls.incrementAndGet();
            return Task.CompletedTask();
        }));
        Task terminal = factory.DisposeAsync();
        await(entered);
        require(factory.DisposeAsync() == terminal, "logger terminal identity changed");
        if (failCompanion) companion.tryFail(new IllegalStateException("companion failure"));
        else companion.tryFinish();
        if (!cyclic) other.tryFinish();
        checkSettled(terminal, cyclic || failCompanion);
        require(calls.get() == 1, "later provider not called exactly once");
    }

    public static void main(String[] args) throws InterruptedException {
        for (int round = 0; round < 100; round++) {
            scope(true, false);
            scope(true, true);
            scope(false, false);
            raceCanFinishWithoutCycle();
            cancelledCompanion();
            logger(true, false);
            logger(true, true);
            logger(false, false);
        }
    }
}
