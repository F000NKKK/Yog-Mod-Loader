package dev.yog.script.threading.channels;

import dev.yog.script.TypedObject;
import dev.yog.script.YsPanic;
import dev.yog.script.collections.generic.IAsyncEnumerable;
import dev.yog.script.threading.CancellationToken;
import dev.yog.script.threading.tasks.Task;
import dev.yog.script.threading.tasks.Task1;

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

    /** The next item, waited for: an item waited for, tried, waited for again if another reader took it. */
    public Task1<T> ReadAsync() {
        Task1<T> out = new Task1<>();
        next(out);
        return out;
    }

    private void next(Task1<T> out) {
        T now = of.tryRead();
        if (now != null) {
            out.finish(now);
            return;
        }
        Task1<Boolean> more = of.waitToRead();
        more.onDoneUncaptured(() -> {
            if (Boolean.TRUE.equals(more.Result())) {
                next(out);
            } else {
                out.fail(new YsPanic("the channel is completed and read", READ_AT));
            }
        });
    }

    public T Read() {
        return ReadAsync().Result();
    }

    public IAsyncEnumerable<T> ReadAllAsync() {
        return ReadAllAsync(CancellationToken.None());
    }

    public IAsyncEnumerable<T> ReadAllAsync(CancellationToken token) {
        java.util.Objects.requireNonNull(token);
        return () -> new ChannelEnumerator<>(of, token);
    }

    public Task Completion() {
        return of.completion();
    }

    public int Count() {
        return of.count();
    }
}
