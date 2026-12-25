package dev.yog.script.threading.channels;

import dev.yog.script.TypedObject;
import dev.yog.script.YsPanic;
import dev.yog.script.collections.generic.IAsyncEnumerable;
import dev.yog.script.threading.CancellationToken;
import dev.yog.script.threading.tasks.Task;
import dev.yog.script.threading.tasks.Task1;
import java.util.Objects;
import java.util.concurrent.CancellationException;

/** Yog Script's {@code ChannelReader<T>}: a channel's reading end. */
public final class ChannelReader<T> extends TypedObject {
    /** Where a read past the end says it panicked. */
    private static final String READ_AT = "ChannelReader.ReadAsync";

    private final Channel1<T> of;

    ChannelReader(Channel1<T> of) {
        this.of = of;
    }

    public T TryRead() {
        return of.tryRead();
    }

    public Task1<Boolean> WaitToReadAsync() {
        return of.waitToRead();
    }

    public Task1<Boolean> WaitToReadAsync(CancellationToken token) {
        return of.waitToRead(Objects.requireNonNull(token));
    }

    /** The next item, waited for: an item waited for, tried, waited for again if another reader took it. */
    public Task1<T> ReadAsync() {
        return ReadAsync(CancellationToken.None());
    }

    public Task1<T> ReadAsync(CancellationToken token) {
        Objects.requireNonNull(token);
        Task1<T> out = new Task1<>();
        next(out, token);
        return out;
    }

    private void next(Task1<T> out, CancellationToken token) {
        for (;;) {
            final T now;
            try {
                now = of.tryRead(token);
            } catch (CancellationException cancelled) {
                out.tryFail(cancelled);
                return;
            }
            if (now != null) {
                out.finish(now);
                return;
            }
            Task1<Boolean> more = of.waitToRead(token);
            if (!more.IsCompleted()) {
                more.onDoneUncaptured(() -> {
                    if (continueReading(out, more, token)) {
                        next(out, token);
                    }
                });
                return;
            }
            if (!continueReading(out, more, token)) {
                return;
            }
        }
    }

    private boolean continueReading(Task1<T> out, Task1<Boolean> more, CancellationToken token) {
        if (!more.IsCompletedSuccessfully()) {
            out.tryFail(more.failureOf());
            return false;
        }
        if (token.IsCancellationRequested()) {
            out.tryCancel();
            return false;
        }
        if (!more.Result()) {
            out.fail(new YsPanic("the channel is completed and read", READ_AT));
            return false;
        }
        return true;
    }

    public T Read() {
        return ReadAsync().Result();
    }

    public IAsyncEnumerable<T> ReadAllAsync() {
        return ReadAllAsync(CancellationToken.None());
    }

    public IAsyncEnumerable<T> ReadAllAsync(CancellationToken token) {
        Objects.requireNonNull(token);
        return () -> new ChannelEnumerator<>(of, token);
    }

    public Task Completion() {
        return of.completion();
    }

    public int Count() {
        return of.count();
    }
}
